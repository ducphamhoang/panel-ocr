//! Task DK-4b (detect-kind, ratification pending) -- the rows of `clean --report`, and their
//! consistency with what was cleaned. Requirements: plan R6 (every reported box: original-space
//! rect + OCR text + kind), R10 (no detected text box is silently lost: routed-out boxes and
//! all-routed pages still report), R11 (consistency: under `off` every row is cleaned; under
//! `lenient` exactly the balloon rows are cleaned, free_text rows are not), R12 (kind of a merged
//! box: Balloon if ANY member block is Balloon, else FreeText -- Fable detect-kind ruling 2 in
//! its two-valued form, maintainer decision 2026-12-13), R13 (a report never changes what is
//! cleaned), plus the ruling's grafts G1 (cleaned rows ARE this run's `#clean.json` boxes), G2
//! (the containment join's known limit, pinned as today's behaviour), G3 (the empty member set
//! is unreachable), and the DK-4 brief's reading order and DEVIATION(9)-style fail-open read.
//!
//! Rows are compared as SETS of (rect, text, kind) -- identity, not cardinality -- unless the
//! test is about order. Every expected rect is hand-derived from the detector's literal rects
//! (tight padding set to 0 so a tight box equals its merged detected rect); every expected text
//! is that rect's size (`SizeEcho`), so a text swapped between rows is caught.
//!
//! FROZEN once committed.

mod common;

use pc_config::BalloonRouterMode;
use pc_core::{BlockKind, Language, Output, PageReport, Rect, StageError};
use pc_detect::router::{BalloonClass, BalloonDetection, BalloonRouter, MockBalloonRouter};
use pc_detect::{MockDetector, RawBlock};
use pc_ocr::{OcrEngine, OcrEngineFactory};
use pc_pipeline::cache::CachePaths;
use pc_pipeline::{
    CollectingReportSink, ImageOutcome, PipelineCtx, PipelineOptions, SharedDetector, SkipReason,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const A: Rect = Rect {
    x1: 4,
    y1: 4,
    x2: 28,
    y2: 28,
};
const B: Rect = Rect {
    x1: 36,
    y1: 4,
    x2: 64,
    y2: 30,
};

fn detector(rects: &[Rect]) -> SharedDetector {
    SharedDetector::new(Arc::new(
        MockDetector::new()
            .with_blocks(
                rects
                    .iter()
                    .map(|&rect| RawBlock {
                        rect,
                        class_index: 1,
                        confidence: 0.9,
                    })
                    .collect(),
            )
            .with_block_fill(255),
    ))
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

fn router(script: &[(BalloonClass, Rect)]) -> MockBalloonRouter {
    MockBalloonRouter::new(script.iter().map(|&(c, r)| covering(c, r)).collect())
}

use BalloonClass::{TextBubble, TextFree};

struct SizeEcho;

impl OcrEngine for SizeEcho {
    fn languages(&self) -> &[Language] {
        &[Language::Japanese, Language::English]
    }
    fn recognize(&self, crop: &image::DynamicImage) -> Result<String, StageError> {
        Ok(format!("{}x{}", crop.width(), crop.height()))
    }
}

struct SizeEchoFactory(SizeEcho);

impl OcrEngineFactory for SizeEchoFactory {
    fn engine_for(&self, _lang: Option<Language>) -> Option<&dyn OcrEngine> {
        Some(&self.0)
    }
}

struct Run {
    outcome: ImageOutcome,
    root: PathBuf,
    cache: PathBuf,
    page: PathBuf,
    pages: Vec<PageReport>,
}

/// One `process_image` run of a `page_size` page with tight padding 0; `report` injects a
/// sink and the size-echo OCR factory; `router` is injected iff `Some`.
fn run(
    root: &Path,
    page_size: (u32, u32),
    mode: BalloonRouterMode,
    detect: &SharedDetector,
    router: Option<&dyn BalloonRouter>,
    report: bool,
    edit: impl FnOnce(&mut PipelineOptions),
) -> Run {
    let ocr = SizeEchoFactory(SizeEcho);
    let factory: Option<&dyn OcrEngineFactory> = if report { Some(&ocr) } else { None };
    run_with(root, page_size, mode, detect, router, factory, edit)
}

/// [`run`] with the report's OCR factory chosen by the caller (`Some` = report run).
fn run_with(
    root: &Path,
    page_size: (u32, u32),
    mode: BalloonRouterMode,
    detect: &SharedDetector,
    router: Option<&dyn BalloonRouter>,
    report: Option<&dyn OcrEngineFactory>,
    edit: impl FnOnce(&mut PipelineOptions),
) -> Run {
    run_full(
        root,
        page_size,
        mode,
        detect,
        router,
        report,
        report.is_some(),
        edit,
    )
}

/// [`run_with`] with OCR injection and the report sink chosen separately: `ocr` is injected iff
/// `Some` (the cleaning pass uses it when `ocr_enabled`), the sink iff `sink`.
#[allow(clippy::too_many_arguments)]
fn run_full(
    root: &Path,
    page_size: (u32, u32),
    mode: BalloonRouterMode,
    detect: &SharedDetector,
    router: Option<&dyn BalloonRouter>,
    ocr: Option<&dyn OcrEngineFactory>,
    sink: bool,
    edit: impl FnOnce(&mut PipelineOptions),
) -> Run {
    let inputs = root.join("in");
    std::fs::create_dir_all(&inputs).unwrap();
    let page = inputs.join("page01.png");
    if !page.exists() {
        common::write_page(&inputs, "page01.png", page_size);
    }
    let cache = root.join("cache");
    let mut options = common::options(&cache, &root.join("out"));
    options.profile.general.preferred_file_type = ".png".to_string();
    options.profile.text_detector.balloon_router = mode;
    options.profile.preprocessor.box_padding_initial = 0;
    options.profile.preprocessor.box_right_padding_initial = 0;
    edit(&mut options);
    let collecting = CollectingReportSink::new();
    let mut ctx = PipelineCtx::new(detect);
    if let Some(router) = router {
        ctx = ctx.with_router(router);
    }
    if let Some(factory) = ocr {
        ctx = ctx.with_ocr(factory);
    }
    if sink {
        ctx = ctx.with_report_sink(&collecting);
    }
    let outcome = pc_pipeline::process_image(&page, &options, &ctx);
    Run {
        outcome,
        root: root.to_path_buf(),
        cache,
        page,
        pages: collecting.pages(),
    }
}

type RowKey = ((i32, i32, i32, i32), String, &'static str);

fn key(rect: (i32, i32, i32, i32), text: &str, kind: BlockKind) -> RowKey {
    (rect, text.to_string(), kind.as_str())
}

/// The single page's rows as a sorted set of (rect, text, kind).
fn rows(run: &Run) -> Vec<RowKey> {
    assert_eq!(run.pages.len(), 1, "one page report: {:?}", run.pages);
    assert_eq!(run.pages[0].original, run.page);
    let mut rows: Vec<RowKey> = run.pages[0]
        .rows
        .iter()
        .map(|r| {
            key(
                (r.rect.x1, r.rect.y1, r.rect.x2, r.rect.y2),
                &r.text,
                r.kind,
            )
        })
        .collect();
    rows.sort();
    rows
}

fn sorted(mut keys: Vec<RowKey>) -> Vec<RowKey> {
    keys.sort();
    keys
}

fn entry(run: &Run) -> CachePaths {
    CachePaths::discover(&run.cache, &run.page)
        .unwrap()
        .expect("a disk-mode run leaves a cache entry")
}

fn clean_rects(run: &Run) -> Vec<Rect> {
    pc_pipeline::checkpoint::read_page(&entry(run).for_output(Output::CleanJson))
        .expect("#clean.json")
        .text_boxes
        .iter()
        .map(|tb| tb.rect)
        .collect()
}

fn mask_region_rects(run: &Run) -> Vec<Rect> {
    pc_pipeline::checkpoint::read_mask_data(&entry(run).for_output(Output::MaskDataJson))
        .expect("#mask_data.json")
        .regions
        .iter()
        .map(|region| region.rect)
        .collect()
}

fn overlaps(r: &Rect, s: &Rect) -> bool {
    r.x1 < s.x2 && s.x1 < r.x2 && r.y1 < s.y2 && s.y1 < r.y2
}

fn normalised(run: &Run, output: Output) -> String {
    let entry = entry(run);
    let text = std::fs::read_to_string(entry.for_output(output)).unwrap();
    let root = run.root.display().to_string();
    text.replace(&root.replace('\\', "\\\\"), "<ROOT>")
        .replace(&root, "<ROOT>")
        .replace(&entry.uuid().to_string(), "<UUID>")
}

fn exported(run: &Run) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = run
        .outcome
        .files_written()
        .iter()
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read(p).unwrap(),
            )
        })
        .collect();
    files.sort();
    files
}

