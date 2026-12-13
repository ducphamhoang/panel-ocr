//! Task T4 (plan items BR-3 / RT-5) -- pipeline wiring of the opt-in balloon router (§16.59,
//! pending ratification), at the placement Fable ruled (`docs/router_plan_temp/fable_ruling.md`
//! §1): the router filters `PageDataRaw.blocks` at the head of `run_stages`'s NON-resumed
//! preprocess arm, AFTER `#raw.json` and the raw mask are written and BEFORE `PreprocessStage`.
//! So `#raw.json` keeps every detected block and `#clean.json` is the first checkpoint that
//! reflects routing.
//!
//! Observed at the artifacts the chain produces (`#raw.json`, `#clean.json`,
//! `#mask_data.json`, the exported files, the outcome and its analytics), never at the
//! router's own return value (cookbook rule 12). Rects and scores are literals; the
//! original-coordinate expectation is computed by hand from the scale written in the test
//! (cookbook rules 7 and 13).
//!
//! The router is a test double (`MockBalloonRouter`, or a local `BalloonRouter` impl below):
//! no ONNX Runtime, default tier.
//!
//! The one all-routed-out WARN test lives in its own binary (`br3_router_all_routed_warn.rs`).
//!
//! FROZEN once committed.

mod common;

use pc_config::BalloonRouterMode;
use pc_core::{Output, Rect, RouterAnalytic, SkippedNotBalloon, StageError, Step};
use pc_detect::router::{BalloonClass, BalloonDetection, BalloonRouter, MockBalloonRouter};
use pc_detect::{MockDetector, RawBlock};
use pc_pipeline::cache::CachePaths;
use pc_pipeline::{
    ImageOutcome, PipelineCtx, PipelineOptions, SharedDetector, SkipReason, EXIT_PARTIAL,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// 24x24 = 576 px each, above `box_min_size` (400): nothing in preprocessing removes them, so
/// the router is the only thing that can take one out.
const A: Rect = Rect {
    x1: 4,
    y1: 4,
    x2: 28,
    y2: 28,
};
const B: Rect = Rect {
    x1: 36,
    y1: 4,
    x2: 60,
    y2: 28,
};

fn raw_block(rect: Rect) -> RawBlock {
    RawBlock {
        rect,
        class_index: 1,
        confidence: 0.9,
    }
}

/// Detector reporting `rects`, with the mask painted inside each so the §8.3 step 6 coverage
/// filter keeps every one of them.
fn detector(rects: &[Rect]) -> SharedDetector {
    SharedDetector::new(Arc::new(
        MockDetector::new()
            .with_blocks(rects.iter().copied().map(raw_block).collect())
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

/// A inside a `text_free` detection (tf 1.0, tb 0.0: dropped under lenient), B inside a
/// `text_bubble` detection (tb 1.0: kept). The two detections are disjoint.
fn a_free_b_bubble() -> MockBalloonRouter {
    MockBalloonRouter::new(vec![
        covering(BalloonClass::TextFree, A),
        covering(BalloonClass::TextBubble, B),
    ])
}

/// A router that must never be consulted.
struct PanickingRouter;

impl BalloonRouter for PanickingRouter {
    fn detect_balloons(
        &self,
        _image: &image::RgbImage,
    ) -> Result<Vec<BalloonDetection>, StageError> {
        panic!("the balloon router was consulted");
    }
}

/// Fails (per image) on a base image of height `fail_height`, routes like
/// [`a_free_b_bubble`] otherwise. The router sees only the image, so the page is selected by
/// its size.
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

/// A named edit of the run's options (a resume flag).
type EditOptions = fn(&mut PipelineOptions);

struct Run {
    outcome: ImageOutcome,
    root: PathBuf,
    cache: PathBuf,
    page: PathBuf,
}

/// One `process_image` run of `in/page01.png` under `root`, with `mode` written into the
/// profile, `router` injected iff `Some`, and `edit` applied last. Re-running with the same
/// `root` reuses the same page and cache directory (needed by the resume tests).
fn run(
    root: &Path,
    page_size: (u32, u32),
    mode: BalloonRouterMode,
    detect: &SharedDetector,
    router: Option<&dyn BalloonRouter>,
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
    edit(&mut options);
    let mut ctx = PipelineCtx::new(detect);
    if let Some(router) = router {
        ctx = ctx.with_router(router);
    }
    let outcome = pc_pipeline::process_image(&page, &options, &ctx);
    Run {
        outcome,
        root: root.to_path_buf(),
        cache,
        page,
    }
}

fn entry(run: &Run) -> CachePaths {
    CachePaths::discover(&run.cache, &run.page)
        .unwrap()
        .expect("a disk-mode run leaves a cache entry")
}

fn raw_rects(run: &Run) -> Vec<Rect> {
    pc_pipeline::checkpoint::read_page_raw(&entry(run).for_output(Output::RawJson))
        .expect("the detect checkpoint is written in disk mode")
        .blocks
        .iter()
        .map(|block| block.rect)
        .collect()
}

fn clean_rects(run: &Run) -> Vec<Rect> {
    pc_pipeline::checkpoint::read_page(&entry(run).for_output(Output::CleanJson))
        .expect("preprocessing ran and wrote #clean.json")
        .text_boxes
        .iter()
        .map(|tb| tb.rect)
        .collect()
}

fn mask_region_rects(run: &Run) -> Vec<Rect> {
    pc_pipeline::checkpoint::read_mask_data(&entry(run).for_output(Output::MaskDataJson))
        .expect("masking ran and wrote #mask_data.json")
        .regions
        .iter()
        .map(|region| region.rect)
        .collect()
}

fn overlaps(r: &Rect, s: &Rect) -> bool {
    r.x1 < s.x2 && s.x1 < r.x2 && r.y1 < s.y2 && s.y1 < r.y2
}

fn completed_analytics(run: &Run) -> &pc_pipeline::ImageAnalytics {
    match &run.outcome {
        ImageOutcome::Completed { analytics, .. } => analytics,
        other => panic!("premise: the page completes: {other:?}"),
    }
}

/// Every exported file, as `(file name, bytes)`, sorted by name.
fn exported(run: &Run) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = run
        .outcome
        .files_written()
        .iter()
        .map(|path| {
            (
                path.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read(path).unwrap(),
            )
        })
        .collect();
    files.sort();
    files
}

/// A checkpoint's bytes with this run's root directory and cache uuid replaced by fixed
/// tokens, so two runs in different temp dirs can be compared byte for byte.
fn normalised_checkpoint(run: &Run, output: Output) -> String {
    let entry = entry(run);
    let text = std::fs::read_to_string(entry.for_output(output)).unwrap();
    normalise_text(
        &text,
        &run.root.display().to_string(),
        &entry.uuid().to_string(),
    )
}

/// The pure half of [`normalised_checkpoint`]: `root` and `uuid` replaced by fixed tokens.
///
/// A path inside a JSON string has every `\` written as `\\`. On Linux and macOS a temp path
/// has no backslash, so `root` appears verbatim; on Windows it does not, and replacing only
/// the plain form left the temp directory's name in the text (CI run 48510424260, Windows leg:
/// two runs differed only in `.tmpYvx58z` vs `.tmp6IAsFE`). The JSON-escaped form is replaced
/// first because it is the longer token and, on Windows, the only one that actually occurs.
fn normalise_text(text: &str, root: &str, uuid: &str) -> String {
    let root_json_escaped = root.replace('\\', "\\\\");
    text.replace(&root_json_escaped, "<ROOT>")
        .replace(root, "<ROOT>")
        .replace(uuid, "<UUID>")
}

#[test]
// Additive (a new test, no existing assertion changed): the normaliser must erase a root that
// appears JSON-escaped, which is the only form a Windows temp path takes inside a checkpoint.
// Red against the previous plain-`replace` body, which left the escaped root in the text.
fn the_normaliser_erases_a_windows_root_in_its_json_escaped_form() {
    let root = r"C:\Users\RUNNER~1\AppData\Local\Temp\.tmpYvx58z";
    let text = r#"{"original_path": "C:\\Users\\RUNNER~1\\AppData\\Local\\Temp\\.tmpYvx58z\\in\\page01.png", "id": "abc-123"}"#;
    assert_eq!(
        normalise_text(text, root, "abc-123"),
        r#"{"original_path": "<ROOT>\\in\\page01.png", "id": "<UUID>"}"#
    );
    // A POSIX root (no backslash) is still replaced, exactly as before.
    assert_eq!(
        normalise_text("/tmp/.tmpA/in/p.png abc-123", "/tmp/.tmpA", "abc-123"),
        "<ROOT>/in/p.png <UUID>"
    );
}

// ------------------------------------------------------------------ key off

#[test]
// Brief T4 ("key `off` never touches the router"; R1/R10): with the key off, an injected
// router is never consulted, and both blocks reach `#clean.json`. Red if the router runs
// whenever one is injected, regardless of the key.
fn with_the_router_off_an_injected_router_is_never_called() {
    let dir = tempfile::tempdir().unwrap();
    let router = a_free_b_bubble();
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Some(&router),
        |_| {},
    );
    assert_eq!(router.calls(), 0);
    let clean = clean_rects(&run);
    assert!(clean.iter().any(|r| r.contains(A.center())), "{clean:?}");
    assert!(clean.iter().any(|r| r.contains(B.center())), "{clean:?}");
    assert_eq!(completed_analytics(&run).router, None);
}

#[test]
// Brief T4 ("off = byte-identical outputs and no router calls"; R1/R10, plan RT5-2): with the
// key off, a run with a PANICKING router injected and a run with no router at all leave
// byte-identical `#raw.json`, `#clean.json` and `#mask_data.json` (root dir and uuid
// normalised) and byte-identical exported files. Red if the off path consults the router (the
// panic propagates: `process_image` has no `catch_unwind`), or if injecting a router changes
// anything while the key is off.
fn with_the_router_off_outputs_are_byte_identical_to_a_run_without_a_router() {
    let with_dir = tempfile::tempdir().unwrap();
    let without_dir = tempfile::tempdir().unwrap();
    let with = run(
        with_dir.path(),
        (64, 64),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Some(&PanickingRouter),
        |_| {},
    );
    let without = run(
        without_dir.path(),
        (64, 64),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        None,
        |_| {},
    );
    assert!(with.outcome.is_completed(), "{:?}", with.outcome);
    assert!(without.outcome.is_completed(), "{:?}", without.outcome);
    for output in [Output::RawJson, Output::CleanJson, Output::MaskDataJson] {
        assert_eq!(
            normalised_checkpoint(&with, output),
            normalised_checkpoint(&without, output),
            "{output:?}"
        );
    }
    let files = exported(&with);
    assert!(!files.is_empty(), "premise: the run exports something");
    assert_eq!(files, exported(&without));
}

// ------------------------------------------------------------------ lenient

#[test]
// Brief T4 ("lenient drops exactly the routed blocks from mask/inpaint input"; R6/R12): A
// (under `text_free`) is in no `#clean.json` text box and no `#mask_data.json` region (the
// regions are what the inpainter selects from); B (under `text_bubble`) is in both
// (anti-vacuity: the page did reach masking with text). Red if routing is applied to the
// analytics only, or after preprocessing.
fn with_lenient_the_routed_block_never_reaches_clean_json_or_mask_data() {
    let dir = tempfile::tempdir().unwrap();
    let router = a_free_b_bubble();
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Some(&router),
        |_| {},
    );
    assert_eq!(router.calls(), 1);
    let clean = clean_rects(&run);
    assert!(clean.iter().all(|r| !overlaps(r, &A)), "{clean:?}");
    assert!(clean.iter().any(|r| r.contains(B.center())), "{clean:?}");
    let regions = mask_region_rects(&run);
    assert!(regions.iter().all(|r| !overlaps(r, &A)), "{regions:?}");
    assert!(regions.iter().any(|r| overlaps(r, &B)), "{regions:?}");
}

#[test]
// Fable ruling §1 ("`#raw.json` and the raw mask keep the detect stage's output"; plan RT5-4):
// with lenient, the detect checkpoint still holds BOTH blocks, in order, although the router
// ran (1 call) and dropped A. Red if the filter is moved before the `#raw.json` write.
fn with_lenient_the_raw_checkpoint_keeps_every_detected_block() {
    let dir = tempfile::tempdir().unwrap();
    let router = a_free_b_bubble();
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Some(&router),
        |_| {},
    );
    assert_eq!(router.calls(), 1, "premise: routing ran");
    assert_eq!(raw_rects(&run), vec![A, B]);
}

