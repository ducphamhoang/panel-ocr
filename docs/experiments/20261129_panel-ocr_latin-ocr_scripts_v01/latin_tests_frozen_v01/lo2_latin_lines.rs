//! Task LO-2 -- DB line post-processing, the O1 reading order, the line join and line-crop
//! geometry for the Latin engine (spec §16.57 items 1, 3, 5, 6 and 7; experiment log §3 "Post",
//! §11-12 "O1").
//!
//! The REFERENCE is the code that produced the ratified numbers, not PaddleOCR's own
//! `DBPostProcess`: `docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/order/
//! ocr_order.py`, `detect()` (axis-aligned branch) and `run_variant(rgb, "O1")` (§16.57 item 1).
//! That code does NOT do polygon unclipping; it grows the contour's bounding rectangle by
//! `d = bw*bh*unclip / (2*(bw+bh))` (§16.57 item 6). The port follows the measured code, with
//! exactly the four differences ratified in §16.57 item 7, each pinned below:
//!   (a) no numpy wrap-around in line crops;  (b) trim / drop empty / join with one U+0020;
//!   (c) O1 is a TOTAL order on (centre_y, x0, y0, x1, y1);  (d) the box score is the f64 mean
//!   cast to f32, dropped when `< 0.6_f32`.
//!
//! Every expected box was produced by running that reference with (a)-(d) applied, factored to
//! take a probability map (`oracle/ref.py`, `oracle/cases_lo2.py`, `oracle/irregular_map.py`,
//! committed next to this file; Python 3.13.18, opencv-python-headless 5.1.0.95, numpy 2.5.5).
//! They are literals; nothing is derived from the Rust code under test (cookbook rule 7).
//!
//! No test depends on the ORDER in which a contour tracer reports contours (§16.57 item 6:
//! `imageproc`'s order differs from OpenCV's on 887 of 1049 real maps): every map-level assertion
//! goes through `order_o1`, whose total order makes the result a function of the kept-box
//! multiset alone.
//!
//! FROZEN once committed (CLAUDE.md step 2).

use pc_core::StageError;
use pc_ocr::latin::db::{line_boxes, ProbMap};
use pc_ocr::latin::geometry::{det_input_size, line_crop_rect, rec_input_width, LineBox};
use pc_ocr::latin::order::{join_lines, order_o1};
use pc_ocr::latin::params::{
    DbParams, FROZEN_DB_PARAMS, LINE_PAD, MIN_LINE_SIDE, REC_HEIGHT, REC_MIN_WIDTH,
};
use sha2::{Digest, Sha256};

const P: DbParams = FROZEN_DB_PARAMS;

fn b(x0: i64, y0: i64, x1: i64, y1: i64) -> LineBox {
    LineBox { x0, y0, x1, y1 }
}

/// A `w x h` map of zeros with `value` written into rows `y0..y1`, columns `x0..x1` -- the same
/// half-open slices as the numpy producer (`pm[y0:y1, x0:x1] = value`).
struct Map {
    w: usize,
    h: usize,
    data: Vec<f32>,
}
impl Map {
    fn new(w: usize, h: usize) -> Self {
        Map {
            w,
            h,
            data: vec![0.0; w * h],
        }
    }
    fn fill(mut self, (y0, y1): (usize, usize), (x0, x1): (usize, usize), value: f32) -> Self {
        for y in y0..y1 {
            for x in x0..x1 {
                self.data[y * self.w + x] = value;
            }
        }
        self
    }
    fn set(mut self, (y, x): (usize, usize), value: f32) -> Self {
        self.data[y * self.w + x] = value;
        self
    }
    fn view(&self) -> ProbMap<'_> {
        ProbMap {
            width: self.w,
            height: self.h,
            data: &self.data,
        }
    }
}

/// The map IS the padded crop (fx = fy = 1): padded 96x64, crop 64x32.
fn boxes_96x64(map: &Map) -> Vec<LineBox> {
    order_o1(line_boxes(&map.view(), 96, 64, 64, 32, &P).unwrap())
}

// ------------------------------------------------------------- frozen parameters

