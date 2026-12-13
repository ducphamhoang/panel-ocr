//! spec §2.4 (`PageDataRaw`, detector output / `#raw.json`)
//! and §2.5 (`PageData`, preprocessor output / `#clean.json`).

use crate::{error::StageError, geometry::Rect, image_handle::ImageHandle, language::Language};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// `PartialEq` (added 2026-07-28, spec §16.7) exists so determinism/stage-conformance tests
/// can compare two `PageDataRaw` values structurally without serializing them — a memory-mode
/// page holds path-less `ImageHandle`s, which `ImageHandle::Serialize` deliberately rejects
/// (§2.3). `ImageHandle`'s own `PartialEq` compares `path` only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PageDataRaw {
    pub schema_version: u32,
    pub original_path: PathBuf,
    pub base_image: ImageHandle,
    pub raw_mask: ImageHandle,
    /// §2.4: `new_height / original_height`; exactly `1.0` when no resize happened.
    pub scale: f64,
    pub image_size: (u32, u32),
    pub blocks: Vec<DetectedBlock>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetectedBlock {
    pub rect: Rect,
    /// `None` == upstream "unknown".
    pub language: Option<Language>,
    /// YOLO objectness*class score, rounded to 3 dp (upstream parity, §8.3 step 4).
    pub confidence: f32,
    /// `mean(raw_mask within rect) / 255` — analytics/debug only.
    pub mask_coverage: f32,
    /// Balloon/free-text kind decided once by the balloon router (detect-kind, ratification
    /// pending). `None` on every run that does not classify; skipped when `None`, so such a
    /// run's `#raw.json` is byte-identical to one written before the field existed, and an
    /// older `#raw.json` (no key) still loads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classification: Option<BlockClassification>,
}

/// What a detected block is, for cleaning: exactly two values (maintainer decision,
/// 2026-12-13). `FreeText` exactly when the lenient router rule would drop the block
/// (`tf >= 0.5 && tf > tb`); everything else, including a block no router detection covers,
/// is `Balloon` (it is cleaned as one today). Serialised `balloon` / `free_text`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    Balloon,
    FreeText,
}

impl BlockKind {
    /// The one spelling used in `#raw.json` and in the report CSV.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Balloon => "balloon",
            Self::FreeText => "free_text",
        }
    }
}

/// A block's kind plus the two router coverages that decided it (kept for diagnostics).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BlockClassification {
    pub kind: BlockKind,
    /// Max `text_bubble` coverage of the block.
    pub tb: f64,
    /// Max `text_free` coverage of the block.
    pub tf: f64,
}

impl PageDataRaw {
    /// Every block rect lies within `image_size` (canvas-flush is legal: x1>=0, y1>=0,
    /// x2<=width, y2<=height).
    pub fn validate(&self) -> Result<(), StageError> {
        let rect_within = |rect: Rect| {
            rect.x1 >= 0
                && rect.y1 >= 0
                && i64::from(rect.x2) <= i64::from(self.image_size.0)
                && i64::from(rect.y2) <= i64::from(self.image_size.1)
        };

        if self.blocks.iter().any(|block| !rect_within(block.rect)) {
            return Err(StageError::InvalidInput(
                "detected block rect lies outside image_size".into(),
            ));
        }

        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageData {
    pub schema_version: u32,
    pub original_path: PathBuf,
    pub base_image: ImageHandle,
    pub raw_mask: ImageHandle,
    pub scale: f64,
    pub image_size: (u32, u32),
    pub page_language: Option<Language>,
    /// Tight boxes, reading-order sorted.
    pub text_boxes: Vec<TextBox>,
    /// One per tight box, padded a lot. Rasterised into the "box mask".
    pub extended_boxes: Vec<Rect>,
    /// Overlapping extended boxes merged, each paired with its grown reference box.
    pub masking_regions: Vec<MaskingRegion>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextBox {
    pub rect: Rect,
    pub language: Option<Language>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaskingRegion {
    /// upstream `merged_extended_boxes[i]`
    pub masking: Rect,
    /// upstream `reference_boxes[i]` — `masking` padded by `box_reference_padding`.
    pub reference: Rect,
}

impl PageData {
    /// spec §2.5 invariants, in callable form (§2.5: "assert in debug, test explicitly"):
    ///   1. `extended_boxes.len() == text_boxes.len()`
    ///   2. every `MaskingRegion.reference` contains its `masking` (`Rect::contains_rect`)
    ///   3. all rects (text_boxes, extended_boxes, and both rects of every
    ///      masking_region) lie within `image_size`, canvas-flush being legal
    ///
    /// Returns `StageError::InvalidInput` naming the violated invariant.
    pub fn validate(&self) -> Result<(), StageError> {
        let rect_within = |rect: Rect| {
            rect.x1 >= 0
                && rect.y1 >= 0
                && i64::from(rect.x2) <= i64::from(self.image_size.0)
                && i64::from(rect.y2) <= i64::from(self.image_size.1)
        };

        if self.extended_boxes.len() != self.text_boxes.len() {
            return Err(StageError::InvalidInput(
                "extended_boxes.len() must equal text_boxes.len()".into(),
            ));
        }

        if self
            .masking_regions
            .iter()
            .any(|region| !region.reference.contains_rect(&region.masking))
        {
            return Err(StageError::InvalidInput(
                "every masking region reference must contain its masking rect".into(),
            ));
        }

        let text_boxes_within = self
            .text_boxes
            .iter()
            .all(|text_box| rect_within(text_box.rect));
        let extended_boxes_within = self.extended_boxes.iter().all(|rect| rect_within(*rect));
        let masking_regions_within = self
            .masking_regions
            .iter()
            .all(|region| rect_within(region.masking) && rect_within(region.reference));

        if !text_boxes_within || !extended_boxes_within || !masking_regions_within {
            return Err(StageError::InvalidInput(
                "all page rects must lie within image_size".into(),
            ));
        }

        Ok(())
    }
}