#[test]
// Brief T4 (analytics: per-page record of skipped blocks carrying `tb`/`tf`; plan RT5-5): a
// completed lenient page carries exactly one router analytic naming the page, the number of
// blocks routed (2), and A with tb 0.0 / tf 1.0 -- at scale 1.0 the original-image rect is A
// itself. Red if the analytic is missing, counts the kept blocks, or loses the scores.
fn with_lenient_the_analytics_carry_each_skipped_block_with_its_scores() {
    let dir = tempfile::tempdir().unwrap();
    let router = a_free_b_bubble();
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Some(&router),
        |_| {},
    );
    assert_eq!(
        completed_analytics(&run).router,
        Some(RouterAnalytic {
            path: run.page.clone(),
            blocks_in: 2,
            skipped_not_balloon: vec![SkippedNotBalloon {
                rect: A,
                tb: 0.0,
                tf: 1.0,
            }],
        })
    );
}

#[test]
// Brief T4 ("scale-0.5 frame test: router receives the base image; box coordinates map back";
// Fable §7.1: rects in ORIGINAL-image coordinates like `RemovedBox`, §2.7 / §9.3 step 7). Page
// 128x256 with height targets 64..128 is scaled by exactly 0.5 (§8.3 step 2: ceil(256/128) =
// 2 <= 256/64), so the detector and the router see a 64x128 base image and the blocks are in
// base coordinates. A (4,4,28,28) / 0.5 = (8,8,56,56) by hand. Red if the router is fed the
// original image (128x256), or the report is left in base coordinates (4,4,28,28).
fn the_router_receives_the_base_image_and_skipped_rects_are_reported_in_original_coordinates() {
    let dir = tempfile::tempdir().unwrap();
    let router = a_free_b_bubble();
    let run = run(
        dir.path(),
        (128, 256),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Some(&router),
        |options| {
            options.profile.general.input_height_lower_target = 64;
            options.profile.general.input_height_upper_target = 128;
        },
    );
    assert_eq!(router.seen_sizes(), vec![(64, 128)]);
    let report = completed_analytics(&run)
        .router
        .as_ref()
        .expect("lenient pages carry a router analytic");
    assert_eq!(report.blocks_in, 2);
    assert_eq!(
        report.skipped_not_balloon,
        vec![SkippedNotBalloon {
            rect: Rect::new(8, 8, 56, 56),
            tb: 0.0,
            tf: 1.0,
        }]
    );
    // The routing decision itself was taken in base coordinates: A is gone from the
    // base-coordinate `#clean.json`, B is not.
    let clean = clean_rects(&run);
    assert!(clean.iter().all(|r| !overlaps(r, &A)), "{clean:?}");
    assert!(clean.iter().any(|r| r.contains(B.center())), "{clean:?}");
}

