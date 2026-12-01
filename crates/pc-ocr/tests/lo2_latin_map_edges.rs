//! Regions touching the left or right edge of the detector map (spec §16.57 items 1 and 6).
//!
//! ADDITIVE to the frozen `lo2_latin_lines.rs`, written by the LO-1/LO-2 implementer (not part of
//! the 2026-12-01 freeze), because the implementation adds a step the frozen tests do not reach:
//! the binary image handed to `imageproc::contours::find_contours` carries a one-pixel background
//! frame. `imageproc` 0.25.1 starts a border only at a pixel whose IN-IMAGE left or right
//! neighbour is background, so without the frame a region is missed entirely only when every row
//! it occupies is foreground across the whole map width (a region with a full-width part and an
//! interior hole loses its outer border); OpenCV, the oracle of §16.57 item 1, treats the outside
//! of the image as background and finds it. The frozen tests and the 1049-map differential
//! contain no such region. Each fixture below is full-width on every row it occupies.
//!
//! Every expected box is a literal printed (and asserted) by `oracle/edges_lo2.py`, which runs the
//! OpenCV reference `oracle/ref.py` (Python 3.13.18, opencv-python-headless 5.1.0.95, numpy
//! 2.5.5); nothing is derived from the code under test (cookbook rule 7). Geometry as in
//! `lo2_latin_lines.rs`: the 96x64 map is the padded crop, crop 64x32.

use pc_ocr::latin::db::{line_boxes, ProbMap};
use pc_ocr::latin::geometry::LineBox;
use pc_ocr::latin::order::order_o1;
use pc_ocr::latin::params::FROZEN_DB_PARAMS;

const W: usize = 96;
const H: usize = 64;

fn b(x0: i64, y0: i64, x1: i64, y1: i64) -> LineBox {
    LineBox { x0, y0, x1, y1 }
}

/// A 96x64 map: `value` on rows `y0..y1` x columns `x0..x1` for each `(y0, y1, x0, x1, value)`, in
/// order (later rectangles overwrite earlier ones, like the numpy slices of the producer).
fn boxes(rects: &[(usize, usize, usize, usize, f32)]) -> Vec<LineBox> {
    let mut data = vec![0.0_f32; W * H];
    for &(y0, y1, x0, x1, value) in rects {
        for y in y0..y1 {
            data[y * W + x0..y * W + x1].fill(value);
        }
    }
    let map = ProbMap {
        width: W,
        height: H,
        data: &data,
    };
    order_o1(line_boxes(&map, 96, 64, 64, 32, &FROZEN_DB_PARAMS).unwrap())
}

#[test]
// A band of 0.9 across the whole map width is one line (OpenCV: one outer contour, area 665,
// kept). Without the background frame `find_contours` traces nothing and this returns no box.
fn a_region_spanning_the_full_map_width_is_still_a_line() {
    assert_eq!(boxes(&[(20, 28, 0, 96, 0.9)]), vec![b(0, 0, 64, 17)]);
}

#[test]
// A full-width ring: OpenCV keeps the outer border and drops its hole by score. Without the frame
// only the hole border is traced, it is dropped by score, and the line is lost.
fn a_full_width_ring_keeps_its_outer_border() {
    assert_eq!(
        boxes(&[(10, 40, 0, 96, 0.9), (15, 35, 30, 60, 0.0)]),
        vec![b(0, 0, 64, 32)]
    );
}

#[test]
// Every pixel above the threshold: one contour around the whole map, kept.
fn a_map_that_is_foreground_everywhere_is_one_line() {
    assert_eq!(boxes(&[(0, 64, 0, 96, 0.9)]), vec![b(0, 0, 64, 32)]);
}

#[test]
// Regions touching only one side were already traced without the frame (from the side with an
// in-image background neighbour); pinned so the frame's one-pixel coordinate shift is checked on
// both edges.
fn regions_touching_one_side_keep_their_reference_boxes() {
    assert_eq!(boxes(&[(20, 28, 0, 50, 0.9)]), vec![b(0, 0, 39, 17)]);
    assert_eq!(boxes(&[(20, 28, 40, 96, 0.9)]), vec![b(18, 0, 64, 17)]);
}