#[test]
// Requirement (§16.57 item 1: the detector settings frozen in `order/heldout2_frozen_v01.json`
// word for word; log §9/§12): the constants are the frozen ones. Literals first (anti-vacuity),
// then the committed frozen file itself -- the artifact that carries the risk (cookbook rule
// 12) -- so editing either side alone fails.
fn the_db_constants_are_the_frozen_experiment_values() {
    assert_eq!(P.scale, 2.0);
    assert_eq!(P.max_side, 960.0);
    assert_eq!(P.db_thresh, 0.3_f32);
    assert_eq!(P.box_thresh, 0.6_f32);
    assert_eq!(P.unclip, 1.5);
    assert_eq!(P.min_area, 8.0);
    assert_eq!(P.pad, 16);
    assert_eq!(
        (LINE_PAD, MIN_LINE_SIDE, REC_HEIGHT, REC_MIN_WIDTH),
        (4, 6, 48, 16)
    );

    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/order/heldout2_frozen_v01.json"
    );
    let frozen: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).expect("frozen file is committed")).unwrap();
    let d = &frozen["detector"];
    assert_eq!(d["scale"].as_f64(), Some(P.scale));
    assert_eq!(d["unclip"].as_f64(), Some(P.unclip));
    assert_eq!(d["db_thresh"].as_f64().map(|v| v as f32), Some(P.db_thresh));
    assert_eq!(
        d["box_thresh"].as_f64().map(|v| v as f32),
        Some(P.box_thresh)
    );
}

// ------------------------------------------------------------- input sizes (Python round)

#[test]
// Requirement (reference: `nh = max(32, int(round(h*sc/32))*32)`, `sc = min(2.0, 960/max(h,w))`,
// Python `round` = ties-to-even). (232, 40) gives 14.5 and 2.5 -> 448 x 64; `f64::round` (ties
// away) gives 480 x 96 and fails. (5000, 32) pins the 960 cap and the `max(32, ..)` floor.
fn det_input_size_rounds_half_to_even_like_python() {
    assert_eq!(det_input_size(232, 40, &P), (448, 64));
    assert_eq!(det_input_size(64, 64, &P), (128, 128));
    assert_eq!(det_input_size(33, 33, &P), (64, 64));
    assert_eq!(det_input_size(5000, 32, &P), (960, 32));
    assert_eq!(det_input_size(1000, 200, &P), (960, 192));
    assert_eq!(det_input_size(136, 72, &P), (256, 128));
}

#[test]
// Requirement (reference: `nw = max(16, int(round(48*w/h)))`, ties-to-even). 40.5 -> 40 (ties
// away gives 41), 121.5 -> 122 (floor gives 121): one case per wrong rounding mode.
fn rec_input_width_rounds_half_to_even_and_floors_at_16() {
    assert_eq!(rec_input_width(27, 32), 40);
    assert_eq!(rec_input_width(81, 32), 122);
    assert_eq!(rec_input_width(5, 96), 16);
    assert_eq!(rec_input_width(100, 48), 100);
    assert_eq!(rec_input_width(300, 20), 720);
}

// ------------------------------------------------------------- DB post-processing

#[test]
// Requirement (reference post-processing end to end on the simplest map): contour, score,
// bounding-rect unclip by d = 160*1.5/56, map back (minus the 16 px pad), truncate, clamp.
fn a_solid_rectangle_becomes_one_unclipped_line_box() {
    let map = Map::new(96, 64).fill((20, 28), (30, 50), 0.9);
    assert_eq!(boxes_96x64(&map), vec![b(9, 0, 38, 16)]);
}

#[test]
// Requirement (box_thresh 0.6: `score < 0.6` drops): a region above db_thresh but scoring 0.5.
fn a_region_scoring_below_box_thresh_is_dropped() {
    let map = Map::new(96, 64).fill((20, 28), (30, 50), 0.5);
    assert_eq!(boxes_96x64(&map), vec![]);
}