// ------------------------------------------------------------------ R6 / R11 basic

#[test]
// R6 + R11 (`off`): every detected box is a row with its own text and kind -- A free_text
// "24x24", B balloon "28x26" -- and BOTH are cleaned (each overlaps a `#mask_data.json`
// region). The profile's `ocr_enabled` is false (premise), so the text comes from the report's
// own OCR read, not the cleaning blacklist pass. Red on a swapped text or kind, a missing row,
// a free_text box left uncleaned under off, or text read only when `ocr_enabled`.
fn with_the_key_off_every_box_is_a_cleaned_row_with_its_text_and_kind() {
    let dir = tempfile::tempdir().unwrap();
    let r = router(&[(TextFree, A), (TextBubble, B)]);
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Some(&r),
        true,
        |o| assert!(!o.profile.preprocessor.ocr_enabled, "premise"),
    );
    assert!(run.outcome.is_completed(), "{:?}", run.outcome);
    assert_eq!(
        rows(&run),
        sorted(vec![
            key((4, 4, 28, 28), "24x24", BlockKind::FreeText),
            key((36, 4, 64, 30), "28x26", BlockKind::Balloon),
        ])
    );
    let regions = mask_region_rects(&run);
    assert!(regions.iter().any(|m| overlaps(m, &A)), "{regions:?}");
    assert!(regions.iter().any(|m| overlaps(m, &B)), "{regions:?}");
}

#[test]
// R10 + R11 (`lenient`): the free_text box A is still a row ("không bỏ sót"), and is NOT
// cleaned (no mask region overlaps it); B is a balloon row and is cleaned. Same row set as the
// off run above. Red if routed-out boxes are dropped from the report, or if A is cleaned.
fn with_lenient_a_free_text_box_is_still_a_row_but_is_not_cleaned() {
    let dir = tempfile::tempdir().unwrap();
    let r = router(&[(TextFree, A), (TextBubble, B)]);
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Some(&r),
        true,
        |_| {},
    );
    assert!(run.outcome.is_completed(), "{:?}", run.outcome);
    assert_eq!(
        rows(&run),
        sorted(vec![
            key((4, 4, 28, 28), "24x24", BlockKind::FreeText),
            key((36, 4, 64, 30), "28x26", BlockKind::Balloon),
        ])
    );
    let regions = mask_region_rects(&run);
    assert!(regions.iter().all(|m| !overlaps(m, &A)), "{regions:?}");
    assert!(regions.iter().any(|m| overlaps(m, &B)), "{regions:?}");
}

#[test]
// R11 + the two-valued kind (maintainer decision 2026-12-13: a block no router detection covers
// is `balloon`, it is cleaned as one today; §16.59 item 2: absence keeps the block): a router
// that sees nothing makes every row `balloon`, and lenient cleans both. Red if absence is
// reported as free_text, or if such rows are left uncleaned.
fn boxes_the_router_does_not_see_are_balloon_rows_and_lenient_cleans_them() {
    let dir = tempfile::tempdir().unwrap();
    let r = router(&[]);
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Some(&r),
        true,
        |_| {},
    );
    assert_eq!(
        rows(&run),
        sorted(vec![
            key((4, 4, 28, 28), "24x24", BlockKind::Balloon),
            key((36, 4, 64, 30), "28x26", BlockKind::Balloon),
        ])
    );
    let regions = mask_region_rects(&run);
    assert!(regions.iter().any(|m| overlaps(m, &A)), "{regions:?}");
    assert!(regions.iter().any(|m| overlaps(m, &B)), "{regions:?}");
}

// ------------------------------------------------------------------ R12 merged boxes

/// C overlaps A and C's centre (25,25) lies inside A, so §9.3 step 4 merges them under `off`
/// into (4,4,40,40). Coverages, by hand: A: tf 1.0, tb = 18x18/576 = 0.5625 -> FreeText;
/// C: tb 1.0, tf = 18x18/900 = 0.36 -> Balloon.
const C: Rect = Rect {
    x1: 10,
    y1: 10,
    x2: 40,
    y2: 40,
};

#[test]
// R12 (a merged box with any balloon member is a balloon row): under `off`, A (free_text) and C
// (balloon) merge into ONE row (4,4,40,40) "36x36" of kind balloon. Red if the merged row takes
// the first member's kind (free_text), or if the report lists the pre-merge boxes (two rows
// that do not match what was cleaned).
fn under_off_a_merged_box_with_a_balloon_member_is_one_balloon_row() {
    let dir = tempfile::tempdir().unwrap();
    let r = router(&[(TextFree, A), (TextBubble, C)]);
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Off,
        &detector(&[A, C]),
        Some(&r),
        true,
        |_| {},
    );
    assert_eq!(
        clean_rects(&run),
        vec![Rect::new(4, 4, 40, 40)],
        "premise: merged"
    );
    assert_eq!(
        rows(&run),
        vec![key((4, 4, 40, 40), "36x36", BlockKind::Balloon)]
    );
}

#[test]
// R10 + R12 (lenient takes A out BEFORE merging, so the same pair is two rows): A free_text
// "24x24" (not cleaned: `#clean.json` holds C alone) and C balloon "30x30". Red if the report
// is built from the pre-routing merge, or loses A.
fn under_lenient_the_same_pair_is_two_rows_and_only_the_balloon_one_is_cleaned() {
    let dir = tempfile::tempdir().unwrap();
    let r = router(&[(TextFree, A), (TextBubble, C)]);
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, C]),
        Some(&r),
        true,
        |_| {},
    );
    assert_eq!(clean_rects(&run), vec![C]);
    assert_eq!(
        rows(&run),
        sorted(vec![
            key((4, 4, 28, 28), "24x24", BlockKind::FreeText),
            key((10, 10, 40, 40), "30x30", BlockKind::Balloon),
        ])
    );
}

#[test]
// R12 + R11: a merged box whose members are ALL free_text is a free_text row, and under off it
// is cleaned. A and A2 (centre (19,19) inside A) merge into (4,4,30,30) "26x26"; one text_free
// detection covers both. Red if free_text is reported only for unmerged boxes, or if off
// skips cleaning a free_text row.
fn under_off_an_all_free_text_merged_box_is_a_free_text_row_and_is_cleaned() {
    let a2 = Rect::new(8, 8, 30, 30);
    let dir = tempfile::tempdir().unwrap();
    let r = router(&[(TextFree, Rect::new(4, 4, 30, 30))]);
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Off,
        &detector(&[A, a2]),
        Some(&r),
        true,
        |_| {},
    );
    assert_eq!(
        rows(&run),
        vec![key((4, 4, 30, 30), "26x26", BlockKind::FreeText)]
    );
    let regions = mask_region_rects(&run);
    assert!(
        regions
            .iter()
            .any(|m| overlaps(m, &Rect::new(4, 4, 30, 30))),
        "{regions:?}"
    );
}

