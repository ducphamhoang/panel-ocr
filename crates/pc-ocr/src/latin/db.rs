//! DB post-processing of the detector's probability map into axis-aligned line boxes (spec
//! §16.57 items 1, 3, 6 and 7(d)).
//!
//! Reference `detect()` of `order/ocr_order.py`, axis-aligned branch, per contour of
//! `cv2.findContours(pm > 0.3, RETR_LIST, CHAIN_APPROX_SIMPLE)`:
//!
//! 1. drop it when `cv2.contourArea(c) < 8`;
//! 2. take `x, y, bw, bh = cv2.boundingRect(c)`;
//! 3. drop it when the mean of the map over the FILLED contour (`drawContours(..., -1)`, holes
//!    included) is `< 0.6` -- in the port, the `f64` mean cast to `f32` (§16.57 item 7(d));
//! 4. grow the rectangle by `d = bw*bh*unclip / (2*(bw+bh))` on every side (§16.57 item 6 --
//!    no polygon offsetting), scale it to padded-crop pixels, subtract the 16 px padding, clamp
//!    the near edges at 0 and the far edges at the crop size, and truncate with Python `int()`
//!    (toward zero).
//!
//! Contour tracing is `imageproc::contours::find_contours` (§16.57 item 6, Fable tie-break), the
//! tracer whose kept-box multiset equals OpenCV's on 1049 of 1049 real maps. Each contour is used
//! through its full border chain only: the shoelace area over the chain, the bounding rectangle of
//! the chain points, and an inside-or-on fill of the chain polygon. `RETR_LIST` semantics: every
//! border, outer or hole, is scored like any other, so **no decision reads
//! `Contour::border_type`**: the label never matters under that rule. (`imageproc` 0.25.1 also
//! labels an outer border that it starts at column 0 as `Hole`; the background frame below removes
//! that situation, but the rule does not depend on it.)

use super::{geometry::LineBox, params::DbParams};
use imageproc::contours::find_contours;
use imageproc::point::Point;
use pc_core::StageError;

/// A row-major detector probability map, `width x height` `f32` values.
pub struct ProbMap<'a> {
    pub width: usize,
    pub height: usize,
    pub data: &'a [f32],
}

