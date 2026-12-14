//! Task SD-5 (shared detect; maintainer "yes, do SD-5", E-S1; ratification pending) -- an `ocr`
//! run on a long strip follows `clean`'s split: the same `should_split` /
//! `plan_and_write_segments` decision and plan, `run_stages` per segment against that segment's
//! own cache entry, each segment's rows shifted back into ORIGINAL strip coordinates, no export.
//! Design source: shared-detect architect plan section 4.7 ("`ocr` takes `clean`'s split path
//! minus the export; per-segment rows shifted by `split_rows[k-1]` through `report_row`'s
//! `y_offset`; `merge_analytics` unchanged").
//!
//! Requirements, each test names its own:
//!   * S5-1 (plan 4.7): `ocr --format csv` rows on a strip are in ORIGINAL strip coordinates, in
//!     reading order across segments (segment by segment, top to bottom), each box exactly once,
//!     kinds from the router -- under ONE page report named after the strip.
//!   * S5-2 (maintainer: "chi chay 1 luot detect la du thong tin ... 1 single source of truth"):
//!     the detector sees each SEGMENT once and never the whole (downscaled) strip.
//!   * S5-3 (brief scope 3): the segment files `ocr` writes are byte-identical to `clean`'s for
//!     the same strip (the detect-store key hashes those bytes; the cross-run hit itself is in
//!     `sd5_ocr_strip_store_log.rs`).
//!   * S5-4 (brief scope 5, WORKSTATE (38) "strip rows with `merge_after_split=false`"): `ocr` has
//!     no export, so its rows are in original strip coordinates whatever `merge_after_split` is.
//!   * S5-5 (brief scope 4): `ocr --format txt` (no sink) follows the same split; its texts are
//!     the strip's, under the strip's name.
//!   * S5-6 (brief scope 2): every skip case of the split path falls back to the whole page for
//!     `ocr` exactly as for `clean`: `split_long_strips` false, the aspect gate, a single-segment
//!     plan, `Checkpointing::Memory`, a resumed run.
//!
//! Hand derivations. pc-testkit's `long_strip.jpg` is 1000 x 8000 (premise asserted). Whole page:
//! default targets 1000 / 4000, height 8000 > 4000, inverse_lower 8, inverse_upper 2, ceil 2 <= 8
//! -> scale 0.5, base 500 x 4000 -- the detector input of a whole-strip run. Split: 4 segments
//! (d9_strip / g1_split_integration), each 1000 wide and <= 4000 tall, so scale 1.0 and the
//! detector input is the segment itself. The mock detector reports UPPER (20,20,80,60) and LOWER
//! (20,100,90,130) on every image; tight tier (pad 2, right-pad 3): UPPER -> (18,18,85,62)
//! "67x44", LOWER -> (18,98,95,132) "77x34" (size-echo OCR of the base crop). Same x1, so UPPER
//! precedes LOWER in either reading direction. Whole page at scale 0.5, `scale_to_original`
//! (divide, truncate): UPPER (36,36,170,124), LOWER (36,196,190,264), texts unchanged (read from
//! the base crop). Segment offsets are summed from the segment FILES' heights, never from the
//! split rows the implementation shifts by.
//!
//! Test doubles only (mock detector, mock router, size-echo OCR): default tier.
//!
//! FROZEN once committed.

mod common;

use image::{DynamicImage, RgbImage};
use pc_core::{BlockKind, Language, Rect, ReportRow, StageError};
use pc_detect::router::{BalloonClass, BalloonDetection, MockBalloonRouter};
use pc_detect::{MockDetector, RawBlock, RawDetection, TextDetector};
use pc_ocr::{OcrEngine, OcrEngineFactory};
use pc_pipeline::cache::CachePaths;
use pc_pipeline::{
    Checkpointing, CollectingReportSink, ImageOutcome, PipelineCtx, PipelineOptions, SharedDetector,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const UPPER: Rect = Rect {
    x1: 20,
    y1: 20,
    x2: 80,
    y2: 60,
};
const LOWER: Rect = Rect {
    x1: 20,
    y1: 100,
    x2: 90,
    y2: 130,
};
/// The detector input of a whole-strip run (hand derivation in the header).
const WHOLE_STRIP_BASE: (u32, u32) = (500, 4000);

/// A mock detector that also records the size of every image it is asked to detect.
struct Recording {
    inner: MockDetector,
    seen: Mutex<Vec<(u32, u32)>>,
}

impl Recording {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: MockDetector::new()
                .with_blocks(
                    [UPPER, LOWER]
                        .iter()
                        .map(|&rect| RawBlock {
                            rect,
                            class_index: 1,
                            confidence: 0.9,
                        })
                        .collect(),
                )
                .with_block_fill(255),
            seen: Mutex::new(Vec::new()),
        })
    }

    fn seen(&self) -> Vec<(u32, u32)> {
        self.seen.lock().unwrap().clone()
    }
}