#[test]
// R10 (routed-out boxes get the SAME preprocessing as cleaned ones, on their own): under
// lenient, free A and A2 merge into one row (4,4,30,30) "26x26"; the free 10x10 box T (area 100
// < `box_min_size` 400) is filtered out exactly as it would be if it were cleaned; B stays a
// balloon row. Red if routed-out rows skip the size filter (T appears) or the merge (A and A2
// appear separately).
fn routed_out_boxes_are_merged_and_size_filtered_like_cleaned_ones() {
    let a2 = Rect::new(8, 8, 30, 30);
    let t = Rect::new(40, 40, 50, 50);
    let dir = tempfile::tempdir().unwrap();
    let r = router(&[
        (TextFree, Rect::new(4, 4, 30, 30)),
        (TextFree, t),
        (TextBubble, B),
    ]);
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, a2, B, t]),
        Some(&r),
        true,
        |_| {},
    );
    assert_eq!(
        rows(&run),
        sorted(vec![
            key((4, 4, 30, 30), "26x26", BlockKind::FreeText),
            key((36, 4, 64, 30), "28x26", BlockKind::Balloon),
        ])
    );
}

// ------------------------------------------------------------------ R6 coordinates

#[test]
// R6 (rects in ORIGINAL image coordinates, like `RemovedBox`, so they land on the cleaned page,
// which is written at the original size; OCR reads the BASE image): a 128x256 page with height
// targets 64..128 is scaled by exactly 0.5 (§8.3 step 2), so A and B are base rects; the rows
// are A/0.5 = (8,8,56,56) and B/0.5 = (72,8,128,60) (by hand), with texts from the BASE crops
// ("24x24", "28x26"). Red if rows stay in base coordinates, or OCR crops the original image.
fn rows_are_in_original_coordinates_and_text_is_read_from_the_base_image() {
    let dir = tempfile::tempdir().unwrap();
    let r = router(&[(TextFree, A), (TextBubble, B)]);
    let run = run(
        dir.path(),
        (128, 256),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Some(&r),
        true,
        |o| {
            o.profile.general.input_height_lower_target = 64;
            o.profile.general.input_height_upper_target = 128;
        },
    );
    assert_eq!(
        rows(&run),
        sorted(vec![
            key((8, 8, 56, 56), "24x24", BlockKind::FreeText),
            key((72, 8, 128, 60), "28x26", BlockKind::Balloon),
        ])
    );
}

// ------------------------------------------------------------------ R10 page-level outcomes

#[test]
// R10 (no detected text silently lost): a lenient page whose every box is routed out is the
// ordinary `Skipped { NoTextDetected }` (§16.59 item 5, unchanged) AND still reports both rows
// as free_text. Red if a skipped page's rows are dropped (a skipped outcome carries no
// analytics, so rows must not travel only in analytics).
fn an_all_routed_out_page_is_still_skipped_and_still_reports_every_row() {
    let dir = tempfile::tempdir().unwrap();
    let r = router(&[(TextFree, A), (TextFree, B)]);
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Some(&r),
        true,
        |_| {},
    );
    assert!(
        matches!(
            run.outcome,
            ImageOutcome::Skipped {
                reason: SkipReason::NoTextDetected,
                ..
            }
        ),
        "{:?}",
        run.outcome
    );
    assert_eq!(
        rows(&run),
        sorted(vec![
            key((4, 4, 28, 28), "24x24", BlockKind::FreeText),
            key((36, 4, 64, 30), "28x26", BlockKind::FreeText),
        ])
    );
}

#[test]
// R10 (a processed page with no text still appears, with zero rows, so the CLI can tell
// "processed, nothing found" from "failed"): no detected block -> one page report with no
// rows; the router is not called (§16.59 item 4: no inference on a page with zero blocks).
fn a_page_with_no_detected_box_records_an_empty_page_report_without_inference() {
    let dir = tempfile::tempdir().unwrap();
    let r = router(&[(TextFree, A)]);
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Off,
        &detector(&[]),
        Some(&r),
        true,
        |_| {},
    );
    assert_eq!(r.calls(), 0);
    assert_eq!(
        run.pages,
        vec![PageReport {
            original: run.page.clone(),
            rows: vec![],
        }]
    );
}

#[test]
// R10 (rows describe a cleaned page that exists): a page whose detection fails records no page
// report. Red if rows are recorded before the page's outcome is known.
fn a_failed_page_records_no_report() {
    let dir = tempfile::tempdir().unwrap();
    let r = router(&[]);
    let failing = SharedDetector::new(common::failing_detector());
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Off,
        &failing,
        Some(&r),
        true,
        |_| {},
    );
    assert!(run.outcome.is_failed(), "{:?}", run.outcome);
    assert!(run.pages.is_empty(), "{:?}", run.pages);
}

// ------------------------------------------------------------------ R13

#[test]
// R13 (a report never changes what is cleaned), for both modes: a run with a report (router,
// OCR, sink) and the same run without one (lenient keeps its router, since lenient needs it)
// leave byte-identical `#clean.json` and `#mask_data.json` (root and uuid normalised) and
// byte-identical exported files. Red if the report's OCR read feeds the blacklist, if routed-
// out preprocessing leaks into `#clean.json`, or if classification changes the off path's
// cleaning.
fn a_report_does_not_change_what_is_cleaned_in_either_mode() {
    for mode in [BalloonRouterMode::Off, BalloonRouterMode::Lenient] {
        let with_dir = tempfile::tempdir().unwrap();
        let without_dir = tempfile::tempdir().unwrap();
        let r1 = router(&[(TextFree, A), (TextBubble, B)]);
        let r2 = router(&[(TextFree, A), (TextBubble, B)]);
        let with = run(
            with_dir.path(),
            (64, 64),
            mode,
            &detector(&[A, B]),
            Some(&r1),
            true,
            |_| {},
        );
        let without_router: Option<&dyn BalloonRouter> = match mode {
            BalloonRouterMode::Off => None,
            BalloonRouterMode::Lenient => Some(&r2),
        };
        let without = run(
            without_dir.path(),
            (64, 64),
            mode,
            &detector(&[A, B]),
            without_router,
            false,
            |_| {},
        );
        assert!(with.outcome.is_completed(), "{mode:?}: {:?}", with.outcome);
        assert!(
            without.outcome.is_completed(),
            "{mode:?}: {:?}",
            without.outcome
        );
        assert!(!with.pages.is_empty(), "{mode:?}: premise: the report ran");
        for output in [Output::CleanJson, Output::MaskDataJson] {
            assert_eq!(
                normalised(&with, output),
                normalised(&without, output),
                "{mode:?} {output:?}"
            );
        }
        let files = exported(&with);
        assert!(!files.is_empty(), "{mode:?}: premise: the run exports");
        assert_eq!(files, exported(&without), "{mode:?}");
    }
}

// ------------------------------------------------------------------ R6 strips

#[test]
// R6 on a split long strip (§16.14): rows are in the STRIP's coordinates, so they land on the
// stitched cleaned strip -- not segment-local like `OcrAnalytic.removed`. pc-testkit's strip is
// cut into 4 segments (premise, pinned by d9_strip); the mock detector reports A and B in every
// segment, each segment is at scale 1.0 (height <= 4000, premise), so the expected rows are A
// and B shifted down by the summed heights of the segments above, read from the segment FILES
// (not from the split rows the implementation uses). Under off: 8 rows, one page report named
// after the strip. Red if rows stay segment-local, are offset by the wrong segment, or are
// reported per segment.
fn a_split_strip_reports_rows_in_strip_coordinates_under_one_page() {
    assert_strip_rows_in_strip_coordinates(BalloonRouterMode::Off);
}

