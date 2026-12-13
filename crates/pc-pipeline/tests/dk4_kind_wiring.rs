//! Task DK-4a (detect-kind, ratification pending) -- where `kind` is computed and who must
//! provide what. Requirements: plan R1 (kind is recorded in `#raw.json` by the run that
//! classifies), R2 (a run that does not ask for kind is byte-identical to today: no
//! classification, no router call), R4 (lenient reads the recorded kind: ONE router inference
//! per page, not two), R8 (failure classes, cookbook rule 4, declared not inferred), R9
//! (resumes), as amended by Fable's detect-kind ruling 2026-12-13: 1(a) placement, 1(b) a
//! `--skip-text-detection` resume TRUSTS a fully classified cache and classifies ALL blocks in
//! memory when any block lacks a kind, 1(c) a classification failure is a per-image
//! `Failed { step: Detect }` on both paths; and by the shared-detect ruling's DK-4 predicate
//! `needs_kind = !preprocess_resumed && (report sink present || (!performing_ocr && lenient))`.
//!
//! Observed at the artifacts the chain produces (`#raw.json`, `#clean.json`, the exported
//! files, the outcome, the sink), never at a function's own return value (cookbook rule 12).
//! Coverages are hand-computed literals. Test doubles only (mock detector, mock router, a
//! size-echo OCR engine): default tier.
//!
//! FROZEN once committed.

mod common;

use pc_config::BalloonRouterMode;
use pc_core::{BlockClassification, BlockKind, Language, Output, Rect, StageError, Step};
use pc_detect::router::{BalloonClass, BalloonDetection, BalloonRouter, MockBalloonRouter};
use pc_detect::{MockDetector, RawBlock};
use pc_ocr::{OcrEngine, OcrEngineFactory};
use pc_pipeline::cache::CachePaths;
use pc_pipeline::{
    CollectingReportSink, ImageOutcome, PipelineCtx, PipelineOptions, SharedDetector, EXIT_PARTIAL,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 24x24 = 576 px.
const A: Rect = Rect {
    x1: 4,
    y1: 4,
    x2: 28,
    y2: 28,
};
/// 28x26 = 728 px; a different size from A so a size-echo OCR text tells them apart.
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

/// A under `text_free` only (tb 0, tf 1), B under `text_bubble` only (tb 1, tf 0); disjoint.
fn a_free_b_bubble() -> MockBalloonRouter {
    MockBalloonRouter::new(vec![
        covering(BalloonClass::TextFree, A),
        covering(BalloonClass::TextBubble, B),
    ])
}

struct PanickingRouter;

impl BalloonRouter for PanickingRouter {
    fn detect_balloons(
        &self,
        _image: &image::RgbImage,
    ) -> Result<Vec<BalloonDetection>, StageError> {
        panic!("the balloon router was consulted");
    }
}

/// Fails on a base image of height `fail_height`; routes like [`a_free_b_bubble`] otherwise.
struct FailOnHeight {
    fail_height: u32,
}

impl BalloonRouter for FailOnHeight {
    fn detect_balloons(
        &self,
        image: &image::RgbImage,
    ) -> Result<Vec<BalloonDetection>, StageError> {
        if image.height() == self.fail_height {
            return Err(StageError::Inference("router failed on this page".into()));
        }
        Ok(vec![
            covering(BalloonClass::TextFree, A),
            covering(BalloonClass::TextBubble, B),
        ])
    }
}

/// OCR double whose text is the crop's size, so the expected text of a row is computable by
/// hand from its rect (an oracle independent of the pipeline).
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
    cache: PathBuf,
    page: PathBuf,
}

/// The injected resources of one run; `None` = not injected.
#[derive(Default)]
struct Inject<'a> {
    router: Option<&'a dyn BalloonRouter>,
    ocr: Option<&'a dyn OcrEngineFactory>,
    sink: Option<&'a CollectingReportSink>,
}