impl TextDetector for Recording {
    fn detect(&self, image: &RgbImage) -> Result<RawDetection, StageError> {
        self.seen.lock().unwrap().push(image.dimensions());
        self.inner.detect(image)
    }
}

fn covering(class: BalloonClass, r: Rect) -> BalloonDetection {
    BalloonDetection {
        class,
        x1: r.x1 as f32,
        y1: r.y1 as f32,
        x2: r.x2 as f32,
        y2: r.y2 as f32,
        score: 0.9,
    }
}

/// UPPER in a `text_bubble` detection (balloon), LOWER in a `text_free` one (free_text), on
/// every image the router is given.
fn upper_bubble_lower_free() -> MockBalloonRouter {
    MockBalloonRouter::new(vec![
        covering(BalloonClass::TextBubble, UPPER),
        covering(BalloonClass::TextFree, LOWER),
    ])
}

struct SizeEcho;

impl OcrEngine for SizeEcho {
    fn languages(&self) -> &[Language] {
        &[Language::Japanese, Language::English]
    }
    fn recognize(&self, crop: &DynamicImage) -> Result<String, StageError> {
        Ok(format!("{}x{}", crop.width(), crop.height()))
    }
}

struct SizeEchoFactory(SizeEcho);

impl OcrEngineFactory for SizeEchoFactory {
    fn engine_for(&self, _language: Option<Language>) -> Option<&dyn OcrEngine> {
        Some(&self.0)
    }
}

/// `run_ocr`'s option set (as in sd3_ocr_kind_rows.rs): `performing_ocr` plus spec §15.5's three
/// report overrides, typed out because pc-pipeline cannot depend on pc-cli.
fn ocr_options(root: &Path) -> PipelineOptions {
    let mut options = common::options(&root.join("cache"), &root.join("out"));
    options.performing_ocr = true;
    options.profile.preprocessor.ocr_enabled = true;
    options.profile.preprocessor.ocr_blacklist_pattern = ".*".to_string();
    options.profile.preprocessor.ocr_max_size = 10_000_000_000;
    options
}

/// A `clean` option set that cleans the strip cheaply (g1_split_integration's `strip_options`).
fn clean_options(root: &Path) -> PipelineOptions {
    let mut options = common::options(&root.join("cache"), &root.join("out"));
    options.profile.general.preferred_file_type = ".png".to_string();
    options.save_only = Some(pc_pipeline::SaveOnly::Cleaned);
    options.skips.denoise = true;
    options
}

fn strip() -> PathBuf {
    let strip = pc_testkit::paths::long_strip();
    assert_eq!(
        image::image_dimensions(&strip).unwrap(),
        (1000, 8000),
        "premise: pc-testkit's strip"
    );
    strip
}

fn row(rect: Rect, text: &str, kind: BlockKind) -> ReportRow {
    ReportRow {
        rect,
        text: text.to_string(),
        kind,
    }
}

/// The manifest the run left in `cache` for `strip`, if any.
fn manifest(cache: &Path, strip: &Path) -> Option<pc_pipeline::SplitManifest> {
    let entry = CachePaths::discover(cache, strip).ok().flatten()?;
    let path = entry.splits_manifest();
    path.exists()
        .then(|| pc_pipeline::strip::read_manifest(&path).unwrap())
}

/// Every `#splits.json` anywhere in `cache` (0 for an unsplit run).
fn manifest_count(cache: &Path) -> usize {
    std::fs::read_dir(cache)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .ends_with(pc_pipeline::SPLITS_SUFFIX)
                })
                .count()
        })
        .unwrap_or(0)
}

/// The segment files' sizes, in manifest order, read from the files themselves.
fn segment_sizes(manifest: &pc_pipeline::SplitManifest) -> Vec<(u32, u32)> {
    manifest
        .segments
        .iter()
        .map(|segment| image::image_dimensions(segment).unwrap())
        .collect()
}

