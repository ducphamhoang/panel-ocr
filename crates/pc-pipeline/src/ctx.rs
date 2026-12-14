//! The two external resources the pipeline injects into stages (§3's `Ctx`), plus the
//! provider indirection §16.12 item 3 pins.

use pc_core::{PageReport, StageError};
use pc_detect::router::BalloonRouter;
use pc_detect::TextDetector;
use pc_inpaint::Inpainter;
use pc_ocr::OcrEngineFactory;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// spec §16.12 item 3 — per-image detector resolution.
///
/// §4.5 wants one shared `ort` session across rayon threads; §7.2.1 binds
/// `ReplayDetector` to one fixture stem at construction. A provider serves both: the
/// shared case returns the same `Arc` every time, the replay case builds a stem-bound
/// detector per image.
pub trait DetectorProvider: Send + Sync {
    fn detector_for(&self, original: &Path) -> Result<Arc<dyn TextDetector>, StageError>;

    /// Whether a failure from [`Self::detector_for`] dooms the whole run (§16.19 item 5).
    ///
    /// The criterion is causal, not textual: `true` iff the failure is independent of
    /// `original`, so every remaining image would fail identically for the same reason.
    /// Default `false` per §16.12 item 3.
    fn failures_are_run_fatal(&self) -> bool {
        false
    }
}

/// The §4.5 case: one detector, shared by every image.
pub struct SharedDetector(Arc<dyn TextDetector>);

impl SharedDetector {
    pub fn new(detector: Arc<dyn TextDetector>) -> Self {
        Self(detector)
    }
}

impl DetectorProvider for SharedDetector {
    fn detector_for(&self, _original: &Path) -> Result<Arc<dyn TextDetector>, StageError> {
        Ok(Arc::clone(&self.0))
    }
}

/// Pipeline-owned provider boundary for lazy inpainting acquisition (§16.40 item 2(d)).
pub trait InpainterProvider: Send + Sync {
    fn inpainter(&self) -> Result<Arc<dyn Inpainter>, StageError>;
    fn failures_are_run_fatal(&self) -> bool;
}

/// detect-kind (DK-4, ratification pending) -- where a run delivers its report rows: one
/// [`PageReport`] per ORIGINAL input page that exported (`Completed` or `Skipped`), recorded
/// once, after that page's export; on an `ocr` run, which exports nothing (task SD-3), once
/// per page that finished preprocessing. A failed page records nothing. Rows travel here rather than
/// in `ImageAnalytics` because a `Skipped` outcome carries no analytics, and an all-routed-out
/// page must still be listed. Called from rayon workers, hence `Send + Sync`.
pub trait ReportSink: Send + Sync {
    fn record(&self, page: PageReport);
}

/// The in-memory [`ReportSink`]: keeps every recorded page, in recording order (which is NOT
/// input order under `threads > 1`; the caller orders by its own input list).
#[derive(Debug, Default)]
pub struct CollectingReportSink {
    pages: Mutex<Vec<PageReport>>,
}

impl CollectingReportSink {
    pub fn new() -> Self {
        Self::default()
    }

    /// A copy of every page recorded so far.
    pub fn pages(&self) -> Vec<PageReport> {
        self.pages
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

impl ReportSink for CollectingReportSink {
    fn record(&self, page: PageReport) {
        self.pages
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(page);
    }
}

/// The resources a run injects into the stages. `ocr` and `inpainter` remain optional so
/// callers may choose not to construct either engine. `router` (§16.59, pending
/// ratification) is the balloon router; it is consulted only when the run needs each block's
/// kind (`[text_detector] balloon_router = "lenient"` on `clean`, or a `report` sink), and such
/// a run that reaches preprocessing without one is run-fatal (`single::run_stages`). `report`
/// (detect-kind, ratification pending) is `None` unless the caller asked for report rows.
#[derive(Clone, Copy)]
pub struct PipelineCtx<'a> {
    pub detectors: &'a dyn DetectorProvider,
    pub ocr: Option<&'a dyn OcrEngineFactory>,
    pub inpainter: Option<&'a dyn InpainterProvider>,
    pub router: Option<&'a dyn BalloonRouter>,
    pub report: Option<&'a dyn ReportSink>,
}

impl<'a> PipelineCtx<'a> {
    pub fn new(detectors: &'a dyn DetectorProvider) -> Self {
        Self {
            detectors,
            ocr: None,
            inpainter: None,
            router: None,
            report: None,
        }
    }

    pub fn with_ocr(mut self, ocr: &'a dyn OcrEngineFactory) -> Self {
        self.ocr = Some(ocr);
        self
    }

    pub fn with_inpainter(mut self, inpainter: &'a dyn InpainterProvider) -> Self {
        self.inpainter = Some(inpainter);
        self
    }

    pub fn with_router(mut self, router: &'a dyn BalloonRouter) -> Self {
        self.router = Some(router);
        self
    }

    pub fn with_report_sink(mut self, sink: &'a dyn ReportSink) -> Self {
        self.report = Some(sink);
        self
    }
}