#[test]
// R6 + R10 on a split long strip under LENIENT: the routed-out free_text rows (A in every
// segment, produced by the separate routed-out preprocessing) are shifted by the segment's split
// row exactly like the cleaned balloon rows (B). Same 8 expected rows as the off case. Red if
// only cleaned rows are moved into strip coordinates, or routed-out rows are dropped on strips.
fn under_lenient_a_split_strips_free_text_rows_are_shifted_like_its_balloon_rows() {
    assert_strip_rows_in_strip_coordinates(BalloonRouterMode::Lenient);
}

/// The body of the two strip tests: A free_text and B balloon reported in every segment, in
/// strip coordinates, under one page report named after the strip.
fn assert_strip_rows_in_strip_coordinates(mode: BalloonRouterMode) {
    let dir = tempfile::tempdir().unwrap();
    let mut options = common::options(&dir.path().join("cache"), &dir.path().join("out"));
    options.profile.text_detector.balloon_router = mode;
    options.profile.general.preferred_file_type = ".png".to_string();
    options.profile.preprocessor.box_padding_initial = 0;
    options.profile.preprocessor.box_right_padding_initial = 0;
    options.save_only = Some(pc_pipeline::SaveOnly::Cleaned);
    options.skips.denoise = true;
    let strip = pc_testkit::paths::long_strip();
    let r = router(&[(TextFree, A), (TextBubble, B)]);
    let provider = detector(&[A, B]);
    let ocr = SizeEchoFactory(SizeEcho);
    let sink = CollectingReportSink::new();
    let ctx = PipelineCtx::new(&provider)
        .with_router(&r)
        .with_ocr(&ocr)
        .with_report_sink(&sink);
    let outcome = pc_pipeline::process_image_with_splitting(&strip, &options, &ctx);
    assert!(outcome.is_completed(), "{outcome:?}");
    assert_eq!(r.calls(), 4, "premise: one classification per segment");

    let splits = std::fs::read_dir(&options.cache_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.to_string_lossy().ends_with(pc_pipeline::SPLITS_SUFFIX))
        .expect("the split manifest is in the cache");
    let manifest: pc_pipeline::SplitManifest =
        serde_json::from_str(&std::fs::read_to_string(splits).unwrap()).unwrap();
    assert_eq!(manifest.segments.len(), 4, "premise");
    let mut expected = Vec::new();
    let mut offset = 0_i32;
    for segment in &manifest.segments {
        let (_, height) = image::image_dimensions(segment).unwrap();
        assert!(height <= 4000, "premise: scale 1.0");
        for (rect, text, kind) in [
            (A, "24x24", BlockKind::FreeText),
            (B, "28x26", BlockKind::Balloon),
        ] {
            expected.push(key(
                (rect.x1, rect.y1 + offset, rect.x2, rect.y2 + offset),
                text,
                kind,
            ));
        }
        offset += height as i32;
    }
    let pages = sink.pages();
    assert_eq!(pages.len(), 1, "{pages:?}");
    assert_eq!(pages[0].original, strip);
    let mut got: Vec<RowKey> = pages[0]
        .rows
        .iter()
        .map(|r| {
            key(
                (r.rect.x1, r.rect.y1, r.rect.x2, r.rect.y2),
                &r.text,
                r.kind,
            )
        })
        .collect();
    got.sort();
    assert_eq!(got, sorted(expected));
}

// ------------------------------------------------------------------ DEVIATION(9)-style read

/// OCR double that FAILS on a crop `fail_width` wide and echoes the size otherwise.
struct FailOnWidth(u32);

impl OcrEngine for FailOnWidth {
    fn languages(&self) -> &[Language] {
        &[Language::Japanese, Language::English]
    }
    fn recognize(&self, crop: &image::DynamicImage) -> Result<String, StageError> {
        if crop.width() == self.0 {
            return Err(StageError::Inference("OCR failed on this crop".into()));
        }
        Ok(format!("{}x{}", crop.width(), crop.height()))
    }
}

struct FailOnWidthFactory(FailOnWidth);

impl OcrEngineFactory for FailOnWidthFactory {
    fn engine_for(&self, _lang: Option<Language>) -> Option<&dyn OcrEngine> {
        Some(&self.0)
    }
}

#[test]
// DK-4 brief item 5 (an OCR read failure keeps the row with EMPTY text, DEVIATION(9) fail-open:
// never lose a detected box because OCR broke): the report engine fails on A's 24-px-wide crop
// only -> the page still completes, A is a row with text "" and its kind, B keeps "28x26", and
// A is still cleaned under off. Red if the failed read drops A's row, fails the page, or puts
// an error string in the text column.
fn a_failed_ocr_read_keeps_the_row_with_empty_text_and_the_page_completes() {
    let dir = tempfile::tempdir().unwrap();
    let r = router(&[(TextFree, A), (TextBubble, B)]);
    let factory = FailOnWidthFactory(FailOnWidth(24));
    let run = run_with(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Some(&r),
        Some(&factory),
        |_| {},
    );
    assert!(run.outcome.is_completed(), "{:?}", run.outcome);
    assert_eq!(
        rows(&run),
        sorted(vec![
            key((4, 4, 28, 28), "", BlockKind::FreeText),
            key((36, 4, 64, 30), "28x26", BlockKind::Balloon),
        ])
    );
    let regions = mask_region_rects(&run);
    assert!(regions.iter().any(|m| overlaps(m, &A)), "{regions:?}");
}

// ------------------------------------------------------------------ order

/// Below A, same width: under lenient a balloon row that is cleaned while A is routed out.
const D: Rect = Rect {
    x1: 4,
    y1: 36,
    x2: 28,
    y2: 60,
};

#[test]
// DK-4 brief item 5 ("sorted in reading order"): under lenient the routed-out free_text row A
// (top) and the cleaned balloon row D (below it, same x) are listed A then D -- one reading
// order over both lists, not "cleaned rows, then routed-out rows". A's key is lower than D's in
// either direction (x equal, y 4 < 36), so the expectation does not depend on RTL. Red if the
// two lists are concatenated (D, A).
fn rows_are_listed_in_reading_order_across_cleaned_and_routed_out_boxes() {
    let dir = tempfile::tempdir().unwrap();
    let r = router(&[(TextFree, A), (TextBubble, D)]);
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, D]),
        Some(&r),
        true,
        |_| {},
    );
    assert!(run.outcome.is_completed(), "{:?}", run.outcome);
    assert_eq!(clean_rects(&run), vec![D], "premise: only D is cleaned");
    assert_eq!(run.pages.len(), 1);
    let in_order: Vec<(Rect, BlockKind)> =
        run.pages[0].rows.iter().map(|r| (r.rect, r.kind)).collect();
    assert_eq!(
        in_order,
        vec![(A, BlockKind::FreeText), (D, BlockKind::Balloon)]
    );
}

// ------------------------------------------------------------------ scale by truncation, G1

/// Base-space rects on a 96x96 page scaled by exactly 0.75 (heights 72/72: §8.3 step 2,
/// `target_lower >= target_upper` -> scale = 72/96). Chosen so that x / 0.75 is NOT an integer:
/// truncation and rounding give different originals.
const P: Rect = Rect {
    x1: 5,
    y1: 5,
    x2: 29,
    y2: 29,
};
const Q: Rect = Rect {
    x1: 37,
    y1: 5,
    x2: 65,
    y2: 31,
};