#[test]
// Requirement (§16.57 item 7(d): the score is the f64 mean of the filled contour's f32 values,
// cast to f32, and the box is dropped when that is `< 0.6_f32`; the measured script used numpy's
// f32 pairwise mean instead). Two solid rectangles of 0.6_f32 (bits 0x3F19999A) whose last pixel
// in raster order is a few ulps lower; producer `oracle/cases_lo2.py`:
//   * 8x8, low pixel 0x3F19997F: f64 mean 0.59999999870, cast to f32 = exactly 0.6_f32 -> KEPT.
//     numpy's f32 pairwise mean (0.59999990), an f32 running sum (0.59999996), and the uncast f64
//     mean compared with 0.6 or with 0.6_f32 widened all DROP it, and so does `<=` / `>` at the
//     threshold, since the cast value equals it exactly.
//   * 8x4, low pixel 0x3F199989: f64 mean 0.59999999218, cast to f32 0.59999996 -> DROPPED.
//     numpy's f32 pairwise mean (0.60000002) and an f32 running sum (0.60000014) KEEP it.
fn the_box_score_is_the_f64_mean_cast_to_f32_compared_below_0_6() {
    let six = f32::from_bits(0x3F19_999A);
    assert_eq!(six, 0.6_f32);
    let kept = Map::new(96, 64)
        .fill((20, 28), (30, 38), six)
        .set((27, 37), f32::from_bits(0x3F19_997F));
    assert_eq!(
        boxes_96x64(&kept),
        vec![b(11, 1, 25, 15)],
        "cast mean == 0.6_f32 is kept"
    );
    let dropped = Map::new(96, 64)
        .fill((20, 24), (30, 38), six)
        .set((23, 37), f32::from_bits(0x3F19_9989));
    assert_eq!(
        boxes_96x64(&dropped),
        vec![],
        "cast mean 0.59999996 is dropped"
    );
}

#[test]
// Requirement (reference: `pm > 0.3` on an f32 map, so 0.3_f32 itself is background): the
// comparison is strict and in f32. A `>=`, or an f64 comparison (0.3_f32 widens to 0.30000001
// > 0.3), turns 0.3_f32 pixels on. Alone they would score 0.3 and be dropped either way, so the
// second map surrounds a 0.9 core with a 0.3_f32 halo: binarising the halo merges it into the
// core's contour, whose filled score falls to 0.514 (reference rule, cases_lo2.py) and the line
// disappears.
fn db_thresh_is_strict_and_compared_in_f32() {
    let at = Map::new(96, 64).fill((20, 28), (30, 50), 0.3_f32);
    assert_eq!(boxes_96x64(&at), vec![], "exactly 0.3_f32 is background");

    let halo = Map::new(96, 64)
        .fill((16, 32), (26, 54), 0.3_f32)
        .fill((20, 28), (30, 50), 0.9);
    assert_eq!(
        boxes_96x64(&halo),
        vec![b(9, 0, 38, 16)],
        "the halo stays background"
    );
}

#[test]
// Requirement (§16.57 item 6 / reference `cv2.contourArea(c) < 8` drops): the area is the
// shoelace area of the traced border (a 3x4 block has area 2*3 = 6, a 4x4 block 3*3 = 9), not
// the pixel count (12 and 16, both >= 8), and exactly 8 is kept (a 3x5 block, 2*4 = 8). A
// pixel-count implementation keeps the 3x4 block and fails; `<= 8` drops the 3x5 block and fails.
fn contour_area_is_the_border_polygon_area_and_8_is_kept() {
    let small = Map::new(96, 64).fill((20, 23), (30, 34), 0.99);
    assert_eq!(boxes_96x64(&small), vec![], "3x4 block: polygon area 6 < 8");
    let eight = Map::new(96, 64).fill((20, 23), (30, 35), 0.99);
    assert_eq!(
        boxes_96x64(&eight),
        vec![b(12, 2, 20, 8)],
        "3x5 block: area exactly 8"
    );
    let enough = Map::new(96, 64).fill((20, 24), (30, 34), 0.99);
    assert_eq!(
        boxes_96x64(&enough),
        vec![b(12, 2, 19, 9)],
        "4x4 block: area 9"
    );
}

#[test]
// Requirement (§16.57 item 6: "an inside-or-on fill" -- the reference scores the mean over the
// FILLED contour, `drawContours(..., -1)`, which includes enclosed holes): a 40x30 ring of 0.9
// around a 30x20 hole of 0.0 scores 0.45 and is dropped; its hole contour (RETR_LIST lists it)
// scores 0.129 and is dropped too. Averaging only the component's own pixels gives 0.9, keeps
// it, and fails.
fn the_score_covers_enclosed_holes_so_a_hollow_ring_is_dropped() {
    let ring = Map::new(96, 64)
        .fill((10, 40), (20, 60), 0.9)
        .fill((15, 35), (25, 55), 0.0);
    assert_eq!(boxes_96x64(&ring), vec![]);
}