/// One `process_image` run of `in/page01.png` under `root` (64x64), with tight padding 0 so a
/// tight box equals its detected rect, and `edit` applied last. Same `root` = same page and cache.
fn run(
    root: &Path,
    mode: BalloonRouterMode,
    detect: &SharedDetector,
    inject: Inject<'_>,
    edit: impl FnOnce(&mut PipelineOptions),
) -> Run {
    let inputs = root.join("in");
    std::fs::create_dir_all(&inputs).unwrap();
    let page = inputs.join("page01.png");
    if !page.exists() {
        common::write_page(&inputs, "page01.png", (64, 64));
    }
    let cache = root.join("cache");
    let mut options = common::options(&cache, &root.join("out"));
    options.profile.general.preferred_file_type = ".png".to_string();
    options.profile.text_detector.balloon_router = mode;
    options.profile.preprocessor.box_padding_initial = 0;
    options.profile.preprocessor.box_right_padding_initial = 0;
    edit(&mut options);
    let mut ctx = PipelineCtx::new(detect);
    if let Some(router) = inject.router {
        ctx = ctx.with_router(router);
    }
    if let Some(ocr) = inject.ocr {
        ctx = ctx.with_ocr(ocr);
    }
    if let Some(sink) = inject.sink {
        ctx = ctx.with_report_sink(sink);
    }
    let outcome = pc_pipeline::process_image(&page, &options, &ctx);
    Run {
        outcome,
        cache,
        page,
    }
}

fn raw_json_path(run: &Run) -> PathBuf {
    CachePaths::discover(&run.cache, &run.page)
        .unwrap()
        .expect("a disk-mode run leaves a cache entry")
        .for_output(Output::RawJson)
}

fn raw_classifications(run: &Run) -> Vec<Option<BlockClassification>> {
    pc_pipeline::checkpoint::read_page_raw(&raw_json_path(run))
        .expect("the detect checkpoint is written in disk mode")
        .blocks
        .iter()
        .map(|block| block.classification)
        .collect()
}

fn classified(kind: BlockKind, tb: f64, tf: f64) -> Option<BlockClassification> {
    Some(BlockClassification { kind, tb, tf })
}

fn assert_run_fatal_at_preprocess(outcome: &ImageOutcome, context: &str) {
    match outcome {
        ImageOutcome::RunFatal { step, .. } => assert_eq!(*step, Step::Preprocess, "{context}"),
        other => panic!("{context}: expected RunFatal at Preprocess, got {other:?}"),
    }
}

// ------------------------------------------------------------------ R1 / R2

#[test]
// R1 (kind is written into the detect result by the run that classifies): a lenient run
// records, in `#raw.json`, A as FreeText tb 0 / tf 1 and B as Balloon tb 1 / tf 0 (hand-computed:
// each block lies wholly inside one detection of one class; the two are disjoint), in detection
// order. Red if the classification is computed but not persisted, persisted after `#raw.json` is
// written, or swapped.
fn a_lenient_run_records_each_blocks_kind_and_coverages_in_the_raw_checkpoint() {
    let dir = tempfile::tempdir().unwrap();
    let router = a_free_b_bubble();
    let run = run(
        dir.path(),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Inject {
            router: Some(&router),
            ..Inject::default()
        },
        |_| {},
    );
    assert!(run.outcome.is_completed(), "{:?}", run.outcome);
    assert_eq!(
        raw_classifications(&run),
        vec![
            classified(BlockKind::FreeText, 0.0, 1.0),
            classified(BlockKind::Balloon, 1.0, 0.0),
        ]
    );
}

#[test]
// R2 (a run that does not ask for kind is byte-identical to today) with its anti-vacuity twin:
// key off, no report, a PANICKING router injected -> the run completes (router never called)
// and `#raw.json` contains no `classification` key at all; the same page with a report sink
// (key still off) DOES write the key. Red if classification runs whenever a router is
// injected, or if the twin's key is never written (the first half would then be vacuous).
fn without_a_report_the_key_off_run_never_classifies_and_a_report_run_does() {
    let plain_dir = tempfile::tempdir().unwrap();
    let plain = run(
        plain_dir.path(),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Inject {
            router: Some(&PanickingRouter),
            ..Inject::default()
        },
        |_| {},
    );
    assert!(plain.outcome.is_completed(), "{:?}", plain.outcome);
    let text = std::fs::read_to_string(raw_json_path(&plain)).unwrap();
    assert!(!text.contains("classification"), "{text}");

    let report_dir = tempfile::tempdir().unwrap();
    let router = a_free_b_bubble();
    let sink = CollectingReportSink::new();
    let reported = run(
        report_dir.path(),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Inject {
            router: Some(&router),
            ocr: Some(&SizeEchoFactory(SizeEcho)),
            sink: Some(&sink),
        },
        |_| {},
    );
    assert!(reported.outcome.is_completed(), "{:?}", reported.outcome);
    let text = std::fs::read_to_string(raw_json_path(&reported)).unwrap();
    assert_eq!(text.matches("\"classification\"").count(), 2, "{text}");
}