/// The kept line boxes of `map`, in crop coordinates, in the tracer's order (callers order them
/// with [`super::order::order_o1`], whose total order makes the result independent of it).
///
/// `padded_w x padded_h` is the padded crop the map was computed from (so the map-to-crop scale is
/// `padded_w / map.width`, `padded_h / map.height`) and `crop_w x crop_h` the unpadded box crop the
/// far edges are clamped to.
///
/// Errors, all `StageError::Inference` and per box (§16.57 item 3): an empty map, a buffer whose
/// length is not `width * height`, and a non-finite value anywhere in the map. Zero kept contours
/// is not an error.
pub fn line_boxes(
    map: &ProbMap<'_>,
    padded_w: u32,
    padded_h: u32,
    crop_w: u32,
    crop_h: u32,
    p: &DbParams,
) -> Result<Vec<LineBox>, StageError> {
    let (w, h) = (map.width, map.height);
    if w == 0 || h == 0 {
        return Err(StageError::Inference(format!(
            "Latin detector map is empty ({w}x{h})"
        )));
    }
    if w.checked_mul(h) != Some(map.data.len()) {
        return Err(StageError::Inference(format!(
            "Latin detector map has {} values, expected {w}x{h}",
            map.data.len()
        )));
    }
    if let Some(position) = map.data.iter().position(|v| !v.is_finite()) {
        return Err(StageError::Inference(format!(
            "Latin detector map has a non-finite value ({}) at index {position}",
            map.data[position]
        )));
    }
    // The binary image carries a one-pixel background frame. `find_contours` only starts a border
    // at a pixel whose in-image left or right neighbour is background, so without the frame a
    // region is missed entirely only when every row it occupies is foreground across the whole
    // map width (a region with a full-width part and an interior hole loses its outer border);
    // OpenCV treats the outside as background. The frame changes no coordinate: points are
    // shifted back by one below.
    let (Ok(fw), Ok(fh)) = (u32::try_from(w + 2), u32::try_from(h + 2)) else {
        return Err(StageError::Inference(format!(
            "Latin detector map is too large ({w}x{h})"
        )));
    };
    let mut binary = image::GrayImage::new(fw, fh);
    for (row, values) in map.data.chunks_exact(w).enumerate() {
        for (col, &v) in values.iter().enumerate() {
            // Strict, and in f32: 0.3_f32 itself is background (reference `pm > 0.3` on f32).
            if v > p.db_thresh {
                binary.put_pixel(col as u32 + 1, row as u32 + 1, image::Luma([1]));
            }
        }
    }

    let fx = f64::from(padded_w) / w as f64;
    let fy = f64::from(padded_h) / h as f64;
    let pad = f64::from(p.pad);
    let mut kept = Vec::new();
    for contour in find_contours::<i64>(&binary) {
        let chain: Vec<(i64, i64)> = contour
            .points
            .iter()
            .map(|q: &Point<i64>| (q.x - 1, q.y - 1))
            .collect();
        if shoelace_area(&chain) < p.min_area {
            continue;
        }
        let x = chain.iter().map(|q| q.0).min().expect("chain is non-empty");
        let y = chain.iter().map(|q| q.1).min().expect("chain is non-empty");
        let bw = chain.iter().map(|q| q.0).max().expect("chain is non-empty") - x + 1;
        let bh = chain.iter().map(|q| q.1).max().expect("chain is non-empty") - y + 1;

        let (sum, count) = filled_sum(&chain, map, x, y, bw, bh);
        // §16.57 item 7(d): f64 mean cast to f32, dropped when below 0.6_f32. `count` is at least
        // the number of distinct chain points, so it is never zero.
        if ((sum / count as f64) as f32) < p.box_thresh {
            continue;
        }

        let (bwf, bhf) = (bw as f64, bh as f64);
        let d = bwf * bhf * p.unclip / (2.0 * (bwf + bhf));
        // `as i64` truncates toward zero like Python `int()`, after the clamp.
        kept.push(LineBox {
            x0: ((x as f64 - d) * fx - pad).max(0.0) as i64,
            y0: ((y as f64 - d) * fy - pad).max(0.0) as i64,
            x1: ((x as f64 + bwf + d) * fx - pad).min(f64::from(crop_w)) as i64,
            y1: ((y as f64 + bhf + d) * fy - pad).min(f64::from(crop_h)) as i64,
        });
    }
    Ok(kept)
}

/// Shoelace area of the closed polygon through every chain point (the full border chain, not a
/// simplified one: removing collinear points does not change the area, so this equals
/// `cv2.contourArea` of OpenCV's `CHAIN_APPROX_SIMPLE` contour).
fn shoelace_area(chain: &[(i64, i64)]) -> f64 {
    if chain.len() < 3 {
        return 0.0;
    }
    let twice: i64 = chain
        .iter()
        .zip(chain.iter().cycle().skip(1))
        .map(|(&(x0, y0), &(x1, y1))| x0 * y1 - x1 * y0)
        .sum();
    twice.abs() as f64 / 2.0
}

/// Visit every pixel inside or on the chain polygon within its bounding rectangle
/// `x..x+bw, y..y+bh` -- the pixels of the reference's `drawContours(..., -1, 1, -1)` mask, holes
/// included (§16.57 item 6) -- in raster order.
///
/// "On": every chain point. Consecutive chain points are 8-neighbours, so a pixel on a polygon
/// edge is a chain point. "Inside": an even-odd ray cast to the right with the half-open rule
/// `(ay > py) != (by > py)`, done one row at a time: the crossings of the row are computed once,
/// sorted, and a pixel is inside when an odd number of them lie strictly to its right. The unit
/// test below pins this against the per-pixel predicate of the scratch reference implementation.
fn for_each_filled_pixel(
    chain: &[(i64, i64)],
    x: i64,
    y: i64,
    bw: i64,
    bh: i64,
    mut visit: impl FnMut(i64, i64),
) {
    let mut on_rows: Vec<Vec<i64>> = vec![Vec::new(); bh as usize];
    for &(px, py) in chain {
        on_rows[(py - y) as usize].push(px);
    }
    let edges: Vec<((i64, i64), (i64, i64))> = chain
        .iter()
        .copied()
        .zip(chain.iter().copied().cycle().skip(1))
        .collect();
    let mut crossings: Vec<f64> = Vec::new();
    for (row, on) in on_rows.iter_mut().enumerate() {
        on.sort_unstable();
        let yy = y + row as i64;
        let py = yy as f64;
        crossings.clear();
        for &((ax, ay), (bx, by)) in &edges {
            let (axf, ayf, bxf, byf) = (ax as f64, ay as f64, bx as f64, by as f64);
            if (ayf > py) != (byf > py) {
                crossings.push((bxf - axf) * (py - ayf) / (byf - ayf) + axf);
            }
        }
        crossings.sort_unstable_by(f64::total_cmp);
        for xx in x..x + bw {
            let right_of = crossings.len() - crossings.partition_point(|&c| c <= xx as f64);
            if right_of % 2 == 1 || on.binary_search(&xx).is_ok() {
                visit(xx, yy);
            }
        }
    }
}