#[test]
// Requirement (RETR_LIST lists hole contours, and each is scored like any other contour): a
// 40x30 block of 0.9 with a 3x3 hole of 0.25 yields TWO boxes: the block (score 0.895) and its
// hole contour (traced along the 0.9 pixels around the hole: area 14, filled score 0.621 >= 0.6,
// reference run). An implementation that skips hole borders returns only the block and fails.
fn a_hole_contour_is_scored_like_any_other_and_can_be_kept() {
    let map = Map::new(96, 64)
        .fill((10, 40), (20, 60), 0.9)
        .fill((24, 27), (39, 42), 0.25);
    assert_eq!(boxes_96x64(&map), vec![b(20, 5, 28, 13), b(0, 0, 56, 32)]);
}

#[test]
// Requirement (reference connectivity: OpenCV border following is 8-connected): two squares that
// touch only at a corner form ONE line box. A 4-connected tracer returns two boxes and fails.
fn diagonally_touching_regions_form_one_line() {
    let map = Map::new(96, 64)
        .fill((10, 20), (10, 20), 0.9)
        .fill((20, 30), (20, 30), 0.9);
    assert_eq!(boxes_96x64(&map), vec![b(0, 0, 21, 21)]);
}

#[test]
// Requirement (RETR_LIST lists every contour, including one nested inside another's hole): a
// hollow frame (dropped: low filled score) containing a solid line keeps the inner line.
// A tracer that only follows outermost borders (RETR_EXTERNAL semantics) loses it and fails.
fn a_line_nested_inside_a_hollow_frame_is_still_found() {
    let map = Map::new(96, 64)
        .fill((5, 55), (5, 90), 0.9)
        .fill((8, 52), (8, 87), 0.0)
        .fill((20, 30), (30, 60), 0.95);
    assert_eq!(boxes_96x64(&map), vec![b(8, 0, 49, 19)]);
}

#[test]
// Requirement (map-to-crop scaling fx = padded_w / map_w): a 448x64 map of a 232x40 padded crop
// (200x8 crop) -- the size `det_input_size(232, 40)` produces -- clamps x1 to the crop width.
fn boxes_are_scaled_back_from_the_resized_map_and_clamped() {
    let map = Map::new(448, 64).fill((20, 44), (40, 400), 0.8);
    let got = order_o1(line_boxes(&map.view(), 232, 40, 200, 8, &P).unwrap());
    assert_eq!(got, vec![b(0, 0, 199, 8)]);
}

#[test]
// Requirement (reference truncates with Python `int()`, i.e. toward zero, AFTER the clamp), pinned
// at the `line_boxes` interface only: a 10x4 region in the top-left padding has
// d = 40*1.5/28 = 2.142857, so its far edges map to x1 = int(-3.857) = -3 and
// y1 = int(-9.857) = -9; `floor` gives -4 and -10 and fails HERE. This does NOT reach the
// engine's text output: under §16.57 item 7(a) `line_crop_rect` yields no crop for either value
// (see the no-wrap test), so truncation versus floor is observable at this interface alone.
fn far_edges_in_the_padding_truncate_toward_zero() {
    let map = Map::new(96, 64).fill((0, 4), (0, 10), 0.9);
    assert_eq!(boxes_96x64(&map), vec![b(0, 0, -3, -9)]);
}

#[test]
// Requirement (§16.57 item 3: a decode buffer of the wrong size is a per-box error, never a
// panic): a map whose buffer does not match width*height is an `Inference` error.
fn a_map_of_the_wrong_length_is_an_inference_error() {
    let data = vec![0.0_f32; 10];
    let map = ProbMap {
        width: 4,
        height: 4,
        data: &data,
    };
    let got = line_boxes(&map, 96, 64, 64, 32, &P);
    assert!(
        matches!(got, Err(StageError::Inference(_))),
        "expected StageError::Inference, got {got:?}"
    );
}