/// UPPER and LOWER's rows in every segment, shifted by the summed heights of the segments
/// above it (from the files), in segment order.
fn expected_strip_rows(sizes: &[(u32, u32)]) -> Vec<ReportRow> {
    let mut rows = Vec::new();
    let mut offset = 0_i32;
    for &(width, height) in sizes {
        assert_eq!(width, 1000, "premise: segments keep the strip's width");
        assert!(height <= 4000, "premise: scale 1.0");
        rows.push(row(
            Rect::new(18, 18 + offset, 85, 62 + offset),
            "67x44",
            BlockKind::Balloon,
        ));
        rows.push(row(
            Rect::new(18, 98 + offset, 95, 132 + offset),
            "77x34",
            BlockKind::FreeText,
        ));
        offset += height as i32;
    }
    rows
}

/// The rows of a WHOLE-strip `ocr` run (hand derivation in the header).
fn whole_strip_rows() -> Vec<ReportRow> {
    vec![
        row(Rect::new(36, 36, 170, 124), "67x44", BlockKind::Balloon),
        row(Rect::new(36, 196, 190, 264), "77x34", BlockKind::FreeText),
    ]
}

struct OcrRun {
    outcome: ImageOutcome,
    pages: Vec<pc_core::PageReport>,
    seen: Vec<(u32, u32)>,
    router_calls: usize,
}

/// One `ocr --format csv`-style run (router + sink) of the strip through the batch entry point.
fn ocr_csv_run(options: &PipelineOptions) -> OcrRun {
    let detector = Recording::new();
    let provider = SharedDetector::new(detector.clone() as Arc<dyn TextDetector>);
    let factory = SizeEchoFactory(SizeEcho);
    let router = upper_bubble_lower_free();
    let sink = CollectingReportSink::new();
    let ctx = PipelineCtx::new(&provider)
        .with_ocr(&factory)
        .with_router(&router)
        .with_report_sink(&sink);
    let outcome = pc_pipeline::process_image_with_splitting(&strip(), options, &ctx);
    OcrRun {
        outcome,
        pages: sink.pages(),
        seen: detector.seen(),
        router_calls: router.calls(),
    }
}

/// The one page report of `run`, asserted to be the strip's.
fn strip_rows(run: &OcrRun) -> Vec<ReportRow> {
    assert_eq!(run.pages.len(), 1, "one page report: {:?}", run.pages);
    assert_eq!(run.pages[0].original, strip());
    run.pages[0].rows.clone()
}

#[test]
// S5-1. 4 segments -> 8 rows, compared as an ORDERED list: segment 0's UPPER, LOWER, then
// segment 1's, ... each shifted by the heights of the segments above (from the files), texts by
// size echo, kinds from the router; one page report named after the strip; nothing exported.
// Red if `ocr` still detects the whole strip (2 rows at scale 0.5), rows stay segment-local (no
// shift), are shifted by the wrong segment's offset, a segment's rows are lost or duplicated,
// the segments are reported in another order, or rows are recorded per segment.
fn an_ocr_run_on_a_long_strip_reports_each_segments_boxes_once_in_strip_coordinates_in_reading_order(
) {
    let dir = tempfile::tempdir().unwrap();
    let options = ocr_options(dir.path());
    assert!(options.profile.general.split_long_strips, "premise");

    let run = ocr_csv_run(&options);

    assert!(run.outcome.is_completed(), "{:?}", run.outcome);
    assert!(run.outcome.files_written().is_empty(), "{:?}", run.outcome);
    let manifest = manifest(&options.cache_dir, &strip()).expect("the strip was split");
    let sizes = segment_sizes(&manifest);
    assert_eq!(sizes.len(), 4, "premise: 4 segments");
    let expected = expected_strip_rows(&sizes);
    assert_eq!(expected.len(), 8, "anti-vacuity");
    assert_eq!(strip_rows(&run), expected);
}

#[test]
// S5-2. The detector input sizes are exactly the 4 segment files' sizes, in segment order --
// never the 500 x 4000 whole-strip base -- and the router classifies once per segment (4).
// Red if `ocr` detects the whole strip (one (500, 4000) call), detects it AS WELL as the
// segments, or detects a segment twice.
fn an_ocr_run_on_a_long_strip_detects_each_segment_once_and_never_the_whole_strip() {
    let dir = tempfile::tempdir().unwrap();
    let options = ocr_options(dir.path());

    let run = ocr_csv_run(&options);

    assert!(run.outcome.is_completed(), "{:?}", run.outcome);
    let manifest = manifest(&options.cache_dir, &strip()).expect("the strip was split");
    let sizes = segment_sizes(&manifest);
    assert_eq!(sizes.len(), 4, "premise: 4 segments");
    assert_eq!(run.seen, sizes);
    assert!(!run.seen.contains(&WHOLE_STRIP_BASE), "{:?}", run.seen);
    assert_eq!(run.router_calls, 4);
}

