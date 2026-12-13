//! §16.59 (pending ratification) -- the opt-in balloon router's pure parts.
//!
//! A second detector (`balloon-text-router`, `ogkalu/comic-text-and-bubble-detector`) labels
//! regions of the page as `bubble` (0), `text_bubble` (1) or `text_free` (2). With
//! `[text_detector] balloon_router = "lenient"` a detected block is dropped from cleaning iff it
//! sits in free text rather than in a balloon. The rule is fixed by the maintainer as measured
//! (docs/WORKSTATE.md entry (11)), not a design choice of this module:
//!
//! * `tb` = max over `text_bubble` detections with score `>= 0.5` of
//!   `area(block ∩ det) / area(block)`;
//! * `tf` = the same over `text_free` detections with score `>= 0.3`;
//! * the block is dropped iff `tf >= 0.5` and `tf > tb`. No detection keeps it ("never drop on
//!   absence"); `bubble` takes no part.
//!
//! Everything here is pure and needs no ONNX Runtime: the session (task T3) feeds
//! [`router_input`] to the model and hands its three outputs to [`decode_router_outputs`]; the
//! pipeline (task T4) calls [`route_blocks`]. Model I/O, measured on the pinned file: inputs
//! `images` f32 `[N,3,H,W]` and `orig_target_sizes` i64 `[N,2]` (`[W, H]`); outputs `labels` i64
//! `[N,Q]`, `boxes` f32 `[N,Q,4]` (xyxy, in the pixels of `orig_target_sizes`), `scores` f32
//! `[N,Q]`.
//!
//! Arithmetic pinned to the validation emulation (`rt/route.py`): overlaps in `f64` from the
//! block's `i32` corners (exclusive `x2`/`y2`, §16.6 item 5) and the detection's `f32` corners
//! widened to `f64`, each axis clamped at 0 separately; a zero-area block has overlap 0. Score
//! gates compare in the model's `f32`, inclusive (equivalent to the emulation's `float(score) >=
//! 0.3` on every `f32` score, because `0.3_f32` rounds up from 0.3 and its predecessor is below).

use crate::onnx::{resize_bilinear_rgb, to_nchw};
use image::RgbImage;
use pc_core::{BlockClassification, BlockKind, DetectedBlock, Rect, StageError};

/// The model's square input side. The page is stretched to it (no letterbox).
pub const ROUTER_INPUT_SIZE: u32 = 640;
/// `text_bubble` detections count into `tb` from this score, inclusive.
pub const TEXT_BUBBLE_MIN_SCORE: f32 = 0.5;
/// `text_free` detections count into `tf` from this score, inclusive.
pub const TEXT_FREE_MIN_SCORE: f32 = 0.3;
/// A block is dropped only when `tf` reaches this coverage (inclusive) and exceeds `tb`.
pub const DROP_MIN_OVERLAP: f64 = 0.5;

/// The model's three classes (`config.json` `id2label`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BalloonClass {
    /// Label 0: a balloon outline. Takes no part in the rule.
    Bubble,
    /// Label 1: text inside a balloon. Feeds `tb`.
    TextBubble,
    /// Label 2: text outside any balloon. Feeds `tf`.
    TextFree,
}

impl BalloonClass {
    /// The class of a raw model label; `None` for any label the pinned model cannot produce.
    pub fn from_label(label: i64) -> Option<Self> {
        match label {
            0 => Some(Self::Bubble),
            1 => Some(Self::TextBubble),
            2 => Some(Self::TextFree),
            _ => None,
        }
    }
}

/// One detection of the router model, in the pixel coordinates of the image it was given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BalloonDetection {
    pub class: BalloonClass,
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub score: f32,
}

/// The two coverages the lenient rule compares for one block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RouteScores {
    /// Max `text_bubble` coverage (score `>= 0.5`), `0.0` when none.
    pub tb: f64,
    /// Max `text_free` coverage (score `>= 0.3`), `0.0` when none.
    pub tf: f64,
}

impl RouteScores {
    /// The lenient rule: drop iff `tf >= 0.5` and `tf > tb`.
    pub fn drops_lenient(self) -> bool {
        self.tf >= DROP_MIN_OVERLAP && self.tf > self.tb
    }

    /// The block's kind (detect-kind, maintainer decision 2026-12-13): `FreeText` exactly when
    /// [`Self::drops_lenient`] holds, `Balloon` otherwise -- including a block no detection
    /// covers, which is cleaned as a balloon today.
    pub fn kind(self) -> BlockKind {
        if self.drops_lenient() {
            BlockKind::FreeText
        } else {
            BlockKind::Balloon
        }
    }
}