#[test]
// R4 at the pipeline ("no detections = keep"): a router that sees nothing keeps every block;
// both reach `#clean.json`. Red if absence is read as "not a balloon".
fn a_router_that_detects_nothing_keeps_every_block() {
    let dir = tempfile::tempdir().unwrap();
    let router = MockBalloonRouter::new(vec![]);
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Some(&router),
        |_| {},
    );
    assert_eq!(router.calls(), 1);
    let clean = clean_rects(&run);
    assert!(clean.iter().any(|r| r.contains(A.center())), "{clean:?}");
    assert!(clean.iter().any(|r| r.contains(B.center())), "{clean:?}");
}

#[test]
// Brief T4 / Fable §1 graft (a) ("no inference when the page has zero blocks"): a page with
// no detected block does not call the router, and stays the ordinary no-text skip. Red if the
// router is called unconditionally.
fn a_page_with_no_detected_block_does_not_call_the_router() {
    let dir = tempfile::tempdir().unwrap();
    let router = a_free_b_bubble();
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[]),
        Some(&router),
        |_| {},
    );
    assert_eq!(router.calls(), 0);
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
}

#[test]
// Brief T4 / Fable §6(c) ("a page whose blocks are ALL routed out = `Skipped {
// NoTextDetected }`, exported untouched; `SkipReason` stays closed"): both blocks under
// `text_free` -> the outcome is that skip, it still exports, and the exported page's pixels
// equal the input page's. Red if a routed-empty page fails, completes, or is not exported.
fn a_page_whose_every_block_is_routed_out_is_a_no_text_skip_exported_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let router = MockBalloonRouter::new(vec![
        covering(BalloonClass::TextFree, A),
        covering(BalloonClass::TextFree, B),
    ]);
    let run = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Some(&router),
        |_| {},
    );
    assert_eq!(router.calls(), 1);
    let ImageOutcome::Skipped {
        reason,
        files_written,
        ..
    } = &run.outcome
    else {
        panic!("expected a NoTextDetected skip, got {:?}", run.outcome);
    };
    assert_eq!(reason, &SkipReason::NoTextDetected);
    assert!(
        !files_written.is_empty(),
        "the skipped page is still exported"
    );
    let input = image::open(&run.page).unwrap().to_rgb8();
    let cleaned = files_written
        .iter()
        .find(|path| path.to_string_lossy().ends_with("_clean.png"))
        .unwrap_or_else(|| panic!("a cleaned export: {files_written:?}"));
    assert_eq!(image::open(cleaned).unwrap().to_rgb8(), input);
}