#[test]
// Requirement (§16.57 item 3: "a non-finite value in the detector map" is a per-box `Inference`
// error): one NaN, +inf or -inf anywhere in an otherwise valid map -- here in the background,
// far from the one line -- fails the whole map. Without the check each case returns Ok with the
// line: NaN and -inf binarise to background, +inf to an isolated pixel dropped by area; a check
// limited to the pixels of kept contours misses all three.
fn a_non_finite_map_value_is_an_inference_error_even_outside_any_line() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let map = Map::new(96, 64)
            .fill((20, 28), (30, 50), 0.9)
            .set((5, 90), bad);
        let got = line_boxes(&map.view(), 96, 64, 64, 32, &P);
        assert!(
            matches!(got, Err(StageError::Inference(_))),
            "{bad}: expected StageError::Inference, got {got:?}"
        );
    }
}

// ------------------------------------------------------------- an irregular map (§16.57 item 5)

/// `level()` of `oracle/irregular_map.py`, rule for rule and in the same order. The map is
/// `IRREGULAR_LEVELS[irregular_level(x, y)]`; the sha256 below proves the two transcriptions agree.
const IRREGULAR_LEVELS: [f32; 10] = [0.0, 0.1, 0.25, 0.31, 0.45, 0.55, 0.65, 0.75, 0.85, 0.95];
const IRREGULAR_BARS: [(i64, i64, i64, i64); 4] = [
    (30, 20, 120, 4),
    (52, 30, 200, 5),
    (78, 140, 236, 4),
    (100, 16, 90, 3),
];

fn irregular_level(x: i64, y: i64) -> usize {
    for (i, &(yc, x0, x1, hh)) in IRREGULAR_BARS.iter().enumerate() {
        let wob = (x * 7 + i as i64 * 3) % 5 - 2;
        if x0 <= x && x < x1 && (y - yc - wob).abs() <= hh {
            return 6 + ((x * 13 + y * 7 + i as i64) % 4) as usize;
        }
    }
    if (120..200).contains(&x) && (96..150).contains(&y) {
        if !(123..197).contains(&x) || !(99..147).contains(&y) {
            return 9;
        }
        if (140..180).contains(&x) && (119..126).contains(&y) {
            return 8;
        }
    }
    if (210..226).contains(&x) && (100..116).contains(&y) {
        if (216..219).contains(&x) && (106..109).contains(&y) {
            return 2;
        }
        return 9;
    }
    if (20..60).contains(&x) && (120..140).contains(&y) {
        return 4 + ((x + y) % 2) as usize;
    }
    if (100..104).contains(&x) && (130..133).contains(&y) {
        return 9;
    }
    if (x * 31 + y * 17) % 97 == 0 {
        return 7;
    }
    if (x * x + 3 * y * y + x * y) % 13 == 0 {
        return 2;
    }
    if (x + 2 * y) % 7 == 0 {
        return 1;
    }
    0
}

#[test]
// Requirement (§16.57 item 5: "one procedurally generated irregular map in CI whose producer
// asserts it contains a hole contour, a contour dropped by area, one dropped by score and several
// kept boxes"). A 256x160 map (the det input of a padded 128x80 crop, crop 96x48, fx = fy = 0.5)
// built from an integer formula: four wobbly lines, a hollow frame with a line nested in its hole,
// an "o" whose hole contour is itself kept, a low-score checkerboard blob, a 4x3 block, speckles
// and sub-threshold texture. Producer `oracle/irregular_map.py` asserts, before printing these
// literals, at least one hole contour and one KEPT hole contour, at least one contour dropped by
// area and one by score, at least 4 kept boxes, no scored contour within 1e-3 of 0.6, and that an
// own-pixels-only mean changes at least one decision; it reported 344 RETR_LIST contours, 10
// holes (1 kept), 334 dropped by area, 3 by score, 7 kept, 2 own-pixels flips (counts as
// observed, not asserted). The sha256 pins that this Rust formula builds the same map the
// producer measured (an independent oracle, not a value computed from the code under test).
fn an_irregular_map_yields_the_reference_line_boxes() {
    let (w, h) = (256_usize, 160_usize);
    let data: Vec<f32> = (0..h as i64)
        .flat_map(|y| (0..w as i64).map(move |x| IRREGULAR_LEVELS[irregular_level(x, y)]))
        .collect();
    let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
    let digest: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(
        digest, "376f902394c4496f7fe4ee0f738d380d3b772a399e05bb0e5a09fbb9c4f49050",
        "the Rust transcription of the map formula differs from oracle/irregular_map.py"
    );
    let map = ProbMap {
        width: w,
        height: h,
        data: &data,
    };
    let got = order_o1(line_boxes(&map, 128, 80, 96, 48, &P).unwrap());
    assert_eq!(
        got,
        vec![
            b(0, 0, 48, 7),
            b(0, 0, 89, 20),
            b(49, 14, 96, 31),
            b(0, 27, 32, 40),
            b(90, 35, 94, 39),
            b(85, 30, 96, 45),
            b(51, 41, 76, 48),
        ]
    );
}

