//! Task SD-3, requirement S3-3 (E-F, maintainer: "không bỏ sót text nào detect"; DEVIATION(9)
//! fail-open): on an `ocr` run with a report sink, a box whose OCR read fails is kept with empty
//! text AND a WARN names the page, once per failed box -- the row is not silently empty.
//!
//! DELIBERATELY IN ITS OWN INTEGRATION-TEST BINARY (the `br3_router_all_routed_warn.rs`
//! pattern): the log is captured through a subscriber installed for this test only, and no
//! other test in the binary may emit into it or race the callsite-interest cache. Do not add
//! tests here.
//!
//! FROZEN once committed.

mod common;

use pc_core::Rect;
use pc_detect::router::{BalloonClass, BalloonDetection, MockBalloonRouter};
use pc_detect::{MockDetector, RawBlock};
use pc_ocr::{MockOcrEngine, MockOcrFactory};
use pc_pipeline::{CollectingReportSink, PipelineCtx, SharedDetector};
use std::io::Write;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct CapturedLog(Arc<Mutex<Vec<u8>>>);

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

#[test]
// Two boxes, every read fails: exactly TWO lines carry the report's WARN
// ("report: no OCR text for this box"), each naming the page file; both rows are kept with empty
// text (premise). Red if the failure is silent, or warned once per page instead of per box.
fn every_failed_read_on_an_ocr_report_run_is_warned_naming_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let page = common::write_page(dir.path(), "sd3warnpage.png", (200, 200));
    let provider = SharedDetector::new(Arc::new(
        MockDetector::new()
            .with_blocks(
                [Rect::new(20, 20, 80, 60), Rect::new(20, 100, 80, 140)]
                    .into_iter()
                    .map(|rect| RawBlock {
                        rect,
                        class_index: 1,
                        confidence: 0.9,
                    })
                    .collect(),
            )
            .with_block_fill(255),
    ));
    let factory = MockOcrFactory::new(MockOcrEngine::new().failing());
    let router = MockBalloonRouter::new(vec![BalloonDetection {
        class: BalloonClass::TextBubble,
        x1: 0.0,
        y1: 0.0,
        x2: 200.0,
        y2: 200.0,
        score: 0.9,
    }]);
    let sink = CollectingReportSink::new();
    let ctx = PipelineCtx::new(&provider)
        .with_ocr(&factory)
        .with_router(&router)
        .with_report_sink(&sink);
    let mut options = common::options(&dir.path().join("cache"), &dir.path().join("out"));
    options.performing_ocr = true;
    options.profile.preprocessor.ocr_enabled = true;
    options.profile.preprocessor.ocr_blacklist_pattern = ".*".to_string();
    options.profile.preprocessor.ocr_max_size = 10_000_000_000;

    let log = CapturedLog::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(log.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::WARN)
        .finish();
    let outcome = tracing::subscriber::with_default(subscriber, || {
        pc_pipeline::process_image(&page, &options, &ctx)
    });

    assert!(!outcome.is_failed(), "{outcome:?}");
    let texts: Vec<String> = sink
        .pages()
        .into_iter()
        .flat_map(|page| page.rows)
        .map(|row| row.text)
        .collect();
    assert_eq!(texts, vec![String::new(), String::new()], "premise");
    let captured = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    let warned: Vec<&str> = captured
        .lines()
        .filter(|line| line.contains("report: no OCR text for this box"))
        .collect();
    assert_eq!(warned.len(), 2, "{captured}");
    for line in warned {
        assert!(line.contains("WARN"), "{line}");
        assert!(line.contains("sd3warnpage.png"), "{line}");
    }
}