// ------------------------------------------------------------------ failure classes

#[test]
// Brief T4 / Fable §6(a) (router inference error = per-image `Failed`; cookbook rule 4), with
// the step AMENDED by Fable's detect-kind ruling 1(c) (2026-12-13, §16.60 pending ratification;
// frozen-test exit 2, joint decision = that ruling): classification is now part of producing
// the detect result, so the label is `Step::Detect` (was `Step::Preprocess`, §16.59 item 6).
// In a two-page batch where the router errs on one page (64x96) only, that page is
// `Failed { step: Detect }`, the other (64x64) completes, and the batch exits 2.
// Red if mapped to RunFatal (the batch would exit 1), to `Step::Preprocess`, or swallowed (both
// pages would complete).
fn a_router_inference_error_fails_only_that_page_at_the_detect_step() {
    let dir = tempfile::tempdir().unwrap();
    let inputs = dir.path().join("in");
    std::fs::create_dir_all(&inputs).unwrap();
    let good = common::write_page(&inputs, "page01.png", (64, 64));
    let bad = common::write_page(&inputs, "page02.png", (64, 96));
    let mut options = common::options(&dir.path().join("cache"), &dir.path().join("out"));
    options.profile.general.preferred_file_type = ".png".to_string();
    options.profile.text_detector.balloon_router = BalloonRouterMode::Lenient;
    let provider = detector(&[A, B]);
    let router = FailOnHeight { fail_height: 96 };
    let ctx = PipelineCtx::new(&provider).with_router(&router);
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
}