#[test]
// S5-3. Same strip, one `ocr` run and one `clean` run, separate caches: the two manifests carry
// the same split rows and their segment files are byte-identical, pair by pair (4 pairs). This is
// what lets the detect store key (segment bytes + target heights + identity) match across the two
// commands. Red if the `ocr` path plans or encodes segments differently from `clean`'s.
fn the_segment_files_an_ocr_run_writes_are_byte_identical_to_cleans() {
    let dir = tempfile::tempdir().unwrap();
    let ocr = ocr_options(&dir.path().join("ocr"));
    let clean = clean_options(&dir.path().join("clean"));

    let ocr_run = ocr_csv_run(&ocr);
    let provider = SharedDetector::new(Recording::new() as Arc<dyn TextDetector>);
    let clean_outcome =
        pc_pipeline::process_image_with_splitting(&strip(), &clean, &PipelineCtx::new(&provider));

    assert!(ocr_run.outcome.is_completed(), "{:?}", ocr_run.outcome);
    assert!(clean_outcome.is_completed(), "{clean_outcome:?}");
    let from_ocr = manifest(&ocr.cache_dir, &strip()).expect("ocr split the strip");
    let from_clean = manifest(&clean.cache_dir, &strip()).expect("clean split the strip");
    assert_eq!(from_ocr.split_rows, from_clean.split_rows);
    assert_eq!(from_ocr.segments.len(), 4, "premise");
    assert_eq!(from_clean.segments.len(), 4, "premise");
    for (a, b) in from_ocr.segments.iter().zip(&from_clean.segments) {
        assert_ne!(a, b, "premise: two different cache entries");
        assert_eq!(
            std::fs::read(a).unwrap(),
            std::fs::read(b).unwrap(),
            "{} vs {}",
            a.display(),
            b.display()
        );
    }
}

#[test]
// S5-4. `merge_after_split = false` changes only how `clean` EXPORTS a split strip; `ocr` exports
// nothing, so its rows are the same ordered 8 rows in original strip coordinates. Red if the
// shift is made conditional on `merge_after_split`, or the setting changes the plan.
fn with_merge_after_split_off_ocr_rows_are_still_in_original_strip_coordinates() {
    let dir = tempfile::tempdir().unwrap();
    let mut options = ocr_options(dir.path());
    options.profile.general.merge_after_split = false;

    let run = ocr_csv_run(&options);

    assert!(run.outcome.is_completed(), "{:?}", run.outcome);
    let manifest = manifest(&options.cache_dir, &strip()).expect("the strip was split");
    let sizes = segment_sizes(&manifest);
    assert_eq!(sizes.len(), 4, "premise: 4 segments");
    assert_eq!(strip_rows(&run), expected_strip_rows(&sizes));
}

#[test]
// S5-5. `ocr --format txt` (no router, no sink) on the strip: the detector sees the 4 segments
// (not the whole strip), and the ONE outcome carries one merged OCR analytic named after the
// strip whose texts are every segment's, segment by segment: ["67x44", "77x34"] x 4, 8 boxes.
// (txt prints texts only; `removed`'s rects stay segment-local, as `merge_analytics` documents.)
// Red if txt still detects the whole strip (2 texts), or the merge drops or reorders segments.
fn an_ocr_txt_run_on_a_long_strip_splits_and_lists_every_segments_texts_under_the_strip() {
    let dir = tempfile::tempdir().unwrap();
    let options = ocr_options(dir.path());
    let detector = Recording::new();
    let provider = SharedDetector::new(detector.clone() as Arc<dyn TextDetector>);
    let factory = SizeEchoFactory(SizeEcho);
    let ctx = PipelineCtx::new(&provider).with_ocr(&factory);

    let outcome = pc_pipeline::process_image_with_splitting(&strip(), &options, &ctx);

    let ImageOutcome::Completed { analytics, .. } = &outcome else {
        panic!("premise: the strip completes: {outcome:?}");
    };
    let manifest = manifest(&options.cache_dir, &strip()).expect("the strip was split");
    assert_eq!(detector.seen(), segment_sizes(&manifest));
    assert_eq!(detector.seen().len(), 4, "premise: 4 segments");
    let ocr = analytics
        .ocr
        .as_ref()
        .expect("the txt path runs the OCR pass");
    assert_eq!(ocr.path, strip());
    assert_eq!(ocr.num_boxes, 8);
    let texts: Vec<&str> = ocr.removed.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(texts, ["67x44", "77x34"].repeat(4));
}