fn three_quarter_scale(o: &mut PipelineOptions) {
    o.profile.general.input_height_lower_target = 72;
    o.profile.general.input_height_upper_target = 72;
}

#[test]
// R6 (the row rect is `scale_to_original(tight, scale)`, the same TRUNCATING call
// `OcrAnalytic.removed` uses, so columns 2-5 match today's coordinates): at scale 0.75,
// P (5,5,29,29) -> (6,6,38,38) and Q (37,5,65,31) -> (49,6,86,41), by hand: 5/0.75 = 6.67 -> 6,
// 29/0.75 = 38.67 -> 38, 37/0.75 = 49.33 -> 49, 65/0.75 = 86.67 -> 86, 31/0.75 = 41.33 -> 41.
// Texts come from the BASE crops ("24x24", "28x26"). Red if the rect is rounded (7, 39, 87),
// multiplied instead of divided, or left in base space.
fn rows_are_scaled_to_original_by_truncation_like_removed_boxes() {
    let dir = tempfile::tempdir().unwrap();
    let r = router(&[(TextFree, P), (TextBubble, Q)]);
    let run = run(
        dir.path(),
        (96, 96),
        BalloonRouterMode::Off,
        &detector(&[P, Q]),
        Some(&r),
        true,
        three_quarter_scale,
    );
    assert!(run.outcome.is_completed(), "{:?}", run.outcome);
    assert_eq!(
        rows(&run),
        sorted(vec![
            key((6, 6, 38, 38), "24x24", BlockKind::FreeText),
            key((49, 6, 86, 41), "28x26", BlockKind::Balloon),
        ])
    );
}

#[test]
// Fable detect-kind ruling graft G1 (the CSV cannot drift from what was masked): on the 0.75
// page, the report's CLEANED rows equal, as a set, `scale_to_original` of this run's own
// `#clean.json` text boxes -- under off every row (2, a hard-coded count), under lenient the
// balloon rows (1: P is routed out). A consistency gate between two artifacts of one run; the
// literal coordinates are pinned by the truncation test above. Red if cleaned rows are
// recomputed from anything but the run's final text boxes (e.g. the raw blocks), or scaled with
// a different function than the one `#clean.json`'s boxes would get.
fn the_cleaned_rows_are_exactly_this_runs_clean_json_boxes_scaled_to_original() {
    for (mode, cleaned_count) in [(BalloonRouterMode::Off, 2), (BalloonRouterMode::Lenient, 1)] {
        let dir = tempfile::tempdir().unwrap();
        let r = router(&[(TextFree, P), (TextBubble, Q)]);
        let run = run(
            dir.path(),
            (96, 96),
            mode,
            &detector(&[P, Q]),
            Some(&r),
            true,
            three_quarter_scale,
        );
        assert!(run.outcome.is_completed(), "{mode:?}: {:?}", run.outcome);
        let page = pc_pipeline::checkpoint::read_page(&entry(&run).for_output(Output::CleanJson))
            .expect("#clean.json");
        assert_eq!(page.scale, 0.75, "premise");
        let mut from_clean: Vec<Rect> = page
            .text_boxes
            .iter()
            .map(|tb| pc_preprocess::scale_to_original(tb.rect, page.scale))
            .collect();
        from_clean.sort_by_key(|r| (r.x1, r.y1, r.x2, r.y2));
        let mut cleaned_rows: Vec<Rect> = run.pages[0]
            .rows
            .iter()
            .filter(|row| mode == BalloonRouterMode::Off || row.kind == BlockKind::Balloon)
            .map(|row| row.rect)
            .collect();
        cleaned_rows.sort_by_key(|r| (r.x1, r.y1, r.x2, r.y2));
        assert_eq!(cleaned_rows.len(), cleaned_count, "{mode:?}");
        assert_eq!(cleaned_rows, from_clean, "{mode:?}");
    }
}

// ------------------------------------------------------------------ G2, G3

/// A 30x30 free-text block X with a 10x10 balloon block T inside it. T (area 100) is below
/// `box_min_size` (400): preprocessing removes it whatever the router decides.
/// Coverages by hand: X: tf 1.0 (inside the text_free detection = X), tb = 100/900 = 0.11 ->
/// FreeText. T: tb 1.0, tf 1.0 (also inside X's text_free detection) -> `tf > tb` is false ->
/// Balloon.
const X: Rect = Rect {
    x1: 4,
    y1: 4,
    x2: 34,
    y2: 34,
};
const T: Rect = Rect {
    x1: 14,
    y1: 14,
    x2: 24,
    y2: 24,
};

#[test]
// Fable detect-kind ruling graft G2 -- PINS TODAY'S BEHAVIOUR OF A KNOWN LIMIT, NOT A GUARANTEE:
// the containment join also counts a block that `filter_boxes` removed but that lies inside
// another box. Under off, X's row is `balloon` only because the size-filtered T sits inside it.
// The ruling's bound on the limit is pinned in the same test: under lenient X is routed out and
// its row stays `free_text` (a routed-out row is never anything else), and T, filtered, is no
// row. If this ever needs to change, `TextBox.kind` is the fix and needs its own ruling.
fn known_limit_a_size_filtered_balloon_block_inside_a_box_makes_its_off_row_balloon() {
    let off_dir = tempfile::tempdir().unwrap();
    let r = router(&[(TextFree, X), (TextBubble, T)]);
    let off = run(
        off_dir.path(),
        (64, 64),
        BalloonRouterMode::Off,
        &detector(&[X, T]),
        Some(&r),
        true,
        |_| {},
    );
    assert_eq!(clean_rects(&off), vec![X], "premise: T is size-filtered");
    assert_eq!(
        rows(&off),
        vec![key((4, 4, 34, 34), "30x30", BlockKind::Balloon)]
    );

    let lenient_dir = tempfile::tempdir().unwrap();
    let r = router(&[(TextFree, X), (TextBubble, T)]);
    let lenient = run(
        lenient_dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[X, T]),
        Some(&r),
        true,
        |_| {},
    );
    assert_eq!(
        rows(&lenient),
        vec![key((4, 4, 34, 34), "30x30", BlockKind::FreeText)]
    );
}

fn japanese_block(rect: Rect, kind: BlockKind) -> pc_core::DetectedBlock {
    pc_core::DetectedBlock {
        rect,
        language: Some(Language::Japanese),
        confidence: 0.9,
        mask_coverage: 1.0,
        classification: Some(pc_core::BlockClassification {
            kind,
            tb: 0.0,
            tf: 0.0,
        }),
    }
}