#[test]
// Brief T4 / Fable §6(b) and §1 graft (b) ("key `lenient` with no router injected is a
// content-independent error, never silently routes nothing"): `RunFatal { step: Preprocess }`
// on a page WITH blocks and on a page WITHOUT. Red if the check is skipped when the page has
// no block (the empty page would be a NoTextDetected skip), downgraded to Failed, or dropped
// (the page with blocks would complete unrouted).
fn lenient_without_an_injected_router_is_run_fatal_at_preprocess_whatever_the_page() {
    for rects in [vec![A, B], vec![]] {
        let dir = tempfile::tempdir().unwrap();
        let run = run(
            dir.path(),
            (64, 64),
            BalloonRouterMode::Lenient,
            &detector(&rects),
            None,
            |_| {},
        );
        match &run.outcome {
            ImageOutcome::RunFatal { step, .. } => {
                assert_eq!(*step, Step::Preprocess, "{rects:?}")
            }
            other => panic!("{rects:?}: expected RunFatal at Preprocess, got {other:?}"),
        }
    }
}

// ------------------------------------------------------------------ resume

#[test]
// Fable §1 (a `--skip-text-detection` resume routes the cached blocks again; plan RT5-10 first
// half), with the router-call count AMENDED by Fable's detect-kind ruling 1(b) (2026-12-13,
// §16.60 pending ratification; frozen-test exit 2, joint decision = that ruling): the lenient
// first run records every block's kind in `#raw.json`, and a resume TRUSTS a fully classified
// cache, so the resumed run applies the policy to the cached unfiltered blocks with 0 router
// calls (was 1, §16.59 item 4), and its `#clean.json` still lacks A. Red if resuming skips the
// policy (A would come back) or re-runs the router on a fully classified cache.
fn skip_text_detection_reapplies_the_policy_to_the_cached_kinds_without_a_router_call() {
    let dir = tempfile::tempdir().unwrap();
    let first_router = a_free_b_bubble();
    let first = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Some(&first_router),
        |_| {},
    );
    assert!(first.outcome.is_completed(), "{:?}", first.outcome);
    let second_router = a_free_b_bubble();
    let second = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Some(&second_router),
        |options| options.skips.text_detection = true,
    );
    assert!(second.outcome.is_completed(), "{:?}", second.outcome);
    assert_eq!(second_router.calls(), 0);
    assert_eq!(raw_rects(&second), vec![A, B]);
    let clean = clean_rects(&second);
    assert!(clean.iter().all(|r| !overlaps(r, &A)), "{clean:?}");
    assert!(clean.iter().any(|r| r.contains(B.center())), "{clean:?}");
}