/// Sum (in `f64`) and count of the map values over [`for_each_filled_pixel`].
fn filled_sum(
    chain: &[(i64, i64)],
    map: &ProbMap<'_>,
    x: i64,
    y: i64,
    bw: i64,
    bh: i64,
) -> (f64, usize) {
    let (mut sum, mut count) = (0.0_f64, 0usize);
    for_each_filled_pixel(chain, x, y, bw, bh, |xx, yy| {
        sum += f64::from(map.data[yy as usize * map.width + xx as usize]);
        count += 1;
    });
    (sum, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reference implementation's per-pixel predicate, kept here only as an oracle for the
    /// row-wise fill: on a polygon edge, or inside by an even-odd ray cast to the right.
    fn inside_or_on(p: &[(i64, i64)], x: i64, y: i64) -> bool {
        let n = p.len();
        for i in 0..n {
            let (ax, ay) = p[i];
            let (bx, by) = p[(i + 1) % n];
            let cross = (bx - ax) * (y - ay) - (by - ay) * (x - ax);
            if cross == 0
                && x >= ax.min(bx)
                && x <= ax.max(bx)
                && y >= ay.min(by)
                && y <= ay.max(by)
            {
                return true;
            }
        }
        let (px, py) = (x as f64, y as f64);
        let mut inside = false;
        for i in 0..n {
            let (ax, ay) = (p[i].0 as f64, p[i].1 as f64);
            let (bx, by) = (p[(i + 1) % n].0 as f64, p[(i + 1) % n].1 as f64);
            if (ay > py) != (by > py) && px < (bx - ax) * (py - ay) / (by - ay) + ax {
                inside = !inside;
            }
        }
        inside
    }

    #[test]
    // The row-wise fill of `for_each_filled_pixel` visits exactly the pixel set the per-pixel
    // predicate selects, on every contour of pseudo-random binary maps (densities chosen to give
    // holes, nested borders and one-pixel bridges). Fails if the row-wise crossing count, the
    // on-chain rule or the half-open rule drifts from the predicate.
    fn the_row_wise_fill_visits_the_same_pixels_as_the_per_pixel_predicate() {
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut contours_checked = 0usize;
        for density in [30_u64, 45, 55, 70] {
            for _ in 0..20 {
                let (w, h) = (23_u32, 17_u32);
                let mut binary = image::GrayImage::new(w + 2, h + 2);
                for yy in 0..h {
                    for xx in 0..w {
                        state ^= state << 13;
                        state ^= state >> 7;
                        state ^= state << 17;
                        if state % 100 < density {
                            binary.put_pixel(xx + 1, yy + 1, image::Luma([1]));
                        }
                    }
                }
                for contour in find_contours::<i64>(&binary) {
                    let chain: Vec<(i64, i64)> =
                        contour.points.iter().map(|q| (q.x - 1, q.y - 1)).collect();
                    let x = chain.iter().map(|q| q.0).min().unwrap();
                    let y = chain.iter().map(|q| q.1).min().unwrap();
                    let bw = chain.iter().map(|q| q.0).max().unwrap() - x + 1;
                    let bh = chain.iter().map(|q| q.1).max().unwrap() - y + 1;
                    let mut want = Vec::new();
                    for yy in y..y + bh {
                        for xx in x..x + bw {
                            if inside_or_on(&chain, xx, yy) {
                                want.push((xx, yy));
                            }
                        }
                    }
                    let mut got = Vec::new();
                    for_each_filled_pixel(&chain, x, y, bw, bh, |xx, yy| got.push((xx, yy)));
                    assert_eq!(got, want, "chain {chain:?}");
                    contours_checked += 1;
                }
            }
        }
        // Anti-vacuity: the maps must actually produce contours to compare.
        assert!(contours_checked > 500, "{contours_checked} contours");
    }
}