#[test]
// Fable detect-kind ruling graft G3 as AMENDED by the shared-detect ruling's Addendum 2
// (2026-12-13: "the empty member set IS reachable"; "unreachable" is withdrawn and holds only for
// padding >= 0). First half, scoped to non-negative padding: over five layouts run through the
// REAL `pc_preprocess::run` with the DEFAULT (positive) tight padding on a 64x64 canvas -- a
// block flush with the canvas corner (padding clamped), a merged pair (C's centre inside A), a
// pair whose small member is size-filtered, two disjoint blocks, a merged pair (A2's centre
// inside A) -- every resulting text box CONTAINS at least one of the page's blocks, so step 1
// (today's `contains_rect` join) decides it. Box count 1+1+1+2+1 = 6, hand-derived. Second half
// (Addendum 2 decision (b)): a box disjoint from every block takes the kind of the block whose
// centre is nearest (step 3), and only a page with NO block at all is an error. Red if
// preprocessing ever yields a box with no contained member at positive padding, if a disjoint
// box is an error or takes the farther block's kind, or if an empty block list gets a label.
fn at_positive_padding_every_box_contains_a_block_a_disjoint_box_takes_the_nearest_kind_and_no_block_is_an_error(
) {
    use BlockKind::{Balloon, FreeText};
    let c = Rect::new(10, 10, 40, 40);
    let a2 = Rect::new(8, 8, 30, 30);
    let corner = Rect::new(0, 0, 24, 24);
    let tiny = Rect::new(40, 40, 50, 50);
    let layouts: Vec<Vec<pc_core::DetectedBlock>> = vec![
        vec![japanese_block(corner, FreeText)],
        vec![japanese_block(A, FreeText), japanese_block(c, Balloon)],
        vec![japanese_block(A, FreeText), japanese_block(tiny, Balloon)],
        vec![japanese_block(A, Balloon), japanese_block(B, FreeText)],
        vec![japanese_block(A, FreeText), japanese_block(a2, FreeText)],
    ];
    let mut checked = 0;
    for blocks in layouts {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("base.png");
        common::write_page(dir.path(), "base.png", (64, 64));
        let page = pc_core::PageDataRaw {
            schema_version: pc_core::SCHEMA_VERSION,
            original_path: base.clone(),
            base_image: common::handle(&base),
            raw_mask: common::handle(&base),
            scale: 1.0,
            image_size: (64, 64),
            blocks: blocks.clone(),
        };
        let mut config = pc_config::Profile::default().preprocessor;
        config.ocr_enabled = false;
        assert!(config.box_padding_initial > 0, "premise: real padding");
        let output = pc_preprocess::run(
            pc_preprocess::PreprocessInput {
                schema_version: pc_core::SCHEMA_VERSION,
                page,
                config,
                performing_ocr: false,
            },
            None,
        )
        .unwrap();
        for text_box in &output.page.text_boxes {
            assert!(
                blocks.iter().any(|b| text_box.rect.contains_rect(&b.rect)),
                "{text_box:?} contains none of {blocks:?}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 6);
    // Disjoint box (50,50,60,60), centre (55,55): B's centre (50,17) is nearer than A's (16,16).
    assert_eq!(
        pc_pipeline::report::kind_of_box(
            Rect::new(50, 50, 60, 60),
            &[japanese_block(A, FreeText), japanese_block(B, Balloon)]
        )
        .unwrap(),
        Balloon
    );
    assert!(pc_pipeline::report::kind_of_box(Rect::new(50, 50, 60, 60), &[]).is_err());
}

#[test]
// R12 merge rule, pure (Fable detect-kind ruling 2, two-valued: "Balloon if any member is Balloon,
// else FreeText"), independent of member order: a box containing a free_text and a balloon
// block is Balloon with either block first; one containing only free_text blocks is FreeText; a
// block OUTSIDE the box does not vote (an outside balloon leaves an all-free_text box free_text);
// a member with no classification is an error, never a label. Red if the first or last
// member's kind wins, if FreeText beats Balloon, if containment is ignored, or if an
// unclassified member is silently treated as either kind.
fn kind_of_box_is_balloon_if_any_member_is_balloon_whatever_the_order() {
    use pc_pipeline::report::kind_of_box;
    use BlockKind::{Balloon, FreeText};
    let tight = Rect::new(0, 0, 40, 40);
    let inner_1 = Rect::new(2, 2, 20, 20);
    let inner_2 = Rect::new(20, 20, 38, 38);
    let outside = Rect::new(41, 0, 60, 20);
    let free_1 = japanese_block(inner_1, FreeText);
    let free_2 = japanese_block(inner_2, FreeText);
    let balloon_2 = japanese_block(inner_2, Balloon);
    let balloon_outside = japanese_block(outside, Balloon);
    assert_eq!(
        kind_of_box(tight, &[free_1.clone(), balloon_2.clone()]).unwrap(),
        Balloon
    );
    assert_eq!(
        kind_of_box(tight, &[balloon_2, free_1.clone()]).unwrap(),
        Balloon
    );
    assert_eq!(
        kind_of_box(tight, &[free_1.clone(), free_2.clone(), balloon_outside]).unwrap(),
        FreeText
    );
    let mut unclassified = free_2;
    unclassified.classification = None;
    assert!(kind_of_box(tight, &[free_1, unclassified]).is_err());
}

#[test]
// R6 pure half (the row function, shared with SD-3): `report_row` keeps the text it is given,
// takes its kind from the join, and scales the BASE rect with the truncating
// `scale_to_original`: (5,5,29,29) at 0.75 -> (6,6,38,38), by hand as in the truncation test.
// Red if the row is rounded, left in base space, or takes its kind from anywhere but the join.
fn report_row_scales_the_base_rect_by_truncation_and_takes_the_joined_kind() {
    let text_box = pc_core::TextBox {
        rect: P,
        language: Some(Language::Japanese),
    };
    let row = pc_pipeline::report::report_row(
        &text_box,
        &[japanese_block(P, BlockKind::FreeText)],
        0.75,
        "hello".to_string(),
    )
    .unwrap();
    assert_eq!(
        row,
        pc_core::ReportRow {
            rect: Rect::new(6, 6, 38, 38),
            text: "hello".to_string(),
            kind: BlockKind::FreeText,
        }
    );
}

// ------------------------------------------------------------------ rows only after export

/// A regular file whose path is then used as a directory: an output dir below it cannot be
/// created, so the export (and only the export) fails.
fn unwritable_output_dir(root: &Path) -> PathBuf {
    let blocker = root.join("blocker");
    std::fs::write(&blocker, b"not a directory").unwrap();
    blocker.join("out")
}

#[test]
// R10 + the `ReportSink` contract ("recorded once, after that page's export ... A failed page
// records nothing"), on the EXPORT step: same page, router, OCR and sink; with a writable output
// dir the page completes and records 1 page report (anti-vacuity), with an output dir below a
// regular file the page is `Failed { step: Export }` and records NOTHING, although its rows were
// built (the router was asked). Red if rows are recorded before the export is known to succeed.
fn a_page_whose_export_fails_records_no_report() {
    let ok_dir = tempfile::tempdir().unwrap();
    let r = router(&[(TextFree, A), (TextBubble, B)]);
    let ok = run(
        ok_dir.path(),
        (64, 64),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Some(&r),
        true,
        |_| {},
    );
    assert!(ok.outcome.is_completed(), "{:?}", ok.outcome);
    assert_eq!(ok.pages.len(), 1, "anti-vacuity: a successful page records");

    let dir = tempfile::tempdir().unwrap();
    let out = unwritable_output_dir(dir.path());
    let r = router(&[(TextFree, A), (TextBubble, B)]);
    let failed = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Some(&r),
        true,
        move |o| o.output_dir = out,
    );
    match &failed.outcome {
        ImageOutcome::Failed { step, .. } => assert_eq!(*step, pc_core::Step::Export),
        other => panic!("expected Failed at Export, got {other:?}"),
    }
    assert_eq!(
        r.calls(),
        1,
        "premise: the page was classified, rows were built"
    );
    assert!(failed.pages.is_empty(), "{:?}", failed.pages);
}

#[test]
// The same contract on the split-strip path: the strip's 4 segments are each classified (4
// router calls, so rows exist for every segment), the merged export fails (output dir below a
// regular file) -> `Failed { step: Export }` and the sink holds NOTHING. Red if the strip records
// its rows before, or regardless of, the merged export's result.
fn a_split_strip_whose_merged_export_fails_records_no_report() {
    let dir = tempfile::tempdir().unwrap();
    let out = unwritable_output_dir(dir.path());
    let mut options = common::options(&dir.path().join("cache"), &out);
    options.profile.general.preferred_file_type = ".png".to_string();
    options.save_only = Some(pc_pipeline::SaveOnly::Cleaned);
    options.skips.denoise = true;
    let strip = pc_testkit::paths::long_strip();
    let r = router(&[(TextFree, A), (TextBubble, B)]);
    let provider = detector(&[A, B]);
    let ocr = SizeEchoFactory(SizeEcho);
    let sink = CollectingReportSink::new();
    let ctx = PipelineCtx::new(&provider)
        .with_router(&r)
        .with_ocr(&ocr)
        .with_report_sink(&sink);
    let outcome = pc_pipeline::process_image_with_splitting(&strip, &options, &ctx);
    match &outcome {
        ImageOutcome::Failed { step, .. } => assert_eq!(*step, pc_core::Step::Export),
        other => panic!("expected Failed at Export, got {other:?}"),
    }
    assert_eq!(r.calls(), 4, "premise: every segment was classified");
    assert!(sink.pages().is_empty(), "{:?}", sink.pages());
}

// ------------------------------------------------------------------ OCR enabled

/// F: a third 26x26 block, below A, routed out like A ("26x26").
const F: Rect = Rect {
    x1: 4,
    y1: 36,
    x2: 30,
    y2: 62,
};

#[test]
// Fable detect-kind ruling 2(iii) ("routed-out rows = `PreprocessStage::run` over the routed-out
// blocks alone, same config and `ctx.ocr`") with the cleaning pass ON: `ocr_enabled = true` and a
// blacklist matching "24x24". Under lenient A and F are routed out, B is cleaned. The routed-out
// preprocessing runs the same blacklist pass, so A (read "24x24") is no row, exactly as it would
// not be cleaned; F ("26x26") and B ("28x26") are rows with their FULL text, because the report's
// own read ignores the cleaning blacklist (a box surviving the blacklist would otherwise read
// as ""). Red if the routed-out preprocessing gets no OCR factory (A would be a row), or if the
// report read applies the cleaning gates (texts would be empty).
fn routed_out_rows_go_through_the_same_ocr_blacklist_and_keep_their_report_text() {
    let dir = tempfile::tempdir().unwrap();
    let r = router(&[(TextFree, A), (TextFree, F), (TextBubble, B)]);
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, F, B]),
        Some(&r),
        true,
        |o| {
            o.profile.preprocessor.ocr_enabled = true;
            o.profile.preprocessor.ocr_blacklist_pattern = "24x24".to_string();
        },
    );
    assert!(run.outcome.is_completed(), "{:?}", run.outcome);
    assert_eq!(clean_rects(&run), vec![B], "premise: only B is cleaned");
    assert_eq!(
        rows(&run),
        sorted(vec![
            key((4, 36, 30, 62), "26x26", BlockKind::FreeText),
            key((36, 4, 64, 30), "28x26", BlockKind::Balloon),
        ])
    );
}