#[test]
// Brief T4 ("resume at mask/inpaint stage does not call the router"; Fable §4's ground that a
// run resumed at mask or later never routes; plan RT5-10 second half): after a lenient run,
// resuming with `--skip-preprocess` (starts at mask) and with `--skip-mask` (starts at
// denoise; inpaint follows) calls an injected router 0 times, and with NO router injected is
// not refused. Red if the router (or the missing-router refusal) is applied on a resume that
// never reaches the routing step.
fn resuming_at_the_mask_step_or_later_never_calls_nor_requires_the_router() {
    let dir = tempfile::tempdir().unwrap();
    let first = run(
        dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Some(&a_free_b_bubble()),
        |_| {},
    );
    assert!(first.outcome.is_completed(), "{:?}", first.outcome);
    let resumes: [(&str, EditOptions); 2] = [
        ("--skip-preprocess", |options| {
            options.skips.preprocess = true
        }),
        ("--skip-mask", |options| options.skips.mask = true),
    ];
    for (flag, edit) in resumes {
        let router = a_free_b_bubble();
        let with = run(
            dir.path(),
            (64, 64),
            BalloonRouterMode::Lenient,
            &detector(&[A, B]),
            Some(&router),
            edit,
        );
        assert!(!with.outcome.is_failed(), "{flag}: {:?}", with.outcome);
        assert_eq!(router.calls(), 0, "{flag}");
        let without = run(
            dir.path(),
            (64, 64),
            BalloonRouterMode::Lenient,
            &detector(&[A, B]),
            None,
            edit,
        );
        assert!(
            !without.outcome.is_failed(),
            "{flag}: {:?}",
            without.outcome
        );
    }
}

