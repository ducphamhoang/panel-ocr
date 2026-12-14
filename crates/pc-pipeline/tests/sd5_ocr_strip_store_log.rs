//! Task SD-5 (shared detect; ratification pending) -- on a long strip, `ocr` and `clean` share
//! ONE set of detect-store entries, one per segment, in either order. Requirement S5-7 (brief
//! scope 3 + maintainer "Chi nen co 1 single source of truth"): the second command's run on the
//! same strip with the same store detects NOTHING (inner detector calls stay at 4) and logs one
//! `detect store: hit <segment>` per segment and no miss; the first logs 4 misses. The router
//! store behaves the same (4 inner classifications across both runs).
//!
//! DELIBERATELY IN ITS OWN INTEGRATION-TEST BINARY (the `sd1_detect_store_log.rs` pattern): the
//! log is captured through a subscriber installed for this test only. Do not add tests here.
//!
//! FROZEN once committed.

mod common;

use pc_config::BalloonRouterMode;
use pc_core::{Language, Rect, StageError};
use pc_detect::router::{BalloonClass, BalloonDetection, MockBalloonRouter};
use pc_detect::{MockDetector, RawBlock, TextDetector};
use pc_ocr::{OcrEngine, OcrEngineFactory};
use pc_pipeline::detect_store::{
    DetectKeyConfig, DetectStore, ModelIdentity, StoreBackedProvider, StoreBackedRouter,
};
use pc_pipeline::{CollectingReportSink, PipelineCtx, PipelineOptions, SharedDetector};
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct CapturedLog(Arc<Mutex<Vec<u8>>>);

impl CapturedLog {
    fn take(&self) -> String {
        String::from_utf8(std::mem::take(&mut *self.0.lock().unwrap())).unwrap()
    }
}

impl Write for CapturedLog {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for CapturedLog {
    type Writer = CapturedLog;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

fn lines_with<'a>(log: &'a str, prefix: &str) -> Vec<&'a str> {
    log.lines().filter(|l| l.contains(prefix)).collect()
}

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
    fn engine_for(&self, _language: Option<Language>) -> Option<&dyn OcrEngine> {
        Some(&self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Command {
    Ocr,
    Clean,
}

/// `run_ocr`'s option set (sd3_ocr_kind_rows.rs) or a cheap lenient `clean`.
fn options(command: Command, root: &Path) -> PipelineOptions {
    let mut options = common::options(&root.join("cache"), &root.join("out"));
    match command {
        Command::Ocr => {
            options.performing_ocr = true;
            options.profile.preprocessor.ocr_enabled = true;
            options.profile.preprocessor.ocr_blacklist_pattern = ".*".to_string();
            options.profile.preprocessor.ocr_max_size = 10_000_000_000;
        }
        Command::Clean => {
            options.profile.general.preferred_file_type = ".png".to_string();
            options.profile.text_detector.balloon_router = BalloonRouterMode::Lenient;
            options.save_only = Some(pc_pipeline::SaveOnly::Cleaned);
            options.skips.denoise = true;
        }
    }
    options
}

/// One run of `command` on the strip with both store wrappers over `store`, keyed by the run's
/// own final profile (as `pc-cli` keys them). Returns the captured log of the run.
fn run(
    command: Command,
    root: &Path,
    store: &Path,
    inner: &SharedDetector,
    router: &MockBalloonRouter,
    log: &CapturedLog,
) -> String {
    let id = |s: &str| ModelIdentity {
        model_sha256: s.into(),
        device: "cpu".into(),
    };
    let options = options(command, root);
    let provider = StoreBackedProvider::new(
        inner,
        DetectStore::new(store),
        id("D"),
        DetectKeyConfig::from_profile(&options.profile),
    );
    let srouter = StoreBackedRouter::new(router, DetectStore::new(store), id("R"));
    let factory = SizeEchoFactory(SizeEcho);
    let sink = CollectingReportSink::new();
    let mut ctx = PipelineCtx::new(&provider).with_router(&srouter);
    if command == Command::Ocr {
        ctx = ctx.with_ocr(&factory).with_report_sink(&sink);
    }
    let outcome =
        pc_pipeline::process_image_with_splitting(&pc_testkit::paths::long_strip(), &options, &ctx);
    assert!(outcome.is_completed(), "{command:?}: {outcome:?}");
    if command == Command::Ocr {
        let rows: usize = sink.pages().iter().map(|p| p.rows.len()).sum();
        assert_eq!(rows, 8, "premise: 2 rows x 4 segments");
    }
    log.take()
}

/// Exactly `n` counted lines of `prefix` + `expect`, each INFO and naming a SEGMENT (never the
/// strip), and none of the other outcome.
fn assert_store_lines(log: &str, prefix: &str, expect: &str, n: usize, label: &str) {
    let other = if expect == "hit" { "miss" } else { "hit" };
    let lines = lines_with(log, &format!("{prefix}: {expect} "));
    assert_eq!(lines.len(), n, "{label}: {log}");
    assert!(
        lines_with(log, &format!("{prefix}: {other} ")).is_empty(),
        "{label}: {log}"
    );
    for line in lines {
        assert!(line.contains(" INFO "), "{label}: {line}");
        if prefix == "detect store" {
            assert!(
                line.contains(pc_pipeline::SEGMENT_INFIX),
                "{label}: a segment, not the strip: {line}"
            );
        }
    }
}

#[test]
// S5-7. Both orders, each on a fresh store: run 1 logs 4 `detect store: miss <segment>` and 4
// `router store: miss`; run 2 (the other command, its own image cache, the same store) logs 4
// `detect store: hit <segment>` / 4 `router store: hit` and no miss, and the inner detector and
// router are each called 4 times in total. Red if `ocr` detects the whole strip (its key can never
// match `clean`'s per-segment keys: 1 miss + 4 misses, 5 inner calls), if the two commands write
// different segment bytes, or if either command's key config differs on a strip.
fn ocr_and_clean_share_one_detect_store_entry_per_strip_segment_in_either_order() {
    let log = CapturedLog::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(log.clone())
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .without_time()
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        for (first, second) in [
            (Command::Ocr, Command::Clean),
            (Command::Clean, Command::Ocr),
        ] {
            let label = format!("{first:?} then {second:?}");
            let dir = tempfile::tempdir().unwrap();
            let store = dir.path().join("store");
            let mock = Arc::new(
                MockDetector::new()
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
            );
            let inner = SharedDetector::new(mock.clone() as Arc<dyn TextDetector>);
            let router = MockBalloonRouter::new(vec![
                covering(BalloonClass::TextBubble, UPPER),
                covering(BalloonClass::TextFree, LOWER),
            ]);

            let one = run(
                first,
                &dir.path().join("one"),
                &store,
                &inner,
                &router,
                &log,
            );
            assert_store_lines(&one, "detect store", "miss", 4, &label);
            assert_store_lines(&one, "router store", "miss", 4, &label);
            assert_eq!(mock.calls(), 4, "{label}: run 1 detects every segment");

            let two = run(
                second,
                &dir.path().join("two"),
                &store,
                &inner,
                &router,
                &log,
            );
            assert_store_lines(&two, "detect store", "hit", 4, &label);
            assert_store_lines(&two, "router store", "hit", 4, &label);
            assert_eq!(mock.calls(), 4, "{label}: run 2 detects nothing");
            assert_eq!(router.calls(), 4, "{label}: run 2 classifies nothing");
        }
    });
}