// ------------------------------------------------------------- real maps, opt-in (§16.57 item 5)

/// Directory holding `maps.bin` and `expected.txt` as written by the adjudicator's dump script
/// (`oracle/dump_db_maps.py`): `maps.bin` is, per map, a little-endian `u32` header
/// `[map_w, map_h, padded_w, padded_h, crop_w, crop_h]` followed by `map_w * map_h` little-endian
/// `f32`; `expected.txt` has one line per map, `n x0 y0 x1 y1 ...` -- the OpenCV reference's kept
/// boxes in OpenCV's order.
const REAL_MAPS_ENV: &str = "PANEL_OCR_LATIN_DB_MAPS";

fn read_u32s<const K: usize>(r: &mut impl std::io::Read) -> Option<[u32; K]> {
    let mut buf = vec![0u8; 4 * K];
    match r.read_exact(&mut buf) {
        Ok(()) => Some(std::array::from_fn(|k| {
            u32::from_le_bytes(buf[4 * k..4 * k + 4].try_into().unwrap())
        })),
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => None,
        Err(e) => panic!("reading maps.bin: {e}"),
    }
}

fn multiset(v: Vec<LineBox>) -> Vec<(i64, i64, i64, i64)> {
    let mut t: Vec<_> = v.into_iter().map(|q| (q.x0, q.y0, q.x1, q.y1)).collect();
    t.sort_unstable();
    t
}

