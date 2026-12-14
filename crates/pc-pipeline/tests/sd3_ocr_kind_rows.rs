//! Task SD-3 (shared detect; ratification pending) -- the pipeline half of `ocr --format csv`:
//! an `ocr` run (`performing_ocr`) with a report sink records one row per detected text box,
//! with its OCR text, its ORIGINAL-image rect and its `kind`.
//!
//! Requirements, each test names its own:
//!   * S3-1 (maintainer: "the CSV must list EVERY detected text box with ONE extra field
//!     `kind`"; "kind chính là kết quả router"): every `text_box` is a row, kind from the
//!     router's classification; `ocr` routes nothing (a free-text box is still a row).
//!   * S3-2 (shared-detect ruling, addendum (b)): with a sink on an `ocr` run the preprocess OCR
//!     pass is SKIPPED and the shared row function reads each box ONCE.
//!   * S3-3 (E-F, maintainer: "không bỏ sót text nào detect"): a box whose read fails (engine
//!     error, no engine for its language) is KEPT as a row with EMPTY text, DEVIATION(9)-style.
//!     The WARN half is in `sd3_ocr_failed_read_warn.rs` (own binary, own subscriber).
//!   * S3-4 (addendum (a) and ground 4): the kind is joined in BASE space; columns 2-5 are
//!     `scale_to_original(text_box.rect, scale)`, the same call the old path's
//!     `OcrAnalytic.removed` gets, so they equal the old path's rects.
//!   * S3-5 (addendum 2: Balloon if ANY member is Balloon): a box merged from a free-text and a
//!     balloon block is `balloon`.
//!   * S3-6 (E-H, pipeline side): a page with no box records no row and never asks the router.
//!   * S3-7 (brief "Order"): under several threads every page's rows stay that page's (the
//!     sink's page ORDER is the caller's job; `pc-cli` sorts by input index).
//!   * S3-8 (§13.1, unchanged by SD-3): an `ocr` run with a sink writes no cleaning artifact.
//!
//! Hand derivations (spec §9.3 step 5, tight tier: `pad(2)` then `right_pad(3)`, clamped):
//!   200 x 200 page at the default targets (1000 / 4000) is not resized, scale 1.0;
//!   UPPER (20,20,80,60) -> (18,18,85,62); LOWER (20,100,80,140) -> (18,98,85,142).
//! Test doubles only (mock detector, mock router, mock/size-echo OCR): default tier.
//!
//! FROZEN once committed.

mod common;

