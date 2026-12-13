//! spec §2.7. These are reporting records, never control flow: a dropped box or an
//! unfitted mask is recorded here, not raised as a `StageError` (§2.9, §5.6).

use crate::{geometry::Rect, page::BlockKind};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OcrAnalytic {
    pub path: PathBuf,
    /// Boxes considered *before* removal (§9.3 step 7).
    pub num_boxes: usize,
    pub box_areas_ocred: Vec<i64>,
    pub box_areas_removed: Vec<i64>,
    /// Text + box in ORIGINAL image coordinates.
    pub removed: Vec<RemovedBox>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemovedBox {
    pub text: String,
    pub rect: Rect,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaskFittingAnalytic {
    pub path: PathBuf,
    pub fit_found: bool,
    pub candidate_index: usize,
    pub std_deviation: f64,
    pub thickness: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DenoiseAnalytic {
    pub path: PathBuf,
    /// sigma of ALL mask_data regions, not only the denoised ones (§11.3 step 6).
    pub std_deviations: Vec<f64>,
    pub boxes_denoised: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetectAnalytic {
    pub path: PathBuf,
    pub blocks_detected: usize,
    pub blocks_kept: usize,
}

/// §16.59 (pending ratification) -- what the opt-in balloon router did to one page (or, for a
/// split strip, to all its segments merged, §16.14 item 2). Present only when the router ran
/// (`[text_detector] balloon_router = "lenient"` on a `clean` run that reached preprocessing);
/// `None` in `ImageAnalytics` otherwise. Additive: no existing analytic type changes shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouterAnalytic {
    pub path: PathBuf,
    /// Blocks handed to the router (the detect stage's surviving blocks).
    pub blocks_in: usize,
    /// The blocks taken out of cleaning, in detection order.
    pub skipped_not_balloon: Vec<SkippedNotBalloon>,
}

/// One block the balloon router took out of cleaning, with the two coverages that decided it
/// (kept so a narrow margin stays diagnosable).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkippedNotBalloon {
    /// Box in ORIGINAL image coordinates, like [`RemovedBox::rect`] (§2.7; `rect.scale(1.0 /
    /// page.scale)`, §9.3 step 7). For a split strip: segment-local, as `OcrAnalytic.removed`.
    pub rect: Rect,
    /// Max `text_bubble` coverage.
    pub tb: f64,
    /// Max `text_free` coverage.
    pub tf: f64,
}

/// detect-kind (ratification pending) -- one row of the `clean --report` CSV: a reported box in
/// ORIGINAL image coordinates of the user's input, its OCR text (empty when the report's read
/// failed), and its kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportRow {
    pub rect: Rect,
    pub text: String,
    pub kind: BlockKind,
}

/// detect-kind (ratification pending) -- every report row of one input page, in row order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageReport {
    /// The user's input file; the CSV writes its file name only.
    pub original: PathBuf,
    pub rows: Vec<ReportRow>,
}