/// A block the router took out of cleaning, unchanged, with the scores that decided it (so it
/// can be reported, and a narrow margin stays diagnosable).
#[derive(Debug, Clone, PartialEq)]
pub struct SkippedBlock {
    pub block: DetectedBlock,
    pub tb: f64,
    pub tf: f64,
}

/// The routed split of one page's blocks. Both lists keep the input order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RoutedBlocks {
    pub kept: Vec<DetectedBlock>,
    pub skipped_not_balloon: Vec<SkippedBlock>,
}

/// The model's two inputs for one image.
#[derive(Debug, Clone, PartialEq)]
pub struct RouterInput {
    /// `images`, `[1, 3, 640, 640]` planar RGB, each value `/ 255`, no mean or std.
    pub images: Vec<f32>,
    /// `orig_target_sizes`, `[[W, H]]` of the image given to [`router_input`].
    pub orig_target_size: [i64; 2],
}

/// The router model seam (§1 rule 4: every model-shaped dependency behind a trait).
///
/// Per image by construction (cookbook rule 4): it takes the image, so an `Err` here is a
/// per-image failure; run-fatal conditions (missing model, bad session) are refused when the
/// implementation is built, never per call.
pub trait BalloonRouter: Send + Sync {
    /// The model's detections in `image`'s own pixel coordinates, unfiltered by score.
    fn detect_balloons(&self, image: &RgbImage) -> Result<Vec<BalloonDetection>, StageError>;
}

/// `area(block ∩ det) / area(block)` in `f64`; `0.0` for a zero-area (or inverted) block.
pub fn overlap_fraction(block: Rect, det: &BalloonDetection) -> f64 {
    let (bx1, by1, bx2, by2) = (
        f64::from(block.x1),
        f64::from(block.y1),
        f64::from(block.x2),
        f64::from(block.y2),
    );
    let area = (bx2 - bx1) * (by2 - by1);
    if bx2 <= bx1 || by2 <= by1 || area <= 0.0 {
        return 0.0;
    }
    let ix = (bx2.min(f64::from(det.x2)) - bx1.max(f64::from(det.x1))).max(0.0);
    let iy = (by2.min(f64::from(det.y2)) - by1.max(f64::from(det.y1))).max(0.0);
    ix * iy / area
}

/// `tb` and `tf` of one block against every detection of its page.
pub fn route_scores(block: Rect, detections: &[BalloonDetection]) -> RouteScores {
    let mut scores = RouteScores { tb: 0.0, tf: 0.0 };
    for det in detections {
        let slot = match det.class {
            BalloonClass::TextBubble if det.score >= TEXT_BUBBLE_MIN_SCORE => &mut scores.tb,
            BalloonClass::TextFree if det.score >= TEXT_FREE_MIN_SCORE => &mut scores.tf,
            _ => continue,
        };
        let overlap = overlap_fraction(block, det);
        if overlap > *slot {
            *slot = overlap;
        }
    }
    scores
}

/// Apply the lenient rule to one page's blocks. Order-preserving; blocks are moved, never
/// rebuilt.
pub fn route_blocks(blocks: Vec<DetectedBlock>, detections: &[BalloonDetection]) -> RoutedBlocks {
    let mut routed = RoutedBlocks::default();
    for block in blocks {
        let scores = route_scores(block.rect, detections);
        if scores.drops_lenient() {
            routed.skipped_not_balloon.push(SkippedBlock {
                block,
                tb: scores.tb,
                tf: scores.tf,
            });
        } else {
            routed.kept.push(block);
        }
    }
    routed
}

/// Classify every block of one page against the router's detections, in place: each block gets
/// `Some(BlockClassification)` with its [`RouteScores::kind`] and both coverages. Order, rects
/// and every other field are untouched.
pub fn classify_blocks(blocks: &mut [DetectedBlock], detections: &[BalloonDetection]) {
    for block in blocks {
        let scores = route_scores(block.rect, detections);
        block.classification = Some(BlockClassification {
            kind: scores.kind(),
            tb: scores.tb,
            tf: scores.tf,
        });
    }
}

/// The lenient policy over already-classified blocks: reads the recorded `kind` (never
/// re-derives it from the stored `tb`/`tf`). `FreeText` goes to `skipped_not_balloon` with the
/// stored scores, everything else is kept; both lists keep the input order.
///
/// A block without a classification reaching here is a pipeline bug: refused with
/// [`StageError::InvalidInput`], never silently kept or dropped.
pub fn route_classified(blocks: Vec<DetectedBlock>) -> Result<RoutedBlocks, StageError> {
    let mut routed = RoutedBlocks::default();
    for block in blocks {
        let Some(classification) = block.classification else {
            return Err(StageError::InvalidInput(format!(
                "block {:?} reached the balloon router policy without a classification",
                block.rect
            )));
        };
        match classification.kind {
            BlockKind::FreeText => routed.skipped_not_balloon.push(SkippedBlock {
                block,
                tb: classification.tb,
                tf: classification.tf,
            }),
            BlockKind::Balloon => routed.kept.push(block),
        }
    }
    Ok(routed)
}

