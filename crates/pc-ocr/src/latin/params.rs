//! Frozen detector and line-crop constants (spec §16.57 item 1).
//!
//! The four detector settings are those of
//! `docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/order/heldout2_frozen_v01.json`,
//! word for word (`"scale": 2.0, "unclip": 1.5, "db_thresh": 0.3, "box_thresh": 0.6`); the other
//! values are literals of the reference `order/ocr_order.py` (the 960 px cap and the 16 px crop
//! padding of `detect()`, the area floor 8, the 4 px line padding and 6 px minimum side of O1, the
//! recogniser's input height 48 and minimum width 16).

/// DB post-processing parameters. Only [`FROZEN_DB_PARAMS`] is used by the engine; the struct
/// exists so the functions in [`super::db`] and [`super::geometry`] take their constants
/// explicitly rather than reading globals.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DbParams {
    /// Upscale factor of the padded crop before detection (capped by `max_side`).
    pub scale: f64,
    /// Cap on the longer side of the detector input, in pixels.
    pub max_side: f64,
    /// Binarisation threshold: a map value is foreground when `value > db_thresh` (in `f32`).
    pub db_thresh: f32,
    /// A contour is dropped when its filled-region score is `< box_thresh` (§16.57 item 7(d)).
    pub box_thresh: f32,
    /// Bounding-rectangle growth ratio (§16.57 item 6).
    pub unclip: f64,
    /// A contour is dropped when its shoelace area is `< min_area` (so exactly 8 is kept).
    pub min_area: f64,
    /// The padding, in crop pixels, added on every side of the box crop before detection; it is
    /// subtracted when a line box is mapped back to crop coordinates.
    pub pad: u32,
}

/// The frozen experiment values (§16.57 item 1).
pub const FROZEN_DB_PARAMS: DbParams = DbParams {
    scale: 2.0,
    max_side: 960.0,
    db_thresh: 0.3,
    box_thresh: 0.6,
    unclip: 1.5,
    min_area: 8.0,
    pad: 16,
};

/// Padding added on every side of a line box before it is cropped for recognition.
pub const LINE_PAD: u32 = 4;
/// A padded line crop is dropped when either side is under this many pixels.
pub const MIN_LINE_SIDE: u32 = 6;
/// Recogniser input height (§16.57 item 1).
pub const REC_HEIGHT: u32 = 48;
/// Recogniser minimum input width.
pub const REC_MIN_WIDTH: u32 = 16;