/// OCR double that reads "..." (fully matched by the default blacklist
/// `[～．ー！？０-９~.!?0-9-]*`) on a 24-px-wide crop, and the crop size otherwise.
struct DotsOnWidth24;

impl OcrEngine for DotsOnWidth24 {
    fn languages(&self) -> &[Language] {
        &[Language::Japanese, Language::English]
    }
    fn recognize(&self, crop: &image::DynamicImage) -> Result<String, StageError> {
        if crop.width() == 24 {
            return Ok("...".to_string());
        }
        Ok(format!("{}x{}", crop.width(), crop.height()))
    }
}

struct DotsFactory(DotsOnWidth24);

impl OcrEngineFactory for DotsFactory {
    fn engine_for(&self, _lang: Option<Language>) -> Option<&dyn OcrEngine> {
        Some(&self.0)
    }
}

/// `#raw.json`'s blocks with every `classification` removed, as JSON (paths excluded).
fn raw_blocks_without_kind(run: &Run) -> String {
    let mut raw = pc_pipeline::checkpoint::read_page_raw(&entry(run).for_output(Output::RawJson))
        .expect("#raw.json");
    for block in &mut raw.blocks {
        block.classification = None;
    }
    serde_json::to_string(&(raw.scale, raw.image_size, &raw.blocks)).unwrap()
}

#[test]
// R13 + DK-4 brief item 5 under the SHIPPED default `ocr_enabled = true` (default blacklist),
// OCR injected in both runs, for off and lenient: (a) the report's rows are B "28x26" balloon
// only -- A read "..." is blacklisted by the cleaning pass, so it is neither cleaned nor a row --
// and B's text is the full read, not blanked by the cleaning blacklist; (b) the run with a sink
// and the run without leave byte-identical `#clean.json`, `#mask_data.json` (root/uuid
// normalised) and exported files, and the same `#raw.json` blocks once the kind key is removed
// (the one allowed difference). Red if the report read keeps the cleaning gates when
// `ocr_enabled` is on (B's text ""), or if a sink changes anything cleaning produces.
fn with_the_shipped_ocr_default_a_report_changes_no_cleaning_output_and_reads_full_text() {
    let shipped = pc_config::Profile::default().preprocessor;
    assert!(
        shipped.ocr_enabled,
        "premise: the shipped default reads OCR"
    );
    for mode in [BalloonRouterMode::Off, BalloonRouterMode::Lenient] {
        let edit = |o: &mut PipelineOptions| {
            o.profile.preprocessor.ocr_enabled = true;
            o.profile.preprocessor.ocr_blacklist_pattern = shipped.ocr_blacklist_pattern.clone();
            o.profile.preprocessor.ocr_max_size = shipped.ocr_max_size;
        };
        let factory = DotsFactory(DotsOnWidth24);
        let with_dir = tempfile::tempdir().unwrap();
        let r1 = router(&[(TextFree, A), (TextBubble, B)]);
        let with = run_full(
            with_dir.path(),
            (64, 64),
            mode,
            &detector(&[A, B]),
            Some(&r1),
            Some(&factory),
            true,
            edit,
        );
        let without_dir = tempfile::tempdir().unwrap();
        let r2 = router(&[(TextFree, A), (TextBubble, B)]);
        let without_router: Option<&dyn BalloonRouter> = match mode {
            BalloonRouterMode::Off => None,
            BalloonRouterMode::Lenient => Some(&r2),
        };
        let without = run_full(
            without_dir.path(),
            (64, 64),
            mode,
            &detector(&[A, B]),
            without_router,
            Some(&factory),
            false,
            edit,
        );
        assert!(with.outcome.is_completed(), "{mode:?}: {:?}", with.outcome);
        assert!(
            without.outcome.is_completed(),
            "{mode:?}: {:?}",
            without.outcome
        );
        assert_eq!(
            rows(&with),
            vec![key((36, 4, 64, 30), "28x26", BlockKind::Balloon)],
            "{mode:?}"
        );
        assert_eq!(
            clean_rects(&with),
            vec![B],
            "{mode:?}: premise: A blacklisted"
        );
        for output in [Output::CleanJson, Output::MaskDataJson] {
            assert_eq!(
                normalised(&with, output),
                normalised(&without, output),
                "{mode:?} {output:?}"
            );
        }
        assert_eq!(
            raw_blocks_without_kind(&with),
            raw_blocks_without_kind(&without),
            "{mode:?}"
        );
        let files = exported(&with);
        assert!(!files.is_empty(), "{mode:?}: premise: the run exports");
        assert_eq!(files, exported(&without), "{mode:?}");
    }
}

// ------------------------------------------------------------------ member selection (Addendum 2)