#[test]
// Fable §9 item 3 (mixed-state caches): a cache whose `#raw.json` was written with the key
// OFF, resumed with `--skip-text-detection` and the key LENIENT, routes (1 call) and its
// result is identical to a fresh lenient run: same `#clean.json` text boxes and
// byte-identical exported files. Red if a resume does not route (the opt-in silently doing
// nothing -- the ruled-out placement's defect).
fn a_cache_detected_with_the_key_off_and_resumed_lenient_matches_a_fresh_lenient_run() {
    let mixed_dir = tempfile::tempdir().unwrap();
    let off_router = a_free_b_bubble();
    let _ = run(
        mixed_dir.path(),
        (64, 64),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Some(&off_router),
        |_| {},
    );
    assert_eq!(off_router.calls(), 0, "premise: detected with the key off");
    let lenient_router = a_free_b_bubble();
    let mixed = run(
        mixed_dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Some(&lenient_router),
        |options| options.skips.text_detection = true,
    );
    assert_eq!(lenient_router.calls(), 1);

    let fresh_dir = tempfile::tempdir().unwrap();
    let fresh = run(
        fresh_dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Some(&a_free_b_bubble()),
        |_| {},
    );
    assert!(mixed.outcome.is_completed(), "{:?}", mixed.outcome);
    assert!(fresh.outcome.is_completed(), "{:?}", fresh.outcome);
    let clean = clean_rects(&mixed);
    assert!(clean.iter().all(|r| !overlaps(r, &A)), "{clean:?}");
    assert_eq!(clean, clean_rects(&fresh));
    let files = exported(&mixed);
    assert!(!files.is_empty(), "premise: the run exports something");
    assert_eq!(files, exported(&fresh));
}

#[test]
// Fable §9 item 3, the reverse direction: a cache detected with the key LENIENT, resumed with
// `--skip-text-detection` and the key OFF, does not route (0 calls), and its result is
// identical to a fresh off run: A is back in `#clean.json` (nothing routed was baked into
// `#raw.json`) and the exported files are byte-identical. Red if routed blocks leak into the
// detect checkpoint (A would stay gone under off).
fn a_cache_detected_lenient_and_resumed_with_the_key_off_matches_a_fresh_off_run() {
    let mixed_dir = tempfile::tempdir().unwrap();
    let lenient_router = a_free_b_bubble();
    let _ = run(
        mixed_dir.path(),
        (64, 64),
        BalloonRouterMode::Lenient,
        &detector(&[A, B]),
        Some(&lenient_router),
        |_| {},
    );
    assert_eq!(
        lenient_router.calls(),
        1,
        "premise: detected with routing on"
    );
    let off_router = a_free_b_bubble();
    let mixed = run(
        mixed_dir.path(),
        (64, 64),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        Some(&off_router),
        |options| options.skips.text_detection = true,
    );
    assert_eq!(off_router.calls(), 0);

    let fresh_dir = tempfile::tempdir().unwrap();
    let fresh = run(
        fresh_dir.path(),
        (64, 64),
        BalloonRouterMode::Off,
        &detector(&[A, B]),
        None,
        |_| {},
    );
    assert!(mixed.outcome.is_completed(), "{:?}", mixed.outcome);
    assert!(fresh.outcome.is_completed(), "{:?}", fresh.outcome);
    let clean = clean_rects(&mixed);
    assert!(clean.iter().any(|r| r.contains(A.center())), "{clean:?}");
    assert_eq!(clean, clean_rects(&fresh));
    let files = exported(&mixed);
    assert!(!files.is_empty(), "premise: the run exports something");
    assert_eq!(files, exported(&fresh));
}