#[test]
// R4 (the policy consumes the recorded kind, "computed once"): lenient WITH a report calls the
// router exactly once for the page -- classification and routing share one inference. Red if
// routing re-runs inference (2 calls) or the report classifies separately.
fn lenient_with_a_report_runs_one_router_inference_per_page() {
    let dir = tempfile::tempdir().unwrap();
    let router = a_free_b_bubble();
    let sink = CollectingReportSink::new();
    let run = run(
        dir.path(),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Inject {
            router: Some(&router),
            ocr: Some(&SizeEchoFactory(SizeEcho)),
            sink: Some(&sink),
        },
        |_| {},
    );
    assert!(run.outcome.is_completed(), "{:?}", run.outcome);
    assert_eq!(router.calls(), 1);
}

// ------------------------------------------------------------------ R8 failure classes

#[test]
// R8 (a report needs kind, so it needs a router; content-independent -> run-fatal, declared
// in `run_stages`'s docs like §16.59 item 6's lenient case): key OFF, report sink and OCR
// injected, NO router -> `RunFatal { step: Preprocess }` on a page with blocks and on a page
// without. Red if the report silently writes `unknown` for every row, if the check depends on
// the page having blocks, or if it is downgraded to a per-image failure.
fn a_report_without_a_router_is_run_fatal_at_preprocess_whatever_the_page() {
    for rects in [vec![A, B], vec![]] {
        let dir = tempfile::tempdir().unwrap();
        let sink = CollectingReportSink::new();
        let run = run(
            dir.path(),
            BalloonRouterMode::Off,
            &detector(&rects),
            Inject {
                ocr: Some(&SizeEchoFactory(SizeEcho)),
                sink: Some(&sink),
                ..Inject::default()
            },
            |_| {},
        );
        assert_run_fatal_at_preprocess(&run.outcome, &format!("{rects:?}"));
        assert!(sink.pages().is_empty(), "{rects:?}");
    }
}

#[test]
// R8 (a report needs OCR text even when the profile's `ocr_enabled` is false; content-
// independent -> run-fatal): router and sink injected, NO OCR factory -> `RunFatal { step:
// Preprocess }`. Red if rows are written with empty text instead.
fn a_report_without_an_ocr_factory_is_run_fatal_at_preprocess() {
    let dir = tempfile::tempdir().unwrap();
    let router = a_free_b_bubble();
    let sink = CollectingReportSink::new();
    let run = run(
        dir.path(),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Inject {
            router: Some(&router),
            sink: Some(&sink),
            ..Inject::default()
        },
        |_| {},
    );
    assert_run_fatal_at_preprocess(&run.outcome, "no OCR factory");
    assert_eq!(router.calls(), 0, "refused before any page-dependent work");
}

