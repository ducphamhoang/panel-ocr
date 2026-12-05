//! Task T4 (Fable ruling §6(c), "The WARN is ADOPTED AND TESTED") -- a page whose every
//! detected block is routed out by the balloon router (§16.59, pending ratification) is
//! `Skipped { NoTextDetected }`, and the analytics of a skipped page are never printed, so
//! one WARN naming the page and the number of routed-out blocks is that page's ONLY report.
//!
//! DELIBERATELY IN ITS OWN INTEGRATION-TEST BINARY (the `colored_images_warn.rs` pattern): the
//! log is captured through a subscriber installed for this test only, and no other test in
//! the binary may emit into it or race the callsite-interest cache. Do not add tests here.
//!
//! FROZEN once committed.

mod common;

use pc_config::BalloonRouterMode;
use pc_core::Rect;
use pc_detect::router::{BalloonClass, BalloonDetection, MockBalloonRouter};
use pc_detect::{MockDetector, RawBlock};
use pc_pipeline::{ImageOutcome, PipelineCtx, SharedDetector, SkipReason};
use std::io::Write;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
struct CapturedLog(Arc<Mutex<Vec<u8>>>);

impl CapturedLog {
    fn contents(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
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

/// 24x24 blocks, above `box_min_size` (400).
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
/// 10x10 = 100 px, below `box_min_size` (400): preprocessing removes it whatever the router
/// decides.
const TINY: Rect = Rect {
    x1: 40,
    y1: 40,
    x2: 50,
    y2: 50,
};

fn detection(class: BalloonClass, r: Rect) -> BalloonDetection {
    BalloonDetection {
        class,
        x1: r.x1 as f32,
        y1: r.y1 as f32,
        x2: r.x2 as f32,
        y2: r.y2 as f32,
        score: 0.9,
    }
}

/// One lenient `process_image` run of `<dir>/<name>` with `rects` detected.
fn run(
    dir: &std::path::Path,
    name: &str,
    rects: [Rect; 2],
    router: &MockBalloonRouter,
) -> (std::path::PathBuf, ImageOutcome) {
    let page = common::write_page(dir, name, (64, 64));
    let mut options = common::options(&dir.join("cache"), &dir.join("out"));
    options.profile.general.preferred_file_type = ".png".to_string();
    options.profile.text_detector.balloon_router = BalloonRouterMode::Lenient;
    let provider = SharedDetector::new(Arc::new(
        MockDetector::new()
            .with_blocks(
                rects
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
    let outcome = pc_pipeline::process_image(
        &page,
        &options,
        &PipelineCtx::new(&provider).with_router(router),
    );
    (page, outcome)
}

#[test]
// Fable §6(c): a page whose 2 detected blocks are BOTH routed out emits a WARN (the subscriber
// passes WARN and above only) naming the page's path and the count 2. Two controls, same
// subscriber, each with 1 of 2 blocks routed out: a page whose other block survives (it
// completes, and its analytics report the drop), and a page whose other block is removed by
// preprocessing (`box_min_size`) -- also a `NoTextDetected` skip, but NOT all routed out.
// Neither gets the WARN. Red if the WARN is missing, lacks the page or the count, is logged
// below WARN, or fires on every (skipped) page with a drop.
fn a_page_whose_every_block_is_routed_out_warns_naming_the_page_and_the_count() {
    let log = CapturedLog::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(log.clone())
        .with_max_level(tracing::Level::WARN)
        .with_ansi(false)
        .without_time()
        .finish();

    tracing::subscriber::with_default(subscriber, || {
        let dir = tempfile::tempdir().unwrap();

        // Control: one of two blocks routed out -> Completed, no all-routed WARN.
        let partial = MockBalloonRouter::new(vec![
            detection(BalloonClass::TextFree, A),
            detection(BalloonClass::TextBubble, B),
        ]);
        let (_, outcome) = run(dir.path(), "partial01.png", [A, B], &partial);
        assert!(outcome.is_completed(), "premise: {outcome:?}");
        assert!(
            !log.contents().contains("routed out"),
            "a page with a kept block must not get the all-routed WARN: {:?}",
            log.contents()
        );

        // Control: one of two blocks routed out, the other removed by preprocessing -> a
        // NoTextDetected skip, but not an all-routed page: still no all-routed WARN.
        let a_free = MockBalloonRouter::new(vec![detection(BalloonClass::TextFree, A)]);
        let (_, outcome) = run(dir.path(), "tiny01.png", [A, TINY], &a_free);
        assert!(
            matches!(
                outcome,
                ImageOutcome::Skipped {
                    reason: SkipReason::NoTextDetected,
                    ..
                }
            ),
            "premise: {outcome:?}"
        );
        assert!(
            !log.contents().contains("routed out"),
            "a skipped page with a block preprocessing removed is not all routed out: {:?}",
            log.contents()
        );

        // Every block routed out -> Skipped { NoTextDetected } plus the WARN.
        let all = MockBalloonRouter::new(vec![
            detection(BalloonClass::TextFree, A),
            detection(BalloonClass::TextFree, B),
        ]);
        let (page, outcome) = run(dir.path(), "allfree01.png", [A, B], &all);
        match &outcome {
            ImageOutcome::Skipped { reason, .. } => assert_eq!(reason, &SkipReason::NoTextDetected),
            other => panic!("premise: a NoTextDetected skip, got {other:?}"),
        }
        let contents = log.contents();
        let warns: Vec<&str> = contents
            .lines()
            .filter(|line| line.contains("routed out"))
            .collect();
        assert_eq!(warns.len(), 1, "exactly one all-routed WARN: {contents:?}");
        let warn = warns[0];
        assert!(warn.contains("WARN"), "{warn:?}");
        assert!(
            warn.contains(&page.display().to_string()),
            "names the page: {warn:?}"
        );
        assert!(warn.contains("all 2 "), "names the count 2: {warn:?}");
    });
}