// ------------------------------------------------------------------ ocr and strips

#[test]
// Fable §10 Q4 / plan RT5-11 (`ocr` does not route; the key is a cleaning policy): with
// `performing_ocr` and the key lenient, an injected router is never called, a missing router
// is not refused, and `#clean.json` keeps both blocks. Red if routing (or the missing-router
// refusal) is applied to the `ocr` path.
fn an_ocr_run_neither_calls_nor_requires_the_router() {
    let routers: [Option<MockBalloonRouter>; 2] = [Some(a_free_b_bubble()), None];
    for router in routers {
        let dir = tempfile::tempdir().unwrap();
        let run = run(
            dir.path(),
            (64, 64),
            BalloonRouterMode::Lenient,
            &detector(&[A, B]),
            router.as_ref().map(|r| r as &dyn BalloonRouter),
            |options| options.performing_ocr = true,
        );
        assert!(!run.outcome.is_failed(), "{:?}", run.outcome);
        assert_eq!(router.as_ref().map_or(0, MockBalloonRouter::calls), 0);
        let clean = clean_rects(&run);
        assert!(clean.iter().any(|r| r.contains(A.center())), "{clean:?}");
        assert!(clean.iter().any(|r| r.contains(B.center())), "{clean:?}");
    }
}

#[test]
// Brief T4 (split-strip path, `process_image_with_splitting`) + Fable §7.1 ("strip pages:
// segment-local, as `OcrAnalytic.removed`") + §16.14 item 2 (`merge_analytics` is a reader of
// `ImageAnalytics`, cookbook rule 14): pc-testkit's 1000x8000 strip is cut into 4 segments by
// a default run; each segment is routed on its own (4 calls) and the strip reports ONE router
// analytic: path = the strip, `blocks_in` summed (2 x 4 = 8), every segment's skipped block
// listed (4). Red if `merge_analytics` drops the router field (None) or keeps only one
// segment's (1 skipped / 2 in). The skipped rects' segment-local coordinates are stated in
// §16.59, not pinned here.
fn a_split_strip_routes_each_segment_and_reports_one_merged_router_analytic() {
    let dir = tempfile::tempdir().unwrap();
    let mut options = common::options(&dir.path().join("cache"), &dir.path().join("out"));
    options.profile.general.preferred_file_type = ".png".to_string();
    options.profile.text_detector.balloon_router = BalloonRouterMode::Lenient;
    options.save_only = Some(pc_pipeline::SaveOnly::Cleaned);
    options.skips.denoise = true;
    let strip = pc_testkit::paths::long_strip();
    let router = a_free_b_bubble();
    let provider = detector(&[A, B]);
    let ctx = PipelineCtx::new(&provider).with_router(&router);
    let outcome = pc_pipeline::process_image_with_splitting(&strip, &options, &ctx);
    assert_eq!(router.calls(), 4, "premise: one routing per segment");
    let ImageOutcome::Completed { analytics, .. } = &outcome else {
        panic!("premise: the strip completes: {outcome:?}");
    };
    let report = analytics
        .router
        .as_ref()
        .expect("the strip carries a router analytic");
    assert_eq!(report.path, strip);
    assert_eq!(report.blocks_in, 8);
    assert_eq!(report.skipped_not_balloon.len(), 4);
    assert!(
        report
            .skipped_not_balloon
            .iter()
            .all(|skipped| skipped.tb == 0.0 && skipped.tf == 1.0),
        "{:?}",
        report.skipped_not_balloon
    );
}