/// The assertions every whole-page fallback shares: completed, the detector saw `seen`, the
/// strip's whole-page rows, and no split manifest in the cache.
fn assert_whole_page(run: &OcrRun, cache: &Path, seen: &[(u32, u32)]) {
    assert!(run.outcome.is_completed(), "{:?}", run.outcome);
    assert_eq!(run.seen, seen);
    assert_eq!(strip_rows(run), whole_strip_rows());
    assert_eq!(manifest_count(cache), 0, "no split manifest");
}

#[test]
// S5-6, `split_long_strips = false`: one detection of the 500 x 4000 whole-strip base and the
// two whole-page rows, no manifest. Red if `ocr` splits although the key is off.
fn split_long_strips_off_an_ocr_run_detects_the_whole_strip_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut options = ocr_options(dir.path());
    options.profile.general.split_long_strips = false;
    let run = ocr_csv_run(&options);
    assert_whole_page(&run, &options.cache_dir, &[WHOLE_STRIP_BASE]);
}

#[test]
// S5-6, the aspect gate: 1000 / 8000 = 0.125 > 0.1, so the strip is not a strip -> the whole
// page, as for `clean`. Pins the observable fallback; the gate is checked twice (here and again inside
// `plan_and_write_segments`), so removing only one of the two checks stays green (equivalent mutant).
fn a_strip_failing_the_aspect_gate_is_detected_whole_by_ocr() {
    let dir = tempfile::tempdir().unwrap();
    let mut options = ocr_options(dir.path());
    options.profile.general.long_strip_aspect_ratio = 0.1;
    let run = ocr_csv_run(&options);
    assert_whole_page(&run, &options.cache_dir, &[WHOLE_STRIP_BASE]);
}

#[test]
// S5-6, a single-segment plan: `preferred_split_height` 20000 -> round(8000 / 20000) = 0 ->
// clamped to 1 segment -> no split row -> `plan_and_write_segments` is `Ok(None)` -> the whole
// page. Red if `ocr` runs a one-segment "split" (the detector would see 1000 x 8000 at scale
// 0.5 = the same base, but a manifest would be written) or fails the page.
fn a_single_segment_plan_is_detected_whole_by_ocr() {
    let dir = tempfile::tempdir().unwrap();
    let mut options = ocr_options(dir.path());
    options.profile.general.preferred_split_height = 20_000;
    let run = ocr_csv_run(&options);
    assert_whole_page(&run, &options.cache_dir, &[WHOLE_STRIP_BASE]);
}

#[test]
// S5-6, `Checkpointing::Memory` (unreachable from the `ocr` CLI, which is always Disk; reachable
// from the library): segments need the cache, so the strip is detected whole and the rows are the
// whole-page rows, with nothing written to the cache dir. Red if `ocr` drops the report or splits into
// the cache anyway; removing only the Memory check stays green (equivalent mutant: `prepare_cache`
// returns `Ok(None)` in Memory mode and the code already falls back to the whole page).
fn memory_mode_an_ocr_run_detects_the_strip_whole() {
    let dir = tempfile::tempdir().unwrap();
    let mut options = ocr_options(dir.path());
    options.checkpointing = Checkpointing::Memory;
    let run = ocr_csv_run(&options);
    assert_whole_page(&run, &options.cache_dir, &[WHOLE_STRIP_BASE]);
    assert!(
        !options.cache_dir.exists()
            || std::fs::read_dir(&options.cache_dir)
                .unwrap()
                .next()
                .is_none(),
        "memory mode writes nothing to the cache dir"
    );
}

#[test]
// S5-6, a resumed run (`--skip-text-detection` level, start step Preprocess): run 1 detects the
// strip whole (`split_long_strips = false`) and leaves its `#raw.json`; run 2, splitting on,
// resumes from that cache -- it must not re-plan segments (they would orphan the earlier run's
// entries), so it reads the whole-page detection: ZERO detector calls, the whole-page rows, no
// manifest. Red if a resumed `ocr` run splits (4 detector calls / a manifest) or fails.
fn a_resumed_ocr_run_reads_the_strip_whole_from_its_cache() {
    let dir = tempfile::tempdir().unwrap();
    let mut first = ocr_options(dir.path());
    first.profile.general.split_long_strips = false;
    let run = ocr_csv_run(&first);
    assert_whole_page(&run, &first.cache_dir, &[WHOLE_STRIP_BASE]);

    let mut resumed = ocr_options(dir.path());
    resumed.skips.text_detection = true;
    assert!(resumed.profile.general.split_long_strips, "premise");
    let run = ocr_csv_run(&resumed);
    assert_whole_page(&run, &resumed.cache_dir, &[]);
}