#[test]
// R8 + Fable detect-kind ruling 1(c) (a classification failure is part of producing the detect
// result: per-image `Failed { step: Detect }`; cookbook rule 4: the router takes the image):
// two-page batch, key off + report, the router errs on the 64x96 page only -> that page is
// `Failed { step: Detect }` and has NO `#raw.json` (classification runs before the detect
// checkpoint is written), the other completes, exit 2, and the sink holds exactly the good
// page. Red if mapped to RunFatal, to `Step::Preprocess`, swallowed, if the failed page's
// `#raw.json` is written anyway, or if the failed page still records rows.
fn a_router_error_on_a_report_run_fails_only_that_page_at_detect_and_records_only_the_good_one() {
    let dir = tempfile::tempdir().unwrap();
    let inputs = dir.path().join("in");
    std::fs::create_dir_all(&inputs).unwrap();
    let good = common::write_page(&inputs, "page01.png", (64, 64));
    let bad = common::write_page(&inputs, "page02.png", (64, 96));
    let mut options = common::options(&dir.path().join("cache"), &dir.path().join("out"));
    options.profile.general.preferred_file_type = ".png".to_string();
    let provider = detector(&[A, B]);
    let router = FailOnHeight { fail_height: 96 };
    let ocr = SizeEchoFactory(SizeEcho);
    let sink = CollectingReportSink::new();
    let ctx = PipelineCtx::new(&provider)
        .with_router(&router)
        .with_ocr(&ocr)
        .with_report_sink(&sink);
    let summary = pc_pipeline::run_batch(&[good.clone(), bad.clone()], &options, &ctx);
    assert_eq!(summary.outcomes.len(), 2);
    for outcome in &summary.outcomes {
        if outcome.original() == &bad {
            match outcome {
                ImageOutcome::Failed { step, .. } => assert_eq!(*step, Step::Detect),
                other => panic!("expected Failed at Detect, got {other:?}"),
            }
        } else {
            assert_eq!(outcome.original(), &good);
            assert!(outcome.is_completed(), "{outcome:?}");
        }
    }
    assert_eq!(summary.exit_code(), EXIT_PARTIAL);
    let cache = dir.path().join("cache");
    let bad_entry = CachePaths::discover(&cache, &bad)
        .unwrap()
        .expect("premise: the failed page's cache entry exists (its base image was written)");
    assert!(
        !bad_entry.for_output(Output::RawJson).exists(),
        "a page whose classification failed has no detect checkpoint"
    );
    let good_entry = CachePaths::discover(&cache, &good).unwrap().unwrap();
    assert!(
        good_entry.for_output(Output::RawJson).exists(),
        "anti-vacuity: the good page's detect checkpoint is written"
    );
    let recorded: Vec<PathBuf> = sink.pages().into_iter().map(|p| p.original).collect();
    assert_eq!(recorded, vec![good]);
}

#[test]
// Fable detect-kind ruling 1(c), resume half ("both paths"): a cache detected with the key off
// (no kinds), resumed lenient with `--skip-text-detection` and a router that fails every call
// -> per-image `Failed { step: Detect }` (not RunFatal, not Preprocess), the router was asked
// exactly once, and the cached `#raw.json` is untouched. Red if the resume arm labels its
// classification failure `Step::Preprocess`, escalates it to RunFatal, or swallows it.
fn a_classification_failure_on_a_resume_is_a_per_image_failure_at_detect() {
    let dir = tempfile::tempdir().unwrap();
    let first = run(
        dir.path(),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Inject::default(),
        |_| {},
    );
    assert!(first.outcome.is_completed(), "{:?}", first.outcome);
    let before = std::fs::read(raw_json_path(&first)).unwrap();
    let router = MockBalloonRouter::failing();
    let resumed = run(
        dir.path(),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Inject {
            router: Some(&router),
            ..Inject::default()
        },
        |o| o.skips.text_detection = true,
    );
    match &resumed.outcome {
        ImageOutcome::Failed { step, .. } => assert_eq!(*step, Step::Detect),
        other => panic!("expected Failed at Detect, got {other:?}"),
    }
    assert_eq!(router.calls(), 1);
    assert_eq!(std::fs::read(raw_json_path(&resumed)).unwrap(), before);
}

// ------------------------------------------------------------------ R9 resumes and `ocr`

#[test]
// R9 (a report cannot be built from a run resumed at mask or later: its boxes come from a
// cached `#clean.json` with no kind and no text; content-independent -> run-fatal): after a
// plain off run, `--skip-preprocess` and `--skip-mask` resumes with a report sink are
// `RunFatal { step: Preprocess }` and never call the router. Red if the resume silently writes
// an empty or kind-less report.
fn a_report_on_a_run_resumed_at_mask_or_later_is_run_fatal_and_never_calls_the_router() {
    let dir = tempfile::tempdir().unwrap();
    let first = run(
        dir.path(),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Inject::default(),
        |_| {},
    );
    assert!(first.outcome.is_completed(), "{:?}", first.outcome);
    type Edit = fn(&mut PipelineOptions);
    let resumes: [(&str, Edit); 2] = [
        ("--skip-preprocess", |o| o.skips.preprocess = true),
        ("--skip-mask", |o| o.skips.mask = true),
    ];
    for (flag, edit) in resumes {
        let router = a_free_b_bubble();
        let sink = CollectingReportSink::new();
        let resumed = run(
            dir.path(),
            BalloonRouterMode::Off,
            &detector(&[A, B]),
            Inject {
                router: Some(&router),
                ocr: Some(&SizeEchoFactory(SizeEcho)),
                sink: Some(&sink),
            },
            edit,
        );
        assert_run_fatal_at_preprocess(&resumed.outcome, flag);
        assert_eq!(router.calls(), 0, "{flag}");
    }
}

