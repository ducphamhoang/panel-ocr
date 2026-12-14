//! SD-1 (shared detect, Fable ruling D1-D4, ratification pending) -- the per-page store log
//! lines the real-model acceptance (SD-6) counts: each wrapper logs exactly ONE INFO line per
//! page, `detect store: hit|miss <path>` / `router store: hit|miss <path>`.
//!
//! DELIBERATELY IN ITS OWN INTEGRATION-TEST BINARY (the `br3_router_all_routed_warn.rs`
//! pattern): the log is captured through a subscriber installed for this test only. Do not add
//! tests here.

mod common;

use pc_config::BalloonRouterMode;
use pc_core::Rect;
use pc_detect::router::{BalloonClass, BalloonDetection, MockBalloonRouter};
use pc_detect::{MockDetector, RawBlock, TextDetector};
use pc_pipeline::detect_store::{
    DetectKeyConfig, DetectStore, ModelIdentity, StoreBackedProvider, StoreBackedRouter,
};
use pc_pipeline::{PipelineCtx, SharedDetector};
use std::io::Write;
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

#[test]
// SD-1 brief item 7. Run 1 (empty store): exactly one INFO `detect store: miss <page>` and one
// INFO `router store: miss `; run 2 (same store): exactly one `detect store: hit <page>` and one
// `router store: hit `, and no miss line. Run 3, after the detector entry's blocks.json is
// truncated (SD-1 review F4): exactly one counted line, `detect store: miss <page>`, and no
// `detect store: hit ` (the WARN `ignoring unusable entry` is allowed and required). Counted by
// the FULL `detect store: hit ` / `detect store: miss ` prefixes the acceptance counts. Red if a
// wrapper logs per call more than once, logs at another level, drops the page path, changes the
// prefix, or logs a hit (or a second line) on the corrupt-entry path.
fn each_wrapper_logs_one_hit_or_miss_line_per_page() {
    let log = CapturedLog::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(log.clone())
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .without_time()
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        let dir = tempfile::tempdir().unwrap();
        let page = common::write_page(dir.path(), "p.png", (64, 64));
        let store = dir.path().join("store");
        let a = Rect::new(4, 4, 28, 28);
        let inner = SharedDetector::new(Arc::new(
            MockDetector::new()
                .with_blocks(vec![RawBlock {
                    rect: a,
                    class_index: 1,
                    confidence: 0.9,
                }])
                .with_block_fill(255),
        ) as Arc<dyn TextDetector>);
        let router = MockBalloonRouter::new(vec![BalloonDetection {
            class: BalloonClass::TextBubble,
            x1: 4.0,
            y1: 4.0,
            x2: 28.0,
            y2: 28.0,
            score: 0.9,
        }]);
        let id = |s: &str| ModelIdentity {
            model_sha256: s.into(),
            device: "cpu".into(),
        };
        for (run, expect) in [("c1", "miss"), ("c2", "hit")] {
            let mut o = common::options(&dir.path().join(run), &dir.path().join("out"));
            o.profile.general.preferred_file_type = ".png".to_string();
            o.profile.text_detector.balloon_router = BalloonRouterMode::Lenient;
            let wrapped = StoreBackedProvider::new(
                &inner,
                DetectStore::new(&store),
                id("A"),
                DetectKeyConfig::from_profile(&o.profile),
            );
            let srouter = StoreBackedRouter::new(&router, DetectStore::new(&store), id("R"));
            let out = pc_pipeline::process_image(
                &page,
                &o,
                &PipelineCtx::new(&wrapped).with_router(&srouter),
            );
            assert!(out.is_completed(), "{run}: {out:?}");
            let text = log.take();
            let mut det = lines_with(&text, "detect store: hit ");
            det.extend(lines_with(&text, "detect store: miss "));
            assert_eq!(det.len(), 1, "{run}: {text:?}");
            assert!(det[0].contains(" INFO "), "{run}: {:?}", det[0]);
            assert!(
                det[0].contains(&format!("detect store: {expect} {}", page.display())),
                "{run}: {:?}",
                det[0]
            );
            let mut rou = lines_with(&text, "router store: hit ");
            rou.extend(lines_with(&text, "router store: miss "));
            assert_eq!(rou.len(), 1, "{run}: {text:?}");
            assert!(rou[0].contains(" INFO "), "{run}: {:?}", rou[0]);
            assert!(
                rou[0].contains(&format!("router store: {expect} ")),
                "{run}: {:?}",
                rou[0]
            );
        }
        assert_eq!(router.calls(), 1);

        // Run 3: a corrupt detector entry -> WARN + exactly one counted miss line.
        let entries: Vec<_> = std::fs::read_dir(store.join("detector"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| !p.file_name().unwrap().to_string_lossy().starts_with('.'))
            .collect();
        assert_eq!(entries.len(), 1, "premise");
        let blocks = entries[0].join("blocks.json");
        let bytes = std::fs::read(&blocks).unwrap();
        std::fs::write(&blocks, &bytes[..bytes.len() / 2]).unwrap();
        let o = common::options(&dir.path().join("c3"), &dir.path().join("out"));
        let wrapped = StoreBackedProvider::new(
            &inner,
            DetectStore::new(&store),
            id("A"),
            DetectKeyConfig::from_profile(&o.profile),
        );
        let out = pc_pipeline::process_image(&page, &o, &PipelineCtx::new(&wrapped));
        assert!(out.is_completed(), "c3: {out:?}");
        let text = log.take();
        let hits = lines_with(&text, "detect store: hit ");
        let misses = lines_with(&text, "detect store: miss ");
        assert!(
            hits.is_empty(),
            "c3: no hit line on a corrupt entry: {text:?}"
        );
        assert_eq!(misses.len(), 1, "c3: {text:?}");
        assert!(
            misses[0].contains(&format!("detect store: miss {}", page.display())),
            "{:?}",
            misses[0]
        );
        let warns = lines_with(&text, "ignoring unusable entry");
        assert_eq!(warns.len(), 1, "c3: {text:?}");
        assert!(warns[0].contains(" WARN "), "{:?}", warns[0]);
    });
}