#[test]
// Shared-detect ruling Addendum 2 (b), step 1 before step 2 ("stops at the first step that finds
// any"; "It is today's join whenever today's join answers"): a box (0,0,40,40) that CONTAINS a
// free_text block (2,2,20,20) and merely OVERLAPS a balloon block (30,30,50,50) is FreeText --
// the overlapping block does not vote. Red if overlap is consulted when containment answers
// (Balloon), or the steps are swapped.
fn step_one_containment_wins_over_step_two_overlap() {
    use BlockKind::{Balloon, FreeText};
    let kind = pc_pipeline::report::kind_of_box(
        Rect::new(0, 0, 40, 40),
        &[
            japanese_block(Rect::new(2, 2, 20, 20), FreeText),
            japanese_block(Rect::new(30, 30, 50, 50), Balloon),
        ],
    )
    .unwrap();
    assert_eq!(kind, FreeText);
}

#[test]
// Addendum 2 (b), step 2 with Balloon dominating: box (0,0,40,40) contains no block; a free_text
// block (30,10,50,30) and a balloon block (35,35,75,75) both overlap it with positive area, and a
// balloon block (0,60,10,70) touches nothing. Members = the two overlapping blocks -> Balloon.
// The free_text block's centre (40,20) is the NEAREST to the box centre (20,20) (distance 20 vs
// ~49 and ~42), so skipping step 2 (going straight to step 3) gives FreeText. A block touching
// a box only along an edge has zero overlap area and does not count for step 2 (second case).
// Red if step 2 is dropped, or zero-area contact counts as overlap.
fn step_two_overlapping_blocks_vote_with_balloon_dominating() {
    use pc_pipeline::report::kind_of_box;
    use BlockKind::{Balloon, FreeText};
    let free_overlapping = japanese_block(Rect::new(30, 10, 50, 30), FreeText);
    let balloon_overlapping = japanese_block(Rect::new(35, 35, 75, 75), Balloon);
    let balloon_apart = japanese_block(Rect::new(0, 60, 10, 70), Balloon);
    assert_eq!(
        kind_of_box(
            Rect::new(0, 0, 40, 40),
            &[free_overlapping, balloon_overlapping, balloon_apart]
        )
        .unwrap(),
        Balloon
    );
    // Edge contact only: box (50,0,60,20), centre (55,10). A balloon block (30,0,50,20) touches
    // its left edge with ZERO area (centre (40,10), distance 15); a free_text block (62,0,72,20)
    // does not touch it (centre (67,10), distance 12, the nearest). Nothing overlaps with
    // positive area, so step 3 decides: FreeText. If edge contact counted as overlap, step 2
    // would pick the balloon alone.
    assert_eq!(
        kind_of_box(
            Rect::new(50, 0, 60, 20),
            &[
                japanese_block(Rect::new(30, 0, 50, 20), Balloon),
                japanese_block(Rect::new(62, 0, 72, 20), FreeText),
            ]
        )
        .unwrap(),
        FreeText
    );
}

#[test]
// Addendum 2 (b), step 3 ("the single block whose centre is nearest the box's centre (ties:
// first in detection order)"): box (100,100,110,110), centre (105,105), overlaps nothing.
// (i) Detection order: balloon at (0,0,10,10) (centre (5,5), far) FIRST, free_text at
// (80,80,90,90) (centre (85,85), near) second -> FreeText, the nearest, not the first.
// (ii) Tie: free_text (80,100,90,110) and balloon (120,100,130,110) are both 20 from the centre;
// the first in detection order (free_text) wins. Red if step 3 takes the first block, the
// farthest block, or the last of tied blocks.
fn step_three_takes_the_nearest_centre_and_the_first_block_on_a_tie() {
    use pc_pipeline::report::kind_of_box;
    use BlockKind::{Balloon, FreeText};
    let tight = Rect::new(100, 100, 110, 110);
    assert_eq!(
        kind_of_box(
            tight,
            &[
                japanese_block(Rect::new(0, 0, 10, 10), Balloon),
                japanese_block(Rect::new(80, 80, 90, 90), FreeText),
            ]
        )
        .unwrap(),
        FreeText
    );
    assert_eq!(
        kind_of_box(
            tight,
            &[
                japanese_block(Rect::new(80, 100, 90, 110), FreeText),
                japanese_block(Rect::new(120, 100, 130, 110), Balloon),
            ]
        )
        .unwrap(),
        FreeText
    );
}

#[test]
// Addendum 2 (b) on the real pipeline (the case behind review finding F2): with NEGATIVE tight
// padding -- legal, `profile.validate()` accepts it -- the tight boxes no longer contain their
// blocks. For `box_padding_initial = -1`, `-40` (boxes inverted, step 3) and
// `box_right_padding_initial = -4`, `-40`, under off with A free_text and B balloon: the run
// WITH a report sink completes exactly like the run without one (byte-identical exported files)
// and reports exactly two rows. For the first three (the profiles Addendum 2 measured) the left
// row (A's box) is free_text and the right one (B's box) balloon. For
// `box_right_padding_initial = -40` the kinds are NOT asserted: B's box becomes (36,4,24,30),
// centre (30,17), which step 3 maps to A (centre (16,16), distance 14) rather than B (centre
// (50,17), distance 20), so the ruled rule labels it free_text -- an open question escalated to
// the coordinator, not pinned here. Red if a report fails a page that cleans fine (the F2
// defect: "contains none of the page's detected blocks"), or, in a measured case, labels a box
// from the wrong block.
fn negative_padding_report_runs_complete_like_plain_runs_and_label_the_measured_cases() {
    type Edit = fn(&mut PipelineOptions);
    let cases: [(&str, Edit, bool); 4] = [
        (
            "box_padding_initial -1",
            |o| o.profile.preprocessor.box_padding_initial = -1,
            true,
        ),
        (
            "box_padding_initial -40",
            |o| o.profile.preprocessor.box_padding_initial = -40,
            true,
        ),
        (
            "box_right_padding_initial -4",
            |o| o.profile.preprocessor.box_right_padding_initial = -4,
            true,
        ),
        (
            "box_right_padding_initial -40",
            |o| o.profile.preprocessor.box_right_padding_initial = -40,
            false,
        ),
    ];
    for (label, edit, kinds_ruled) in cases {
        let plain_dir = tempfile::tempdir().unwrap();
        let plain = run(
            plain_dir.path(),
            (64, 64),
            BalloonRouterMode::Off,
            &detector(&[A, B]),
            None,
            false,
            |o| {
                edit(o);
                assert!(o.profile.validate().is_ok(), "premise: a legal profile");
            },
        );
        let report_dir = tempfile::tempdir().unwrap();
        let r = router(&[(TextFree, A), (TextBubble, B)]);
        let reported = run(
            report_dir.path(),
            (64, 64),
            BalloonRouterMode::Off,
            &detector(&[A, B]),
            Some(&r),
            true,
            edit,
        );
        assert!(
            plain.outcome.is_completed(),
            "{label}: premise: {:?}",
            plain.outcome
        );
        assert!(
            reported.outcome.is_completed(),
            "{label}: {:?}",
            reported.outcome
        );
        let files = exported(&plain);
        assert!(!files.is_empty(), "{label}: premise: the run exports");
        assert_eq!(exported(&reported), files, "{label}");
        assert_eq!(reported.pages.len(), 1, "{label}");
        assert_eq!(reported.pages[0].rows.len(), 2, "{label}");
        if !kinds_ruled {
            continue;
        }
        let mut by_centre_x: Vec<(i64, BlockKind)> = reported.pages[0]
            .rows
            .iter()
            .map(|row| (i64::from(row.rect.x1) + i64::from(row.rect.x2), row.kind))
            .collect();
        by_centre_x.sort_by_key(|(x, _)| *x);
        let kinds: Vec<BlockKind> = by_centre_x.into_iter().map(|(_, kind)| kind).collect();
        assert_eq!(
            kinds,
            vec![BlockKind::FreeText, BlockKind::Balloon],
            "{label}: {:?}",
            reported.pages[0].rows
        );
    }
}