#[test]
// R9 (`--skip-text-detection` from a cache written before kind existed, or by a run that did
// not classify): the resumed report run classifies IN MEMORY (1 router call), its rows carry
// kinds (A free_text, B balloon), and the cached `#raw.json` is byte-identical before and after
// (a resume never rewrites the detect checkpoint). Red if the resume reports `unknown` for
// everything, refuses, or rewrites the cache.
fn a_report_resumed_from_a_cache_without_kinds_classifies_in_memory_and_leaves_the_cache_alone() {
    let dir = tempfile::tempdir().unwrap();
    let first = run(
        dir.path(),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Inject::default(),
        |_| {},
    );
    assert!(first.outcome.is_completed(), "{:?}", first.outcome);
    let before = std::fs::read(raw_json_path(&first)).unwrap();
    assert!(
        !String::from_utf8_lossy(&before).contains("classification"),
        "premise: the cache has no kinds"
    );

    let router = a_free_b_bubble();
    let sink = CollectingReportSink::new();
    let resumed = run(
        dir.path(),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Inject {
            router: Some(&router),
            ocr: Some(&SizeEchoFactory(SizeEcho)),
            sink: Some(&sink),
        },
        |o| o.skips.text_detection = true,
    );
    assert!(resumed.outcome.is_completed(), "{:?}", resumed.outcome);
    assert_eq!(router.calls(), 1);
    let pages = sink.pages();
    assert_eq!(pages.len(), 1);
    let mut kinds: Vec<(Rect, BlockKind)> =
        pages[0].rows.iter().map(|r| (r.rect, r.kind)).collect();
    kinds.sort_by_key(|(r, _)| (r.x1, r.y1));
    assert_eq!(
        kinds,
        vec![(A, BlockKind::FreeText), (B, BlockKind::Balloon)]
    );
    assert_eq!(std::fs::read(raw_json_path(&resumed)).unwrap(), before);
}

// The drafted `an_ocr_run_with_a_report_sink_neither_classifies_nor_records` was REMOVED before
// freeze: it pinned the opposite of the shared-detect ruling (an `ocr` run with a sink needs
// kinds). ocr+sink rows/OCR pass belong to SD-3: the shared-detect ruling addendum (b) says that
// run SKIPS the preprocess OCR pass, so nothing here pins `analytics.ocr`, router calls or
// recorded rows for it. What stays invariant after SD-3 is pinned below: such a run exports
// nothing (§13.1: `ocr` never masks, denoises or exports).

/// One performing-`ocr` run of `in/page01.png` under `root`, with `apply_report_overrides`'
/// settings (`ocr_enabled`, blacklist `.*`, no size cap), so every box is read and removed.
fn ocr_run(root: &Path, inject: Inject<'_>) -> Run {
    run(
        root,
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        inject,
        |o| {
            o.performing_ocr = true;
            o.profile.preprocessor.ocr_enabled = true;
            o.profile.preprocessor.ocr_blacklist_pattern = ".*".to_string();
            o.profile.preprocessor.ocr_max_size = i64::MAX;
        },
    )
}

#[test]
// §13.1 + shared-detect ruling addendum (b), the part of an `ocr` run with a report sink that
// does not change when SD-3 lands (ocr+sink rows/OCR pass belong to SD-3): the run is not a
// failure, writes no exported file (`files_written` empty) and creates nothing in the output
// directory. Red if a sink makes an `ocr` run continue into masking/export.
fn an_ocr_run_with_a_report_sink_exports_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let router = a_free_b_bubble();
    let sink = CollectingReportSink::new();
    let with_sink = ocr_run(
        dir.path(),
        Inject {
            router: Some(&router),
            ocr: Some(&SizeEchoFactory(SizeEcho)),
            sink: Some(&sink),
        },
    );
    assert!(!with_sink.outcome.is_failed(), "{:?}", with_sink.outcome);
    assert!(
        with_sink.outcome.files_written().is_empty(),
        "{:?}",
        with_sink.outcome
    );
    let out = dir.path().join("out");
    let written: Vec<_> = std::fs::read_dir(&out)
        .map(|entries| entries.map(|e| e.unwrap().path()).collect())
        .unwrap_or_default();
    assert!(written.is_empty(), "{written:?}");
}