/// The model's inputs for `image`: stretched to 640x640 with the repo's pinned
/// cv2-`INTER_LINEAR` twin ([`resize_bilinear_rgb`], half-pixel centres), planar RGB `/ 255`,
/// and `[W, H]` of `image` itself, so the decoded boxes are in `image`'s coordinates.
pub fn router_input(image: &RgbImage) -> RouterInput {
    let resized = resize_bilinear_rgb(image, ROUTER_INPUT_SIZE, ROUTER_INPUT_SIZE);
    RouterInput {
        images: to_nchw(&resized),
        orig_target_size: [i64::from(image.width()), i64::from(image.height())],
    }
}

/// Decode the model's flattened `labels` `[Q]`, `boxes` `[Q*4]` (xyxy) and `scores` `[Q]` of one
/// image, in query order, with no score filter (the gates belong to the rule).
///
/// Output the pinned model cannot produce is a per-image [`StageError::Inference`], never a
/// silent skip: lengths that disagree, a label outside `0..=2`, a non-finite box or score.
pub fn decode_router_outputs(
    labels: &[i64],
    boxes: &[f32],
    scores: &[f32],
) -> Result<Vec<BalloonDetection>, StageError> {
    let queries = labels.len();
    if scores.len() != queries || boxes.len() != queries * 4 {
        return Err(StageError::Inference(format!(
            "balloon router output lengths disagree: {queries} labels, {} scores, {} box values (expected {} scores and {} box values)",
            scores.len(),
            boxes.len(),
            queries,
            queries * 4
        )));
    }
    labels
        .iter()
        .zip(scores)
        .zip(boxes.chunks_exact(4))
        .enumerate()
        .map(|(query, ((&label, &score), coords))| {
            let class = BalloonClass::from_label(label).ok_or_else(|| {
                StageError::Inference(format!(
                    "balloon router query {query} has label {label}; the model's labels are 0 (bubble), 1 (text_bubble), 2 (text_free)"
                ))
            })?;
            if !score.is_finite() || coords.iter().any(|value| !value.is_finite()) {
                return Err(StageError::Inference(format!(
                    "balloon router query {query} has a non-finite value: box {coords:?}, score {score}"
                )));
            }
            Ok(BalloonDetection {
                class,
                x1: coords[0],
                y1: coords[1],
                x2: coords[2],
                y2: coords[3],
                score,
            })
        })
        .collect()
}

#[cfg(any(test, feature = "testkit"))]
pub use mock::MockBalloonRouter;

#[cfg(any(test, feature = "testkit"))]
mod mock {
    use super::{BalloonDetection, BalloonRouter};
    use image::RgbImage;
    use pc_core::StageError;
    use std::sync::Mutex;

    /// Test double for [`BalloonRouter`] (test-only, `testkit` feature): returns a fixed script
    /// for every image, or fails every call with a per-image [`StageError::Inference`]; records
    /// the size of each image it was given, in call order.
    #[derive(Debug, Default)]
    pub struct MockBalloonRouter {
        script: Vec<BalloonDetection>,
        failing: bool,
        seen: Mutex<Vec<(u32, u32)>>,
    }

    impl MockBalloonRouter {
        /// Returns `script` for every image.
        pub fn new(script: Vec<BalloonDetection>) -> Self {
            Self {
                script,
                ..Self::default()
            }
        }

        /// Fails every call with `StageError::Inference`.
        pub fn failing() -> Self {
            Self {
                failing: true,
                ..Self::default()
            }
        }

        /// Number of `detect_balloons` calls so far.
        pub fn calls(&self) -> usize {
            self.seen_sizes().len()
        }

        /// `(width, height)` of every image seen, in call order.
        pub fn seen_sizes(&self) -> Vec<(u32, u32)> {
            self.seen
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone()
        }
    }

    impl BalloonRouter for MockBalloonRouter {
        fn detect_balloons(&self, image: &RgbImage) -> Result<Vec<BalloonDetection>, StageError> {
            self.seen
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(image.dimensions());
            if self.failing {
                return Err(StageError::Inference(
                    "MockBalloonRouter configured to fail".into(),
                ));
            }
            Ok(self.script.clone())
        }
    }
}
