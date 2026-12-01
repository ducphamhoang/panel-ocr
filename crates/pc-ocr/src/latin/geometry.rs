//! Detector and recogniser input sizes, and line-crop geometry (spec §16.57 items 1 and 7(a)).

use super::params::{DbParams, LINE_PAD, MIN_LINE_SIDE, REC_HEIGHT, REC_MIN_WIDTH};

/// A line box in crop coordinates, half-open: columns `x0..x1`, rows `y0..y1`.
///
/// The far edges can be negative or the box empty when a contour lies in the detector padding
/// (see [`super::db::line_boxes`]); [`line_crop_rect`] turns such a box into no crop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LineBox {
    pub x0: i64,
    pub y0: i64,
    pub x1: i64,
    pub y1: i64,
}

/// Python's `round` on a non-negative float: ties to even.
fn round_half_even(v: f64) -> f64 {
    v.round_ties_even()
}

/// Detector input size `(width, height)` for a padded crop of `padded_w x padded_h`.
///
/// Reference `detect()`: `sc = min(2.0, 960 / max(h, w))`,
/// `nh = max(32, int(round(h * sc / 32)) * 32)` and likewise `nw`, where Python's `round` is
/// ties-to-even. The `as u32` casts saturate.
pub fn det_input_size(padded_w: u32, padded_h: u32, p: &DbParams) -> (u32, u32) {
    let (w, h) = (f64::from(padded_w), f64::from(padded_h));
    let sc = p.scale.min(p.max_side / w.max(h));
    let side = |v: f64| ((round_half_even(v * sc / 32.0) as u32).saturating_mul(32)).max(32);
    (side(w), side(h))
}

/// Recogniser input width for a line crop of `w x h`: `max(16, int(round(48 * w / h)))`
/// (ties-to-even). `h` is never zero for a crop that [`line_crop_rect`] returned (it is at least
/// [`MIN_LINE_SIDE`]); for `h == 0` the float cast saturates rather than panics.
pub fn rec_input_width(w: u32, h: u32) -> u32 {
    let width = round_half_even(f64::from(REC_HEIGHT) * f64::from(w) / f64::from(h)) as u32;
    width.max(REC_MIN_WIDTH)
}

/// The line crop `(x, y, width, height)` inside a `crop_w x crop_h` box crop, or `None`.
///
/// §16.57 item 7(a): the crop is `[max(0, x0-4), min(W, x1+4)) x [max(0, y0-4), min(H, y1+4))`
/// and is kept only when both sides are at least 6 px. A far edge that is not positive after the
/// padding gives a non-positive side and so no crop: the measured script's numpy slice would
/// instead wrap a negative end index around from the far edge, which the port does not do.
pub fn line_crop_rect(b: &LineBox, crop_w: u32, crop_h: u32) -> Option<(u32, u32, u32, u32)> {
    let pad = i64::from(LINE_PAD);
    let x0 = (b.x0 - pad).max(0);
    let y0 = (b.y0 - pad).max(0);
    let x1 = (b.x1 + pad).min(i64::from(crop_w));
    let y1 = (b.y1 + pad).min(i64::from(crop_h));
    let (w, h) = (x1 - x0, y1 - y0);
    let min_side = i64::from(MIN_LINE_SIDE);
    // x0, y0 >= 0 and w, h are bounded by crop_w, crop_h here, so the casts are lossless.
    (w >= min_side && h >= min_side).then_some((x0 as u32, y0 as u32, w as u32, h as u32))
}