/// `#raw.json` of `run` rewritten so block `index` carries `classification` (rects, order and
/// every other field kept).
fn set_cached_classification(run: &Run, index: usize, classification: Option<BlockClassification>) {
    let path = raw_json_path(run);
    let mut raw = pc_pipeline::checkpoint::read_page_raw(&path).unwrap();
    raw.blocks[index].classification = classification;
    pc_pipeline::checkpoint::write_page_raw(&raw, &path).unwrap();
}

/// A router that answers the OPPOSITE of [`a_free_b_bubble`] (A under `text_bubble`, B under
/// `text_free`), so any re-classification is visible in the result.
fn a_bubble_b_free() -> MockBalloonRouter {
    MockBalloonRouter::new(vec![
        covering(BalloonClass::TextBubble, A),
        covering(BalloonClass::TextFree, B),
    ])
}

fn clean_rects(run: &Run) -> Vec<Rect> {
    let entry = CachePaths::discover(&run.cache, &run.page)
        .unwrap()
        .unwrap();
    pc_pipeline::checkpoint::read_page(&entry.for_output(Output::CleanJson))
        .expect("#clean.json")
        .text_boxes
        .iter()
        .map(|tb| tb.rect)
        .collect()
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

#[test]
// Fable detect-kind ruling 1(b) (a resume TRUSTS a fully classified cache: kind computed once):
// a lenient run writes kinds; a lenient `--skip-text-detection` resume with a router that would
// answer the OPPOSITE makes 0 router calls, and equals a fresh lenient run: same `#clean.json`
// boxes (B only, A routed out) and byte-identical exported files; the cached `#raw.json` is
// byte-identical before and after. Red if the resume re-classifies (1 call, and the opposite
// router would keep A and drop B), or rewrites the cache.
fn a_kind_bearing_cache_resumed_makes_no_router_call_and_equals_the_fresh_run() {
    let dir = tempfile::tempdir().unwrap();
    let first_router = a_free_b_bubble();
    let first = run(
        dir.path(),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Inject {
            router: Some(&first_router),
            ..Inject::default()
        },
        |_| {},
    );
    assert!(first.outcome.is_completed(), "{:?}", first.outcome);
    assert_eq!(first_router.calls(), 1, "premise: the first run classified");
    let before = std::fs::read(raw_json_path(&first)).unwrap();

    let opposite = a_bubble_b_free();
    let resumed = run(
        dir.path(),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Inject {
            router: Some(&opposite),
            ..Inject::default()
        },
        |o| o.skips.text_detection = true,
    );
    assert!(resumed.outcome.is_completed(), "{:?}", resumed.outcome);
    assert_eq!(opposite.calls(), 0);
    assert_eq!(std::fs::read(raw_json_path(&resumed)).unwrap(), before);

    let fresh_dir = tempfile::tempdir().unwrap();
    let fresh = run(
        fresh_dir.path(),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Inject {
            router: Some(&a_free_b_bubble()),
            ..Inject::default()
        },
        |_| {},
    );
    assert!(fresh.outcome.is_completed(), "{:?}", fresh.outcome);
    assert_eq!(clean_rects(&resumed), vec![B]);
    assert_eq!(clean_rects(&resumed), clean_rects(&fresh));
    let files = exported(&resumed);
    assert!(!files.is_empty(), "premise: the run exports something");
    assert_eq!(files, exported(&fresh));
}

#[test]
// Fable detect-kind ruling 1(b) ("route_classified reads the stored kind, never re-derives it
// from stored tb/tf"; "a hand-edited kind in #raw.json is therefore honoured"): after a lenient
// run (A free_text tb 0 / tf 1, B balloon tb 1 / tf 0), `#raw.json` is hand-edited to swap the
// two KINDS while keeping each block's tb/tf. A lenient `--skip-text-detection` resume makes 0
// router calls and follows the edited kinds: `#clean.json` holds A, not B. Red if the policy
// re-derives the kind from tb/tf (B kept, A dropped) or re-runs the router.
fn a_hand_changed_stored_kind_is_what_the_policy_follows() {
    let dir = tempfile::tempdir().unwrap();
    let first = run(
        dir.path(),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Inject {
            router: Some(&a_free_b_bubble()),
            ..Inject::default()
        },
        |_| {},
    );
    assert!(first.outcome.is_completed(), "{:?}", first.outcome);
    set_cached_classification(&first, 0, classified(BlockKind::Balloon, 0.0, 1.0));
    set_cached_classification(&first, 1, classified(BlockKind::FreeText, 1.0, 0.0));

    let router = a_free_b_bubble();
    let resumed = run(
        dir.path(),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Inject {
            router: Some(&router),
            ..Inject::default()
        },
        |o| o.skips.text_detection = true,
    );
    assert!(resumed.outcome.is_completed(), "{:?}", resumed.outcome);
    assert_eq!(router.calls(), 0);
    assert_eq!(clean_rects(&resumed), vec![A]);
}

#[test]
// Fable detect-kind ruling 1(b) ("If ANY block lacks one, classify ALL blocks in memory with one
// inference"; "cache not rewritten"): a lenient run's cache with block 1's classification
// removed and block 0's hand-set to Balloon, resumed lenient with the ORIGINAL router (A free,
// B bubble) -> exactly 1 router call, and the result follows the router for BOTH blocks
// (`#clean.json` holds B only: A's stale stored Balloon was replaced), while the cached
// `#raw.json` is byte-identical before and after. Red if a partial cache is trusted (0 calls,
// and route_classified refuses the unclassified block), if only the missing block is
// classified (A kept), or if the in-memory kinds are written back.
fn a_partially_classified_cache_makes_exactly_one_router_call_and_reclassifies_every_block() {
    let dir = tempfile::tempdir().unwrap();
    let first = run(
        dir.path(),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Inject {
            router: Some(&a_free_b_bubble()),
            ..Inject::default()
        },
        |_| {},
    );
    assert!(first.outcome.is_completed(), "{:?}", first.outcome);
    set_cached_classification(&first, 0, classified(BlockKind::Balloon, 0.0, 1.0));
    set_cached_classification(&first, 1, None);
    let before = std::fs::read(raw_json_path(&first)).unwrap();
    assert_eq!(
        raw_classifications(&first),
        vec![classified(BlockKind::Balloon, 0.0, 1.0), None],
        "premise: a partially classified cache"
    );

    let router = a_free_b_bubble();
    let resumed = run(
        dir.path(),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Inject {
            router: Some(&router),
            ..Inject::default()
        },
        |o| o.skips.text_detection = true,
    );
    assert!(resumed.outcome.is_completed(), "{:?}", resumed.outcome);
    assert_eq!(router.calls(), 1);
    assert_eq!(clean_rects(&resumed), vec![B]);
    assert_eq!(std::fs::read(raw_json_path(&resumed)).unwrap(), before);
}

#[test]
// R2 + shared-detect predicate (`needs_kind` is false for a lenient run resumed at mask or later
// and for a plain `ocr` run): neither classifies -- a PANICKING router injected is never asked,
// and the `ocr` run's `#raw.json` carries no `classification` key. Red if classification runs
// whenever a router is injected, or ignores `preprocess_resumed` / `performing_ocr`.
fn runs_that_do_not_need_kind_never_ask_the_router() {
    let dir = tempfile::tempdir().unwrap();
    let ocr = ocr_run(
        dir.path(),
        Inject {
            router: Some(&PanickingRouter),
            ocr: Some(&SizeEchoFactory(SizeEcho)),
            ..Inject::default()
        },
    );
    assert!(!ocr.outcome.is_failed(), "{:?}", ocr.outcome);
    let text = std::fs::read_to_string(raw_json_path(&ocr)).unwrap();
    assert!(text.contains("\"blocks\""), "premise: {text}");
    assert!(!text.contains("classification"), "{text}");

    let resume_dir = tempfile::tempdir().unwrap();
    let first = run(
        resume_dir.path(),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Inject::default(),
        |_| {},
    );
    assert!(first.outcome.is_completed(), "{:?}", first.outcome);
    let resumed = run(
        resume_dir.path(),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Inject {
            router: Some(&PanickingRouter),
            ..Inject::default()
        },
        |o| o.skips.preprocess = true,
    );
    assert!(!resumed.outcome.is_failed(), "{:?}", resumed.outcome);
}