use image::DynamicImage;
use pc_core::{BlockClassification, BlockKind, Language, Output, Rect, ReportRow, StageError};
use pc_detect::router::{BalloonClass, BalloonDetection, MockBalloonRouter};
use pc_detect::{MockDetector, RawBlock, TextDetector};
use pc_ocr::{MockOcrEngine, MockOcrFactory, OcrEngine, OcrEngineFactory};
use pc_pipeline::cache::CachePaths;
use pc_pipeline::{
    CollectingReportSink, DetectorProvider, ImageOutcome, PipelineCtx, PipelineOptions,
    SharedDetector, SkipReason,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const UPPER: Rect = Rect {
    x1: 20,
    y1: 20,
    x2: 80,
    y2: 60,
};
const LOWER: Rect = Rect {
    x1: 20,
    y1: 100,
    x2: 80,
    y2: 140,
};

fn mock_detector(rects: &[Rect]) -> Arc<MockDetector> {
    Arc::new(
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
    )
}

fn detector(rects: &[Rect]) -> SharedDetector {
    SharedDetector::new(mock_detector(rects))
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

/// UPPER inside a `text_bubble` detection only (balloon), LOWER inside a `text_free` one only
/// (free_text); disjoint, so each block's coverages are 1/0 by hand.
fn upper_bubble_lower_free() -> MockBalloonRouter {
    MockBalloonRouter::new(vec![
        covering(BalloonClass::TextBubble, UPPER),
        covering(BalloonClass::TextFree, LOWER),
    ])
}

/// `run_ocr`'s option set: `performing_ocr` plus spec §15.5's three report overrides
/// (`pc_cli::ocr::apply_report_overrides`, typed out: pc-pipeline cannot depend on pc-cli).
fn ocr_options(root: &Path) -> PipelineOptions {
    let mut options = common::options(&root.join("cache"), &root.join("out"));
    options.performing_ocr = true;
    options.profile.preprocessor.ocr_enabled = true;
    options.profile.preprocessor.ocr_blacklist_pattern = ".*".to_string();
    options.profile.preprocessor.ocr_max_size = 10_000_000_000;
    options
}

/// Text = the crop's size: a row's text is a function of its own rect (an oracle independent of
/// the pipeline), and no answer depends on call order.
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

fn row(rect: Rect, text: &str, kind: BlockKind) -> ReportRow {
    ReportRow {
        rect,
        text: text.to_string(),
        kind,
    }
}

/// The rows of the ONE page the sink recorded.
fn only_page_rows(sink: &CollectingReportSink) -> Vec<ReportRow> {
    let pages = sink.pages();
    assert_eq!(pages.len(), 1, "one page recorded: {pages:?}");
    pages.into_iter().next().unwrap().rows
}

/// The classifications `#raw.json` holds for `page` under `cache`, in detection order.
fn raw_kinds(cache: &Path, page: &Path) -> Vec<Option<BlockKind>> {
    let entry = CachePaths::discover(cache, page)
        .unwrap()
        .expect("a disk-mode run leaves a cache entry");
    pc_pipeline::checkpoint::read_page_raw(&entry.for_output(Output::RawJson))
        .unwrap()
        .blocks
        .iter()
        .map(|block| block.classification.map(|c: BlockClassification| c.kind))
        .collect()
}

#[test]
// S3-1. Hard-coded rows: rect (hand derivation in the header), scripted text in reading order,
// kind from the router -- and the FREE-TEXT box is a row although the profile's key is
// `lenient` (`ocr` lists, it does not route). One classification for the page. Red if `ocr`
// records no row (DK-4's state), drops or reorders a box, reports a base-space rect, swaps the
// kinds, or routes the free-text box out.
fn an_ocr_run_with_a_sink_records_every_box_with_its_original_rect_text_and_kind() {
    let dir = tempfile::tempdir().unwrap();
    let page = common::write_page(dir.path(), "page01.png", (200, 200));
    let provider = detector(&[UPPER, LOWER]);
    let factory = MockOcrFactory::new(MockOcrEngine::new().with_script(["ハロー", "ワールド"]));
    let router = upper_bubble_lower_free();
    let sink = CollectingReportSink::new();
    let ctx = PipelineCtx::new(&provider)
        .with_ocr(&factory)
        .with_router(&router)
        .with_report_sink(&sink);
    let mut options = ocr_options(dir.path());
    options.profile.text_detector.balloon_router = pc_config::BalloonRouterMode::Lenient;

    let outcome = pc_pipeline::process_image(&page, &options, &ctx);

    assert!(outcome.is_completed(), "{outcome:?}");
    let pages = sink.pages();
    assert_eq!(pages.len(), 1, "{pages:?}");
    assert_eq!(pages[0].original, page);
    assert_eq!(
        pages[0].rows,
        vec![
            row(Rect::new(18, 18, 85, 62), "ハロー", BlockKind::Balloon),
            row(Rect::new(18, 98, 85, 142), "ワールド", BlockKind::FreeText),
        ]
    );
    assert_eq!(router.calls(), 1, "one classification for the page");
}

#[test]
// S3-2. Each box is read exactly ONCE: 2 boxes -> 2 engine calls. Red if the preprocess OCR pass
// still runs on a sink run (4 calls: the pass reads both boxes, then the row function reads
// them again).
fn an_ocr_run_with_a_sink_reads_each_box_exactly_once() {
    let dir = tempfile::tempdir().unwrap();
    let page = common::write_page(dir.path(), "page01.png", (200, 200));
    let provider = detector(&[UPPER, LOWER]);
    let factory = MockOcrFactory::new(MockOcrEngine::new().with_response("t"));
    let router = upper_bubble_lower_free();
    let sink = CollectingReportSink::new();
    let ctx = PipelineCtx::new(&provider)
        .with_ocr(&factory)
        .with_router(&router)
        .with_report_sink(&sink);

    let outcome = pc_pipeline::process_image(&page, &ocr_options(dir.path()), &ctx);

    assert!(outcome.is_completed(), "{outcome:?}");
    assert_eq!(only_page_rows(&sink).len(), 2, "premise: two rows");
    assert_eq!(factory.engine().calls(), 2);
}

#[test]
// S3-3 (E-F), engine error: every read fails, yet both boxes are rows, with EMPTY text (not the
// error text), at their rects and kinds, and the page does not fail. Red if a failed read drops
// the row (the old `ocr_report` rule, §16.34 item 5), fails the page, or leaks the error.
fn a_box_whose_read_fails_is_kept_as_a_row_with_empty_text() {
    let dir = tempfile::tempdir().unwrap();
    let page = common::write_page(dir.path(), "page01.png", (200, 200));
    let provider = detector(&[UPPER, LOWER]);
    let factory = MockOcrFactory::new(MockOcrEngine::new().failing());
    let router = upper_bubble_lower_free();
    let sink = CollectingReportSink::new();
    let ctx = PipelineCtx::new(&provider)
        .with_ocr(&factory)
        .with_router(&router)
        .with_report_sink(&sink);

    let outcome = pc_pipeline::process_image(&page, &ocr_options(dir.path()), &ctx);

    assert!(!outcome.is_failed(), "{outcome:?}");
    assert_eq!(
        factory.engine().calls(),
        2,
        "premise: both boxes were read and both reads failed"
    );
    assert_eq!(
        only_page_rows(&sink),
        vec![
            row(Rect::new(18, 18, 85, 62), "", BlockKind::Balloon),
            row(Rect::new(18, 98, 85, 142), "", BlockKind::FreeText),
        ]
    );
}

#[test]
// S3-3 (E-F), no engine for the box's language: the factory offers nothing, so no box is read
// (0 calls), yet both are rows with empty text. Red if such a box is dropped (the old pass keeps
// it out of `removed`, so the old CSV has no row for it).
fn a_box_no_engine_handles_is_kept_as_a_row_with_empty_text() {
    let dir = tempfile::tempdir().unwrap();
    let page = common::write_page(dir.path(), "page01.png", (200, 200));
    let provider = detector(&[UPPER, LOWER]);
    let factory = MockOcrFactory::new(MockOcrEngine::new().with_response("never")).denying_all();
    let router = upper_bubble_lower_free();
    let sink = CollectingReportSink::new();
    let ctx = PipelineCtx::new(&provider)
        .with_ocr(&factory)
        .with_router(&router)
        .with_report_sink(&sink);

    let outcome = pc_pipeline::process_image(&page, &ocr_options(dir.path()), &ctx);

    assert!(!outcome.is_failed(), "{outcome:?}");
    assert_eq!(
        factory.engine().calls(),
        0,
        "premise: no engine was offered"
    );
    assert_eq!(
        only_page_rows(&sink),
        vec![
            row(Rect::new(18, 18, 85, 62), "", BlockKind::Balloon),
            row(Rect::new(18, 98, 85, 142), "", BlockKind::FreeText),
        ]
    );
}

/// Base-space blocks of the downscaled page: P (free text) and Q (balloon), both inside the
/// 100 x 100 base.
const P: Rect = Rect {
    x1: 10,
    y1: 10,
    x2: 40,
    y2: 30,
};
const Q: Rect = Rect {
    x1: 60,
    y1: 40,
    x2: 90,
    y2: 70,
};

#[test]
// S3-4. A 200 x 200 page with targets lower 50 / upper 100: height 200 > 100, inverse_lower 4,
// inverse_upper 2, ceil 2 <= 4, so scale 0.5 and a 100 x 100 base. Tight boxes in base space:
// P (10,10,40,30) -> (8,8,42,32) -> (8,8,45,32); Q (60,40,90,70) -> (58,38,92,72) ->
// (58,38,95,72). `Rect::scale(2.0)` (truncating): (16,16,90,64) and (116,76,190,144). P is read
// first (sort key 11.2 vs 61.2 left-to-right, 4.8 vs 14.8 right-to-left).
// Kind in BASE space: P's tight box contains P -> free_text; Q's contains Q -> balloon. Joined
// in ORIGINAL space instead (scaled box against base blocks), P's box (16,16,90,64) contains
// neither block, overlaps both (step 2), and Q makes it `balloon` -- the wrong label.
// The old path (no sink) on the same page reports the same two rects in `OcrAnalytic.removed`.
// Red if rows carry base rects (8,8,45,32), skip `scale_to_original`, or join after scaling.
fn on_a_downscaled_page_rects_are_scaled_to_original_and_kinds_are_joined_in_base_space() {
    let dir = tempfile::tempdir().unwrap();
    let page = common::write_page(dir.path(), "page01.png", (200, 200));
    let provider = detector(&[P, Q]);
    let options = |root: &Path| {
        let mut options = ocr_options(root);
        options.profile.general.input_height_lower_target = 50;
        options.profile.general.input_height_upper_target = 100;
        options
    };

    let factory = MockOcrFactory::new(MockOcrEngine::new().with_response("t"));
    let router = MockBalloonRouter::new(vec![
        covering(BalloonClass::TextFree, P),
        covering(BalloonClass::TextBubble, Q),
    ]);
    let sink = CollectingReportSink::new();
    let ctx = PipelineCtx::new(&provider)
        .with_ocr(&factory)
        .with_router(&router)
        .with_report_sink(&sink);
    let outcome = pc_pipeline::process_image(&page, &options(&dir.path().join("new")), &ctx);
    assert!(outcome.is_completed(), "{outcome:?}");
    assert_eq!(
        only_page_rows(&sink),
        vec![
            row(Rect::new(16, 16, 90, 64), "t", BlockKind::FreeText),
            row(Rect::new(116, 76, 190, 144), "t", BlockKind::Balloon),
        ]
    );

    let old_factory = MockOcrFactory::new(MockOcrEngine::new().with_response("t"));
    let old_ctx = PipelineCtx::new(&provider).with_ocr(&old_factory);
    let old = pc_pipeline::process_image(&page, &options(&dir.path().join("old")), &old_ctx);
    let ImageOutcome::Completed { analytics, .. } = &old else {
        panic!("premise: the old path completes: {old:?}");
    };
    let old_rects: Vec<Rect> = analytics
        .ocr
        .as_ref()
        .expect("the old path runs the OCR pass")
        .removed
        .iter()
        .map(|removed| removed.rect)
        .collect();
    assert_eq!(
        old_rects,
        vec![Rect::new(16, 16, 90, 64), Rect::new(116, 76, 190, 144)]
    );
}

/// C (free text) and D (balloon) contain each other's centres, so §9.3 step 4 merges them.
const C: Rect = Rect {
    x1: 10,
    y1: 10,
    x2: 40,
    y2: 40,
};
const D: Rect = Rect {
    x1: 20,
    y1: 20,
    x2: 50,
    y2: 50,
};

#[test]
// S3-5. C and D merge into (10,10,50,50) -> tight (8,8,52,52) -> (8,8,55,52), one row. Coverages
// by hand: C lies wholly in its `text_free` detection (tf 1) and 400/900 = 0.444 inside D's
// `text_bubble` one (tb 0.444) -> free_text; D: tb 1, tf 0.444 -> balloon (the premise, read
// from `#raw.json`). Both are inside the merged box, and ANY balloon member makes it `balloon`.
// Red if the join lets free_text win, or takes only the first member.
fn a_box_merged_from_a_free_text_and_a_balloon_block_is_balloon() {
    let dir = tempfile::tempdir().unwrap();
    let page = common::write_page(dir.path(), "page01.png", (200, 200));
    let provider = detector(&[C, D]);
    let factory = MockOcrFactory::new(MockOcrEngine::new().with_response("m"));
    let router = MockBalloonRouter::new(vec![
        covering(BalloonClass::TextFree, C),
        covering(BalloonClass::TextBubble, D),
    ]);
    let sink = CollectingReportSink::new();
    let ctx = PipelineCtx::new(&provider)
        .with_ocr(&factory)
        .with_router(&router)
        .with_report_sink(&sink);
    let options = ocr_options(dir.path());

    let outcome = pc_pipeline::process_image(&page, &options, &ctx);

    assert!(outcome.is_completed(), "{outcome:?}");
    assert_eq!(
        raw_kinds(&options.cache_dir, &page),
        vec![Some(BlockKind::FreeText), Some(BlockKind::Balloon)],
        "premise: one free-text and one balloon member"
    );
    assert_eq!(
        only_page_rows(&sink),
        vec![row(Rect::new(8, 8, 55, 52), "m", BlockKind::Balloon)]
    );
}

#[test]
// S3-6. A page with no detected block: no row at all, no router inference (nothing to
// classify), no OCR read, and the page is the ordinary `Skipped { NoTextDetected }`. Red if a
// phantom row is recorded, the router is called on an empty page, or the skip decision changes.
fn a_page_with_no_box_records_no_row_and_never_calls_the_router() {
    let dir = tempfile::tempdir().unwrap();
    let page = common::write_page(dir.path(), "page01.png", (200, 200));
    let provider = detector(&[]);
    let factory = MockOcrFactory::new(MockOcrEngine::new().with_response("t"));
    let router = upper_bubble_lower_free();
    let sink = CollectingReportSink::new();
    let ctx = PipelineCtx::new(&provider)
        .with_ocr(&factory)
        .with_router(&router)
        .with_report_sink(&sink);

    let outcome = pc_pipeline::process_image(&page, &ocr_options(dir.path()), &ctx);

    assert!(
        matches!(
            outcome,
            ImageOutcome::Skipped {
                reason: SkipReason::NoTextDetected,
                ..
            }
        ),
        "{outcome:?}"
    );
    let rows: usize = sink.pages().iter().map(|page| page.rows.len()).sum();
    assert_eq!(rows, 0, "{:?}", sink.pages());
    assert_eq!(router.calls(), 0);
    assert_eq!(factory.engine().calls(), 0);
}

/// Per-stem detectors, so each page has its own blocks.
struct PerStem(HashMap<String, Arc<dyn TextDetector>>);

impl DetectorProvider for PerStem {
    fn detector_for(&self, original: &Path) -> Result<Arc<dyn TextDetector>, StageError> {
        let stem = original.file_stem().unwrap().to_string_lossy().into_owned();
        Ok(Arc::clone(&self.0[&stem]))
    }
}

#[test]
// S3-7. Four pages on four threads, each with ONE block at its own position (block k at
// (20, 20 + 30k, 80, 40 + 30k) -> tight (18, 18 + 30k, 85, 42 + 30k)); the size-echo text of
// every box is "67x24" (85-18 by 42-18). Every page is recorded once, under its own path, with
// exactly its own row. Red if rows of one page are recorded under another (a shared buffer
// across threads) or a page is recorded twice / not at all.
fn under_several_threads_every_page_records_exactly_its_own_rows() {
    let dir = tempfile::tempdir().unwrap();
    let mut pages = Vec::new();
    let mut detectors: HashMap<String, Arc<dyn TextDetector>> = HashMap::new();
    for k in 0..4_i32 {
        let name = format!("page{k}");
        pages.push(common::write_page(
            dir.path(),
            &format!("{name}.png"),
            (200, 200),
        ));
        let detector: Arc<dyn TextDetector> =
            mock_detector(&[Rect::new(20, 20 + 30 * k, 80, 40 + 30 * k)]);
        detectors.insert(name, detector);
    }
    let provider = PerStem(detectors);
    let factory = SizeEchoFactory(SizeEcho);
    let router = MockBalloonRouter::new(vec![covering(
        BalloonClass::TextBubble,
        Rect::new(0, 0, 200, 200),
    )]);
    let sink = CollectingReportSink::new();
    let ctx = PipelineCtx::new(&provider)
        .with_ocr(&factory)
        .with_router(&router)
        .with_report_sink(&sink);
    let mut options = ocr_options(dir.path());
    options.threads = 4;

    let summary = pc_pipeline::run_batch(&pages, &options, &ctx);

    assert_eq!(summary.completed(), 4, "{:?}", summary.outcomes);
    let recorded = sink.pages();
    assert_eq!(recorded.len(), 4, "{recorded:?}");
    let by_page: HashMap<PathBuf, Vec<ReportRow>> = recorded
        .into_iter()
        .map(|page| (page.original, page.rows))
        .collect();
    for (k, page) in pages.iter().enumerate() {
        let k = k as i32;
        assert_eq!(
            by_page[page],
            vec![row(
                Rect::new(18, 18 + 30 * k, 85, 42 + 30 * k),
                "67x24",
                BlockKind::Balloon
            )],
            "{}",
            page.display()
        );
    }
}

#[test]
// S3-8 (§13.1): an `ocr` run with a sink that DID record rows (anti-vacuity) exports nothing --
// `files_written` empty, nothing under the output directory, and no mask-stage checkpoint or
// image in its cache entry. Red if recording rows moves the `ocr` run into masking or export.
fn an_ocr_run_with_a_sink_records_rows_and_writes_no_cleaning_artifact() {
    let dir = tempfile::tempdir().unwrap();
    let page = common::write_page(dir.path(), "page01.png", (200, 200));
    let provider = detector(&[UPPER, LOWER]);
    let factory = SizeEchoFactory(SizeEcho);
    let router = upper_bubble_lower_free();
    let sink = CollectingReportSink::new();
    let ctx = PipelineCtx::new(&provider)
        .with_ocr(&factory)
        .with_router(&router)
        .with_report_sink(&sink);
    let options = ocr_options(dir.path());

    let outcome = pc_pipeline::process_image(&page, &options, &ctx);

    assert_eq!(
        only_page_rows(&sink).len(),
        2,
        "premise: rows were recorded"
    );
    assert!(outcome.files_written().is_empty(), "{outcome:?}");
    let written: Vec<PathBuf> = std::fs::read_dir(&options.output_dir)
        .map(|entries| entries.map(|e| e.unwrap().path()).collect())
        .unwrap_or_default();
    assert!(written.is_empty(), "{written:?}");
    let entry = CachePaths::discover(&options.cache_dir, &page)
        .unwrap()
        .expect("premise: the run has a cache entry");
    for output in [
        Output::MaskDataJson,
        Output::FinalMask,
        Output::MaskedOutput,
    ] {
        let path = entry.for_output(output);
        assert!(!path.exists(), "{}", path.display());
    }
}

/// The CSV rows of one `ocr` page (sink run) and the old path's `OcrAnalytic.removed` for the
/// same page and the same scripted engine, both as `(rect, text)` in output order.
/// `(rect, text)` per row, in output order.
type Listed = Vec<(Rect, String)>;

fn new_and_old_order(blocks: &[Rect]) -> (Listed, Listed) {
    let dir = tempfile::tempdir().unwrap();
    let page = common::write_page(dir.path(), "page01.png", (200, 200));
    let provider = detector(blocks);
    let script = || MockOcrEngine::new().with_script(["first", "second"]);

    let factory = MockOcrFactory::new(script());
    let router = MockBalloonRouter::new(Vec::new());
    let sink = CollectingReportSink::new();
    let ctx = PipelineCtx::new(&provider)
        .with_ocr(&factory)
        .with_router(&router)
        .with_report_sink(&sink);
    let outcome = pc_pipeline::process_image(&page, &ocr_options(&dir.path().join("new")), &ctx);
    assert!(outcome.is_completed(), "{outcome:?}");
    let new = only_page_rows(&sink)
        .into_iter()
        .map(|row| (row.rect, row.text))
        .collect();

    let old_factory = MockOcrFactory::new(script());
    let old_ctx = PipelineCtx::new(&provider).with_ocr(&old_factory);
    let old = pc_pipeline::process_image(&page, &ocr_options(&dir.path().join("old")), &old_ctx);
    let ImageOutcome::Completed { analytics, .. } = &old else {
        panic!("premise: the old path completes: {old:?}");
    };
    let old = analytics
        .ocr
        .as_ref()
        .expect("the old path runs the OCR pass")
        .removed
        .iter()
        .map(|removed| (removed.rect, removed.text.clone()))
        .collect();
    (new, old)
}

#[test]
// S3-1 / brief "within a page in reading order as `text_boxes` already is": the row function's
// re-sort (`report_rows_for_page`) must leave the preprocessed order alone. Two Japanese boxes on
// one line, detected LEFT then RIGHT: tight L (18,18,65,62), R (118,18,165,62) (pad 2, then right-pad 3: x2 + 5); the
// right-to-left key `-0.4 x1 + y1` gives R -29.2 before L 10.8, so R is read first ("first")
// -- the reverse of detection order. The old path reads and lists them in the same order. Red if
// the rows follow detection order, or the re-sort reverses or reorders the boxes.
fn rows_follow_reading_order_not_detection_order() {
    let (new, old) = new_and_old_order(&[Rect::new(20, 20, 60, 60), Rect::new(120, 20, 160, 60)]);
    let expected = vec![
        (Rect::new(118, 18, 165, 62), "first".to_string()),
        (Rect::new(18, 18, 65, 62), "second".to_string()),
    ];
    assert_eq!(new, expected);
    assert_eq!(old, expected);
}

#[test]
// The same, for EQUAL sort keys: a tall box T (20,20,40,180) and a wide box W (20,20,180,40)
// share their tight top-left corner (18,18), so their keys are identical; neither contains the
// other's centre (T (30,100), W (100,30)), so they are not merged. Tight T (18,18,45,182), W
// (18,18,185,42). A stable sort keeps DETECTION order, in both detection orders; the old path
// agrees. Red if the re-sort breaks ties by anything else (e.g. size), or is not stable.
fn equal_reading_order_keys_keep_detection_order() {
    let tall = Rect::new(20, 20, 40, 180);
    let wide = Rect::new(20, 20, 180, 40);
    let tall_tight = Rect::new(18, 18, 45, 182);
    let wide_tight = Rect::new(18, 18, 185, 42);

    let (new, old) = new_and_old_order(&[wide, tall]);
    let expected = vec![
        (wide_tight, "first".to_string()),
        (tall_tight, "second".to_string()),
    ];
    assert_eq!(new, expected);
    assert_eq!(old, expected);

    let (new, old) = new_and_old_order(&[tall, wide]);
    let expected = vec![
        (tall_tight, "first".to_string()),
        (wide_tight, "second".to_string()),
    ];
    assert_eq!(new, expected);
    assert_eq!(old, expected);
}

#[test]
// S3-4, the frame of the kind join, at page scale 2.0 -- a PURE-FUNCTION test of
// `pc_pipeline::report::report_row`, not a pipeline run: `calculate_new_size_and_scale`
// (pc-detect/src/resize.rs) never returns a scale above 1.0 (it is 1.0 when the height fits,
// otherwise `upper / height`, `1 / ceil(height / upper)` or `new_height / height` with
// `new_height < height`), and for every factor >= 1 `Rect::scale` keeps strict order, so the two
// joins agree on every page the pipeline can produce today. What this pins is the function's
// contract: the kind is joined on the BASE-space box and blocks, only the written rect is scaled.
//
// Geometry (Fable's case, shared-detect ruling addendum). Box T (11,10,40,40) -- the tight rect
// of block B alone by spec §9.3 step 5: (13,12,35,38) -> pad 2 (11,10,37,40) -> right-pad 3
// (11,10,40,40). Block A (10,10,40,40), BALLOON; block B (13,12,35,38), FREE TEXT.
//   BASE join (step 1, `contains_rect`): T contains B (11<=13, 10<=12, 40>=35, 40>=38) but not A
//   (11 <= 10 is false), so the members are {B} -> `free_text`.
//   ORIGINAL join (box and blocks each `scale_to_original(_, 2.0)` = `Rect::scale(0.5)`,
//   truncating): T -> (5,5,20,20) [11*0.5 = 5.5 -> 5]; A -> (5,5,20,20); B -> (6,6,17,19)
//   [6.5 -> 6, 17.5 -> 17]. The scaled T contains BOTH, A is a balloon -> `balloon`.
// The row's rect is the ORIGINAL (5,5,20,20). Red if `report_row` joins after scaling (kind
// `balloon`), or writes the base rect (11,10,40,40).
fn at_page_scale_two_report_row_joins_the_kind_on_the_base_space_box_not_the_scaled_one() {
    use BlockKind::{Balloon, FreeText};
    let block = |rect: Rect, kind: BlockKind| pc_core::DetectedBlock {
        rect,
        language: Some(Language::Japanese),
        confidence: 0.9,
        mask_coverage: 1.0,
        classification: Some(BlockClassification {
            kind,
            tb: 0.0,
            tf: 0.0,
        }),
    };
    let a = block(Rect::new(10, 10, 40, 40), Balloon);
    let b = block(Rect::new(13, 12, 35, 38), FreeText);
    let text_box = pc_core::TextBox {
        rect: Rect::new(11, 10, 40, 40),
        language: Some(Language::Japanese),
    };
    // Premise, hard-coded from the arithmetic above: after the truncating scale the box swallows
    // A, so an original-space join would see the balloon.
    assert_eq!(
        pc_preprocess::scale_to_original(text_box.rect, 2.0),
        Rect::new(5, 5, 20, 20)
    );
    assert_eq!(
        pc_preprocess::scale_to_original(a.rect, 2.0),
        Rect::new(5, 5, 20, 20)
    );

    let row = pc_pipeline::report::report_row(&text_box, &[a, b], 2.0, "t".to_string()).unwrap();

    assert_eq!(row, self::row(Rect::new(5, 5, 20, 20), "t", FreeText));
}