#[test]
#[ignore = "opt-in differential: needs locally dumped real probability maps in $PANEL_OCR_LATIN_DB_MAPS"]
// Requirement (§16.57 item 5: an opt-in test that reads locally dumped real probability maps and
// asserts the same kept-box multiset as the OpenCV reference, "whose bar is the 1049 maps and
// 4103 boxes the adjudicator's probe reached"). Per map, `line_boxes` must return exactly the
// reference's multiset of boxes (order is not compared: §16.57 item 6). The counts are asserted
// as the literal bar, so a truncated or substituted dump fails rather than passing on less.
// Without the variable it prints SKIPPED and returns (it cannot run in CI: the maps are local).
fn real_probability_maps_give_the_opencv_reference_box_multiset() {
    let Some(dir) = std::env::var_os(REAL_MAPS_ENV) else {
        eprintln!("SKIPPED: set {REAL_MAPS_ENV} to a directory with maps.bin and expected.txt");
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let expected = std::fs::read_to_string(dir.join("expected.txt")).expect("expected.txt");
    let mut bin =
        std::io::BufReader::new(std::fs::File::open(dir.join("maps.bin")).expect("maps.bin"));
    let (mut maps, mut want_boxes, mut got_boxes) = (0usize, 0usize, 0usize);
    let mut diffs: Vec<String> = Vec::new();
    for (i, line) in expected.lines().enumerate() {
        let [mw, mh, pw, ph, cw, ch] =
            read_u32s::<6>(&mut bin).unwrap_or_else(|| panic!("maps.bin ends before map #{i}"));
        let mut raw = vec![0u8; mw as usize * mh as usize * 4];
        std::io::Read::read_exact(&mut bin, &mut raw).expect("map data");
        let data: Vec<f32> = raw
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
            .collect();
        let v: Vec<i64> = line
            .split_whitespace()
            .map(|t| t.parse().expect("expected.txt integer"))
            .collect();
        let n = v[0] as usize;
        assert_eq!(v.len(), 1 + 4 * n, "expected.txt line {i} is malformed");
        let want: Vec<LineBox> = (0..n)
            .map(|k| b(v[1 + 4 * k], v[2 + 4 * k], v[3 + 4 * k], v[4 + 4 * k]))
            .collect();
        let map = ProbMap {
            width: mw as usize,
            height: mh as usize,
            data: &data,
        };
        maps += 1;
        want_boxes += want.len();
        match line_boxes(&map, pw, ph, cw, ch, &P) {
            Ok(got) => {
                got_boxes += got.len();
                let (g, w) = (multiset(got), multiset(want));
                if g != w {
                    diffs.push(format!("map #{i} ({mw}x{mh}): got {g:?}, want {w:?}"));
                }
            }
            Err(e) => diffs.push(format!("map #{i} ({mw}x{mh}): error {e}")),
        }
    }
    assert!(
        read_u32s::<1>(&mut bin).is_none(),
        "maps.bin holds more maps than expected.txt has lines"
    );
    eprintln!(
        "real-map differential: {maps} maps, {want_boxes} reference boxes, {got_boxes} boxes from line_boxes, {} maps differ",
        diffs.len()
    );
    assert!(
        diffs.is_empty(),
        "{} of {maps} maps differ; first: {:#?}",
        diffs.len(),
        &diffs[..diffs.len().min(12)]
    );
    assert_eq!((maps, want_boxes), (1049, 4103), "the bar of §16.57 item 5");
}

// ------------------------------------------------------------- O1 ordering

#[test]
// Requirement (O1 = sort by (y centre, x0), log §11; kept by the §12 outcome rule): a short box
// on the right whose centre is higher reads BEFORE a tall box on the left even though both start
// at y0 = 0. Sorting by top edge then x puts the tall box first and fails.
fn o1_orders_by_centre_y_not_by_top_edge() {
    let map = Map::new(96, 64)
        .fill((18, 22), (60, 80), 0.9)
        .fill((10, 40), (20, 30), 0.9);
    assert_eq!(boxes_96x64(&map), vec![b(41, 0, 64, 8), b(0, 0, 19, 29)]);
    // The same two boxes handed to order_o1 tall-first, so the sort itself is exercised whatever
    // order a tracer happens to report them in.
    assert_eq!(
        order_o1(vec![b(0, 0, 19, 29), b(41, 0, 64, 8)]),
        vec![b(41, 0, 64, 8), b(0, 0, 19, 29)]
    );
}

#[test]
// Requirement (O1 tie-break on x0): two boxes on the same row read left to right. The map form
// checks the end-to-end result; the direct call hands order_o1 the right box first, so an
// order_o1 that does not sort fails whatever the tracer does.
fn o1_reads_a_row_left_to_right() {
    let map = Map::new(96, 64)
        .fill((30, 34), (60, 80), 0.9)
        .fill((30, 34), (20, 40), 0.9);
    assert_eq!(boxes_96x64(&map), vec![b(1, 11, 26, 20), b(41, 11, 64, 20)]);
    assert_eq!(
        order_o1(vec![b(41, 11, 64, 20), b(1, 11, 26, 20)]),
        vec![b(1, 11, 26, 20), b(41, 11, 64, 20)]
    );
}

#[test]
// Requirement (§16.57 item 1: O1's centre is the float `(y0+y1)/2`, NOT the older harness's
// `(y0+y1)//2`): centres 15.5 (x0 = 0) and 15.0 (x0 = 50) order by centre, so the right-hand box
// reads first; floor division makes both centres 15, lets x0 decide, puts the left box first and
// fails (cases_lo2.py prints both orders).
fn o1_compares_the_centre_as_a_half_integer() {
    let ordered = order_o1(vec![b(0, 0, 10, 31), b(50, 0, 60, 30)]);
    assert_eq!(ordered, vec![b(50, 0, 60, 30), b(0, 0, 10, 31)]);
}

/// Every permutation of `items` (Heap's algorithm), as owned vectors.
fn permutations(items: &[LineBox]) -> Vec<Vec<LineBox>> {
    fn heap(k: usize, a: &mut Vec<LineBox>, out: &mut Vec<Vec<LineBox>>) {
        if k <= 1 {
            out.push(a.clone());
            return;
        }
        for i in 0..k - 1 {
            heap(k - 1, a, out);
            if k.is_multiple_of(2) {
                a.swap(i, k - 1);
            } else {
                a.swap(0, k - 1);
            }
        }
        heap(k - 1, a, out);
    }
    let mut out = Vec::new();
    heap(items.len(), &mut items.to_vec(), &mut out);
    out
}

#[test]
// Requirement (§16.57 item 7(c): O1 is a TOTAL order on (centre_y, x0, y0, x1, y1), so its result
// does not depend on the order a tracer reports boxes in). Five boxes with the same centre 15.0
// and the same x0 (one of them twice): every one of the 120 input orders must give the same
// sequence, y0 deciding first, then x1; the duplicate is kept twice. A stable sort on
// (centre_y, x0) returns the input order and fails on the first permutation; a key in another
// order (x1 before y0) fails; deduplicating (a set) fails on the length.
fn o1_is_a_total_order_so_ties_do_not_depend_on_input_order() {
    let input = [
        b(5, 12, 30, 18),
        b(5, 10, 20, 20),
        b(5, 12, 20, 18),
        b(5, 10, 30, 20),
        b(5, 10, 20, 20),
    ];
    let expected = vec![
        b(5, 10, 20, 20),
        b(5, 10, 20, 20),
        b(5, 10, 30, 20),
        b(5, 12, 20, 18),
        b(5, 12, 30, 18),
    ];
    let all = permutations(&input);
    assert_eq!(all.len(), 120);
    for p in all {
        assert_eq!(order_o1(p.clone()), expected, "input order {p:?}");
    }
}

// ------------------------------------------------------------- the line join (§16.57 item 7(b))

#[test]
// Requirement (§16.57 item 7(b): "each line text is trimmed, lines that are then empty are
// dropped, the rest are joined with one U+0020"; producer `ref.join_lines` in cases_lo2.py gives
// 'Hello world !'). The reference's plain join gives "  Hello       world  ! " and fails; a
// join that trims but keeps empty lines gives "Hello   world !" and fails.
fn line_texts_are_trimmed_empty_ones_dropped_and_joined_with_one_space() {
    assert_eq!(
        join_lines(&["  Hello ", "", "   ", "world", " ! "]),
        "Hello world !"
    );
}

#[test]
// Same requirement, its edges: trimming is per line and does not collapse spaces INSIDE a line
// (a normalising join that squeezes whitespace fails); a box whose lines all read blank gives the
// empty string, not " " (§16.57 item 7(b): the plain join gave whitespace-only text on one
// held-out-1 box); no lines gives the empty string.
fn the_join_keeps_inner_spaces_and_blank_lines_give_empty_text() {
    assert_eq!(join_lines(&["a  b ", " c"]), "a  b c");
    assert_eq!(join_lines(&[" ", "  ", ""]), "");
    assert_eq!(join_lines::<&str>(&[]), "");
}

// ------------------------------------------------------------- line crops

#[test]
// Requirement (§16.57 item 7(a): the crop is `[max(0, x0-4), min(W, x1+4)) x [max(0, y0-4),
// min(H, y1+4))`, kept when both sides are at least 6 px): pad 4, clamp, (x, y, w, h).
fn line_crops_pad_by_4_clamp_and_require_6_px() {
    assert_eq!(
        line_crop_rect(&b(10, 10, 50, 30), 100, 100),
        Some((6, 6, 48, 28))
    );
    assert_eq!(line_crop_rect(&b(0, 0, 3, 3), 100, 100), Some((0, 0, 7, 7)));
    assert_eq!(
        line_crop_rect(&b(0, 0, 1, 1), 100, 100),
        None,
        "5 px is too small"
    );
    assert_eq!(
        line_crop_rect(&b(98, 98, 100, 100), 100, 100),
        Some((94, 94, 6, 6))
    );
}

#[test]
// Requirement (§16.57 item 7(a): no numpy wrap-around -- "a box whose far edge plus 4 is not
// positive yields no crop"). The measured script slices with numpy, where an end index below
// zero WRAPS from the far edge: y1 = -15 gives rows 0..89 of 100 and x1 = -11 columns 0..93
// (cases_lo2.py prints both). The port yields no crop for either.
fn a_line_box_ending_in_the_padding_yields_no_crop_instead_of_numpy_wrap() {
    assert_eq!(line_crop_rect(&b(0, 0, 40, -15), 100, 100), None);
    assert_eq!(line_crop_rect(&b(0, 0, -11, 20), 100, 100), None);
}
