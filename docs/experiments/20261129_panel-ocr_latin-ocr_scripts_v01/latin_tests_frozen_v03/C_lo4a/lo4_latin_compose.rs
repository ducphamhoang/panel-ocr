//! Task LO-4a -- one box crop end to end through the Latin engine's model-free composition, with a
//! scripted detector and a scripted recogniser in place of the two ONNX sessions (spec §16.57
//! items 1, 3 and 7).
//!
//! The REFERENCE is `run_variant(rgb, "O1")` of
//! `docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/order/ocr_order.py` (§16.57 item 1)
//! with the four differences of item 7: `detect()` builds the detector input and post-processes
//! the map at the detector input's own size, the kept line boxes are read in O1 order, each line
//! crop is the box padded by 4 px and clamped to the box crop and skipped when a side is under
//! 6 px, `rec_text()` builds the recogniser input and greedy-decodes its scores, and the line
//! texts are trimmed, emptied ones dropped and the rest joined with one U+0020.
//!
//! Every expected value is a literal printed by `oracle/lo4_cases.py` (OpenCV, Pillow and numpy
//! running those reference lines, with the scripted map in place of the detector output and the
//! scripted one-hot scores in place of the recogniser output) and re-derived by
//! `oracle/lo4_check.py` without OpenCV or Pillow (closed-form boxes of painted rectangles, the
//! LO-3 re-implementation `oracle/lo3_reimpl.py` for the tensors), which also requires every
//! literal of this file to occur on its own case's line. Digests of f32 tensors are sha256 over
//! the NCHW data, little-endian. Nothing is derived from the code under test (cookbook rule 7).
//!
//! What the digests prove: the detector digest is the reference detector input of the whole
//! padded crop; each recogniser digest is the reference recogniser input of ONE line rectangle,
//! and the producer asserts that moving any edge of that rectangle by one pixel, padding by 3 or
//! 5 px instead of 4, or reading the whole crop gives a different digest. A list of digests in
//! call order therefore pins the crop coordinates, the clamping and the reading order together.
//!
//! FROZEN once committed (CLAUDE.md step 2).

use image::{Rgb, RgbImage};
use pc_core::StageError;
use pc_ocr::latin::compose::{recognize_crop, LineDetector, LineRecognizer};
use pc_ocr::latin::params::FROZEN_DB_PARAMS;
use sha2::{Digest, Sha256};
use std::sync::Mutex;

/// Classes of the PP-OCRv5 Latin recogniser (anti-vacuity literal, §16.57 item 1).
const N: usize = 838;
/// Positions in `["<blank>"] + ppocrv5_latin_dict.txt + [" "]` (asserted by both oracle scripts).
const BLANK: usize = 0;
const DIGIT_0: usize = 1;
const UPPER_A: usize = 11;
const UPPER_L: usize = 22;
const LOWER_B: usize = 38;
const LOWER_C: usize = 39;
const LOWER_D: usize = 40;
const LOWER_X: usize = 60;
const LOWER_Y: usize = 61;
const SPACE: usize = 837;

/// The value the scripted detector paints on its line rectangles (above both thresholds).
const MAP_VALUE: f32 = 0.9;

/// value = (x*x + 3*y*y + x*y + 7*x + 13*y + 29*c) mod 256 -- the oracle's `pattern(w, h)`
/// (`oracle/lo4_case_list.py`). Quadratic, so no translation of a line crop repeats its content.
fn pattern(w: u32, h: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        let v = |c: u32| ((x * x + 3 * y * y + x * y + 7 * x + 13 * y + 29 * c) % 256) as u8;
        Rgb([v(0), v(1), v(2)])
    })
}

fn sha_f32(v: &[f32]) -> String {
    let bytes: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
    Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

// ------------------------------------------------------------------ scripted detector

/// What the detector was given on one call: the requested map size, the input length and the
/// digest of the input.
#[derive(Debug, Clone, PartialEq)]
struct DetCall {
    width: u32,
    height: u32,
    len: usize,
    sha: String,
}

fn det_call(width: u32, height: u32, len: usize, sha: &str) -> DetCall {
    DetCall {
        width,
        height,
        len,
        sha: sha.to_string(),
    }
}

#[derive(Clone, Copy)]
enum DetReply {
    /// The painted map, `width * height` values.
    Map,
    /// `Err(StageError::Inference(..))` carrying [`DET_FAILURE`].
    Fail,
    /// The painted map with its last value removed.
    OneShort,
    /// The painted map with one extra `0.0` appended.
    OneLong,
    /// The painted map with the value at `index` replaced.
    Poke(usize, f32),
}

const DET_FAILURE: &str = "scripted detector failure";

/// Paints [`MAP_VALUE`] on half-open rectangles `[x0, y0, x1, y1]` of MAP coordinates on a zero map
/// of whatever size it is asked for (clipped to it), and records every call.
struct ScriptedDetector {
    rects: Vec<[usize; 4]>,
    reply: DetReply,
    calls: Mutex<Vec<DetCall>>,
}

fn detector(rects: &[[usize; 4]], reply: DetReply) -> ScriptedDetector {
    ScriptedDetector {
        rects: rects.to_vec(),
        reply,
        calls: Mutex::new(Vec::new()),
    }
}

impl LineDetector for ScriptedDetector {
    fn probability_map(
        &self,
        input: &[f32],
        width: u32,
        height: u32,
    ) -> Result<Vec<f32>, StageError> {
        self.calls
            .lock()
            .unwrap()
            .push(det_call(width, height, input.len(), &sha_f32(input)));
        let (w, h) = (width as usize, height as usize);
        let mut map = vec![0.0_f32; w * h];
        for &[x0, y0, x1, y1] in &self.rects {
            for y in y0..y1.min(h) {
                for x in x0..x1.min(w) {
                    map[y * w + x] = MAP_VALUE;
                }
            }
        }
        match self.reply {
            DetReply::Map => {}
            DetReply::Fail => return Err(StageError::Inference(DET_FAILURE.into())),
            DetReply::OneShort => {
                map.pop();
            }
            DetReply::OneLong => map.push(0.0),
            DetReply::Poke(index, value) => map[index] = value,
        }
        Ok(map)
    }
}

impl ScriptedDetector {
    fn calls(&self) -> Vec<DetCall> {
        self.calls.lock().unwrap().clone()
    }
}

// ------------------------------------------------------------------ scripted recogniser

/// What the recogniser was given on one call: the requested width, the input length and the
/// digest of the input.
#[derive(Debug, Clone, PartialEq)]
struct RecCall {
    width: u32,
    len: usize,
    sha: String,
}

fn rec_call(width: u32, len: usize, sha: &str) -> RecCall {
    RecCall {
        width,
        len,
        sha: sha.to_string(),
    }
}

/// Which call a reply answers: the call whose input has this digest, or the n-th call (from 0).
#[derive(Clone, Copy)]
enum Key {
    Input(&'static str),
    Call(usize),
}

#[derive(Clone)]
enum RecReply {
    /// One one-hot row of `N` scores per class index.
    Classes(Vec<usize>),
    /// `Err(StageError::Inference(..))` carrying [`REC_FAILURE`].
    Fail,
    /// These scores and this class count, as given.
    Raw(Vec<f32>, usize),
}

const REC_FAILURE: &str = "scripted recogniser failure";

/// Answers each call with the reply scripted for its key and records every call. A call with no
/// scripted reply panics, naming its digest, so an unexpected crop cannot pass silently.
struct ScriptedRecognizer {
    replies: Vec<(Key, RecReply)>,
    calls: Mutex<Vec<RecCall>>,
}

fn recogniser(replies: Vec<(Key, RecReply)>) -> ScriptedRecognizer {
    ScriptedRecognizer {
        replies,
        calls: Mutex::new(Vec::new()),
    }
}

fn one_hot(classes: &[usize]) -> Vec<f32> {
    let mut scores = vec![0.0_f32; classes.len() * N];
    for (t, &c) in classes.iter().enumerate() {
        scores[t * N + c] = 1.0;
    }
    scores
}

impl LineRecognizer for ScriptedRecognizer {
    fn class_scores(&self, input: &[f32], width: u32) -> Result<(Vec<f32>, usize), StageError> {
        let sha = sha_f32(input);
        let index = {
            let mut calls = self.calls.lock().unwrap();
            calls.push(rec_call(width, input.len(), &sha));
            calls.len() - 1
        };
        let reply = self
            .replies
            .iter()
            .find(|(key, _)| match *key {
                Key::Input(digest) => digest == sha,
                Key::Call(n) => n == index,
            })
            .map(|(_, reply)| reply.clone())
            .unwrap_or_else(|| panic!("unscripted recogniser call #{index}: width {width}, {sha}"));
        match reply {
            RecReply::Classes(classes) => Ok((one_hot(&classes), N)),
            RecReply::Fail => Err(StageError::Inference(REC_FAILURE.into())),
            RecReply::Raw(scores, classes) => Ok((scores, classes)),
        }
    }
}

impl ScriptedRecognizer {
    fn calls(&self) -> Vec<RecCall> {
        self.calls.lock().unwrap().clone()
    }
}

fn is_inference_containing(r: &Result<String, StageError>, needle: &str) -> bool {
    matches!(r, Err(StageError::Inference(m)) if m.contains(needle))
}

fn is_inference(r: &Result<String, StageError>) -> bool {
    matches!(r, Err(StageError::Inference(_)))
}

// ------------------------------------------------------------------ the cases (oracle inputs)

/// Case "one": a 120x24 crop, padded 152x56, detector input 320x128, one line.
const ONE: (u32, u32) = (120, 24);
const ONE_RECTS: [[usize; 4]; 1] = [[100, 56, 220, 72]];
/// Its line: box (26, 3, 93, 20), line crop (22, 0, 75, 24), recogniser width 150.
const ONE_LINE: &str = "6891483aed6d7945b4b9e73b2e49c8e985857e41c41e3952bc0cc07463f3e10c";

/// Case "three": a 64x48 crop, padded 96x80, detector input 192x160, three lines painted in the
/// order bottom, left, right.
const THREE: (u32, u32) = (64, 48);
const THREE_RECTS: [[usize; 4]; 3] = [[30, 110, 170, 120], [30, 20, 50, 80], [100, 36, 160, 44]];
/// In O1 order: the short line on the right, box (31, 0, 64, 8), crop (27, 0, 37, 12), width 148;
const THREE_RIGHT: &str = "ca7b06f9ab37d95aa86b00443d5cc490ce9a8931bf4d170d9e783769d4075eee";
/// the tall narrow line on the left, box (0, 0, 14, 29), crop (0, 0, 18, 33), width 26;
const THREE_LEFT: &str = "b9801f415ea5c80abda53669606cb0ee7032c85c638a8c3cd6a1a91775e24720";
/// the long line below, box (0, 35, 64, 47), crop (0, 31, 64, 17), width 181.
const THREE_BOTTOM: &str = "b4677507b149b1e0d8cf3c3a90cf9769af85c3e66150fc78fb399be695b90500";

fn three_o1_calls() -> Vec<RecCall> {
    vec![
        rec_call(148, 21312, THREE_RIGHT),
        rec_call(26, 3744, THREE_LEFT),
        rec_call(181, 26064, THREE_BOTTOM),
    ]
}

// ------------------------------------------------------------------ the composition

#[test]
// Requirement (§16.57 item 1, reference `detect()`: the detector runs once per box on the padded,
// resized, normalised crop, and its map is read at the detector input's own size): the detector
// is called exactly once, asked for `det_input_size` of the padded crop, and given exactly the
// bytes the reference builds. Two crops: 120x24 (padded 152x56, scale 2 -> 320x128) and 1000x100
// (padded 1032x132, the 960 px cap applies -> 960x128). Both maps are empty, so this test does not
// depend on the recogniser. Fails if the composition asks for the padded size instead of the
// input size, swaps width and height, or builds the detector input with other parameters (a
// different pad or scale changes the digest).
fn the_detector_is_called_once_at_det_input_size_with_the_reference_detector_input() {
    let cases = [
        (
            ONE,
            det_call(
                320,
                128,
                122880,
                "2adb4dce5e6af567409a570d2f5141b6564ee88b2f0ec1bbb1501fde3c7fedd1",
            ),
        ),
        (
            (1000, 100),
            det_call(
                960,
                128,
                368640,
                "9c59ec65821586cdafecafa3ef1a830f253d0d0538befa7b231dae3a8d33c375",
            ),
        ),
    ];
    for ((w, h), want) in cases {
        let d = detector(&[], DetReply::Map);
        let r = recogniser(vec![]);
        let out = recognize_crop(&pattern(w, h), &d, &r, &FROZEN_DB_PARAMS);
        assert_eq!(out.unwrap(), "", "{w}x{h}");
        assert_eq!(d.calls(), vec![want], "{w}x{h}");
    }
}

#[test]
// Requirement (§16.57 items 1 and 7(c): O1 reads the kept lines by vertical centre, then x0; one
// recogniser run per kept line on the line crop of item 7(a); the recogniser input is
// `rec_text()`'s, at `rec_input_width` of the line crop): three lines whose O1 order (right,
// left, bottom) differs from OpenCV's returned order (bottom, right, left), from raster discovery
// order (left, right, bottom) and from the painting order (bottom, left, right) -- each of the
// three differences asserted by the producer. The recogniser is called exactly three times, in O1 order, each time
// with the reference input of that line's padded, clamped rectangle; the replies are keyed by
// input digest, so the text also shows which crop was read where. Fails if the lines are read in
// any tracer order, a line is read twice or not at all, the line padding is not 4 px, the crop is
// cut from the padded crop or the whole crop, or the width passed is not the input's.
fn three_lines_reach_the_recogniser_once_each_in_o1_order_from_the_reference_line_crops() {
    let d = detector(&THREE_RECTS, DetReply::Map);
    let r = recogniser(vec![
        (Key::Input(THREE_RIGHT), RecReply::Classes(vec![UPPER_A])),
        (Key::Input(THREE_LEFT), RecReply::Classes(vec![LOWER_B])),
        (Key::Input(THREE_BOTTOM), RecReply::Classes(vec![DIGIT_0])),
    ]);
    let out = recognize_crop(&pattern(THREE.0, THREE.1), &d, &r, &FROZEN_DB_PARAMS);
    assert_eq!(r.calls(), three_o1_calls());
    assert_eq!(out.unwrap(), "A b 0");
    assert_eq!(
        d.calls(),
        vec![det_call(
            192,
            160,
            92160,
            "b5a9709a7b41ddacdf53b815fcaef16a4996f971e4d5c691399581e81e823061"
        )]
    );
}

#[test]
// Requirement (§16.57 item 7(b): each line text is trimmed, lines that are then empty are dropped,
// the rest are joined with one U+0020; whitespace inside a line is kept): the three lines of the
// previous test decode, in O1 order, to " AA ", "  " and "c d " (one-hot class sequences; the
// first shows CTC's collapse of a repeat and its split by a blank, LO-1's rule). Expected
// "AA c d". The reference's plain join would give " AA     c d " (producer line `text
// three_join`); without the drop "AA  c d"; without the separator "AAc d"; without the last line
// "AA".
fn line_texts_are_trimmed_blank_lines_dropped_and_the_rest_joined_with_one_space() {
    let d = detector(&THREE_RECTS, DetReply::Map);
    let r = recogniser(vec![
        (
            Key::Input(THREE_RIGHT),
            RecReply::Classes(vec![SPACE, SPACE, UPPER_A, BLANK, UPPER_A, SPACE]),
        ),
        (
            Key::Input(THREE_LEFT),
            RecReply::Classes(vec![SPACE, BLANK, SPACE]),
        ),
        (
            Key::Input(THREE_BOTTOM),
            RecReply::Classes(vec![LOWER_C, SPACE, LOWER_D, SPACE]),
        ),
    ]);
    let out = recognize_crop(&pattern(THREE.0, THREE.1), &d, &r, &FROZEN_DB_PARAMS);
    assert_eq!(out.unwrap(), "AA c d");
    assert_eq!(r.calls().len(), 3);
}

#[test]
// Requirement (§16.57 item 3, last sentence: "Not an error: zero detected lines returns empty
// text"): an empty map gives Ok("") after exactly one detector call, and the recogniser is never
// called (the scripted recogniser has no replies and would panic if it were).
fn no_detected_line_returns_empty_text_and_never_calls_the_recogniser() {
    let d = detector(&[], DetReply::Map);
    let r = recogniser(vec![]);
    let out = recognize_crop(&pattern(ONE.0, ONE.1), &d, &r, &FROZEN_DB_PARAMS);
    assert_eq!(out.unwrap(), "");
    assert_eq!(d.calls().len(), 1);
    assert_eq!(r.calls(), vec![]);
}

#[test]
// Requirement (§16.57 item 7(a): the line crop is `[max(0, x0-4), min(W, x1+4)) x [max(0, y0-4),
// min(H, y1+4))`): an 80x40 crop with one line through the top-left corner, box (0, 0, 33, 20),
// whose padded crop is clamped at x = 0 and y = 0 to (0, 0, 37, 24), and one through the
// bottom-right corner, box (35, 25, 80, 40) (its far edges already clamped by the DB step),
// clamped at x = 80 and y = 40 to (31, 21, 49, 19) -- the producer asserts all four clamps. Read
// in O1 order. Fails if a side is not clamped, or clamped to the padded size.
fn lines_through_the_crop_corners_are_cut_from_the_clamped_rectangles() {
    const TOP_LEFT: &str = "34600151b4cbe6eb9efcf3e962c79f62624a751ed8d1872239d9c399fca19cb1";
    const BOTTOM_RIGHT: &str = "1428b7e3ae7db6c25279d623ff92e2f1cbf510e02a5256108f8461c53a477315";
    let d = detector(&[[120, 90, 215, 120], [24, 28, 86, 52]], DetReply::Map);
    let r = recogniser(vec![
        (Key::Input(TOP_LEFT), RecReply::Classes(vec![LOWER_X])),
        (Key::Input(BOTTOM_RIGHT), RecReply::Classes(vec![LOWER_Y])),
    ]);
    let out = recognize_crop(&pattern(80, 40), &d, &r, &FROZEN_DB_PARAMS);
    assert_eq!(
        r.calls(),
        vec![
            rec_call(74, 10656, TOP_LEFT),
            rec_call(124, 17856, BOTTOM_RIGHT)
        ]
    );
    assert_eq!(out.unwrap(), "x y");
}

#[test]
// Requirement (§16.57 items 1 and 7(a): a line crop is dropped when EITHER side is under 6 px
// after the padding): a 64x32 crop whose map has a kept box lying in the left detector padding,
// box (0, 5, -2, 22), whose padded line crop is 2 px wide but 25 px tall -- dropped (the measured
// script drops it too) -- and an ordinary line, box (8, 8, 64, 27), crop (4, 4, 60, 27); both
// asserted by the producer. Exactly one recogniser call, on the ordinary line. Fails if the
// dropped box reaches the recogniser in any form, or if only the height is checked.
fn a_line_whose_crop_is_under_6_px_wide_never_reaches_the_recogniser() {
    const LINE: &str = "b372b7bd6f2aca036c7e11c5730c94363de1006862cc24b1f8d8b5ea2c13a7d8";
    let d = detector(&[[60, 60, 150, 76], [0, 50, 20, 70]], DetReply::Map);
    let r = recogniser(vec![(Key::Input(LINE), RecReply::Classes(vec![LOWER_C]))]);
    let out = recognize_crop(&pattern(64, 32), &d, &r, &FROZEN_DB_PARAMS);
    assert_eq!(r.calls(), vec![rec_call(107, 15408, LINE)]);
    assert_eq!(out.unwrap(), "c");
}

#[test]
// Requirement (same rule, the other side): a crop only 5 px tall, 40x5, whose map has one kept
// box, (0, 0, 40, 5); its line crop is 40 px wide but at most 5 px tall (both asserted by the
// producer), so it is dropped, nothing is recognised and the result is Ok(""). Fails if only the
// width is checked.
fn a_crop_too_short_for_a_6_px_line_returns_empty_text_without_calling_the_recogniser() {
    let d = detector(&[[20, 24, 100, 40]], DetReply::Map);
    let r = recogniser(vec![]);
    let out = recognize_crop(&pattern(40, 5), &d, &r, &FROZEN_DB_PARAMS);
    assert_eq!(out.unwrap(), "");
    assert_eq!(r.calls(), vec![]);
}

#[test]
// Requirement (§16.57 item 1, reference `detect()`: the DB step clamps each box's far edges to the
// crop size, `min(W0, ..)` and `min(H0, ..)`, BEFORE `run_variant` orders by the centre
// `(y0 + y1) / 2`): an 80x40 crop with two lines through the bottom edge. Clamped, the left line
// is box (0, 25, 42, 40), centre 32.5, and the right one (46, 34, 80, 40), centre 37, so the left
// one is read first; with the far edges clamped to the padded size instead they would be
// (0, 25, 42, 62) and (46, 34, 86, 45), centres 43.5 and 39.5, the other order (producer line
// `clamped_centre unclamped_boxes`). Fails if the DB step is given the padded size as the crop
// size.
fn lines_are_ordered_by_the_centres_of_their_clamped_boxes() {
    const LEFT: &str = "e3702d1ac4d19f3a318a7cd48bc3cec2902664f58fbbcc409d35c64f81f7d72a";
    const RIGHT: &str = "9ba85bea05874e6b1f9f85c5b6748d96ecb8f4d0c06c3e0a6479dbd9f5f16afa";
    let d = detector(&[[130, 96, 200, 104], [40, 90, 100, 124]], DetReply::Map);
    let r = recogniser(vec![
        (Key::Input(LEFT), RecReply::Classes(vec![UPPER_L])),
        (Key::Input(RIGHT), RecReply::Classes(vec![DIGIT_0])),
    ]);
    let out = recognize_crop(&pattern(80, 40), &d, &r, &FROZEN_DB_PARAMS);
    assert_eq!(
        r.calls(),
        vec![rec_call(116, 16704, LEFT), rec_call(182, 26208, RIGHT)]
    );
    assert_eq!(out.unwrap(), "L 0");
}

// ------------------------------------------------------------------ per-box errors (§16.57 item 3)

/// The control every error test starts from: case "one" with an untampered map and a recogniser
/// that reads "Lx" from the line's reference input.
fn one_control() -> String {
    let d = detector(&ONE_RECTS, DetReply::Map);
    let r = recogniser(vec![(
        Key::Input(ONE_LINE),
        RecReply::Classes(vec![UPPER_L, LOWER_X]),
    )]);
    let out = recognize_crop(&pattern(ONE.0, ONE.1), &d, &r, &FROZEN_DB_PARAMS);
    assert_eq!(r.calls(), vec![rec_call(150, 21600, ONE_LINE)]);
    out.unwrap()
}

#[test]
// Requirement (§16.57 item 3: an ORT run error is per box): the detector's own error is returned
// as an Inference error carrying its message -- not Ok(""), not replaced by another error -- and
// the recogniser is never called.
fn a_detector_error_is_returned_and_the_recogniser_is_never_called() {
    assert_eq!(one_control(), "Lx");
    let d = detector(&ONE_RECTS, DetReply::Fail);
    let r = recogniser(vec![(Key::Call(0), RecReply::Classes(vec![UPPER_L]))]);
    let out = recognize_crop(&pattern(ONE.0, ONE.1), &d, &r, &FROZEN_DB_PARAMS);
    assert!(is_inference_containing(&out, DET_FAILURE), "{out:?}");
    assert_eq!(r.calls(), vec![]);
}

#[test]
// Requirement (§16.57 item 3: a decode buffer of the wrong size is a per-box failure): a map one
// value short of, or one value longer than, the requested width x height is an Inference error,
// and no line is recognised from it. The untampered map gives "Lx", so the error comes from the
// length alone. Fails if the composition trims or pads the map to size.
fn a_detector_map_one_value_short_or_long_is_an_inference_error() {
    assert_eq!(one_control(), "Lx");
    for reply in [DetReply::OneShort, DetReply::OneLong] {
        let d = detector(&ONE_RECTS, reply);
        let r = recogniser(vec![(Key::Call(0), RecReply::Classes(vec![UPPER_L]))]);
        let out = recognize_crop(&pattern(ONE.0, ONE.1), &d, &r, &FROZEN_DB_PARAMS);
        assert!(is_inference(&out), "{out:?}");
        assert_eq!(r.calls(), vec![]);
    }
}

#[test]
// Requirement (§16.57 item 3: a non-finite value in the detector map is a per-box failure): NaN,
// +inf or -inf at map index 0 -- a background pixel, outside the painted line, where each of them
// would otherwise leave the result "Lx" unchanged -- is an Inference error. Fails if the check is
// dropped or the map is sanitised.
fn a_non_finite_detector_value_is_an_inference_error_even_outside_any_line() {
    assert_eq!(one_control(), "Lx");
    for value in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let d = detector(&ONE_RECTS, DetReply::Poke(0, value));
        let r = recogniser(vec![(Key::Call(0), RecReply::Classes(vec![UPPER_L]))]);
        let out = recognize_crop(&pattern(ONE.0, ONE.1), &d, &r, &FROZEN_DB_PARAMS);
        assert!(is_inference(&out), "{value}: {out:?}");
    }
}

#[test]
// Requirement (§16.57 item 3: an ORT run error is per box, and the box -- not the line -- is the
// unit): a recogniser error on the second of three lines fails the whole box with that error;
// the other lines' text is not returned instead. Fails if a line's error is swallowed (into an
// empty line or Ok("")) or replaced.
fn a_recogniser_error_on_the_second_line_fails_the_whole_box() {
    let d = detector(&THREE_RECTS, DetReply::Map);
    let r = recogniser(vec![
        (Key::Call(0), RecReply::Classes(vec![UPPER_A])),
        (Key::Call(1), RecReply::Fail),
        (Key::Call(2), RecReply::Classes(vec![DIGIT_0])),
    ]);
    let out = recognize_crop(&pattern(THREE.0, THREE.1), &d, &r, &FROZEN_DB_PARAMS);
    assert!(is_inference_containing(&out, REC_FAILURE), "{out:?}");
    assert_eq!(r.calls()[..2], three_o1_calls()[..2]);
}

#[test]
// Requirement (§16.57 item 3: a decode buffer of the wrong size is a per-box failure): recogniser
// scores of 2 * 838 + 1 values with a class count of 838 -- not a whole number of rows -- are an
// Inference error; the same call with whole one-hot rows gives "Lx".
fn recogniser_scores_that_are_not_whole_838_class_rows_are_an_inference_error() {
    assert_eq!(one_control(), "Lx");
    let d = detector(&ONE_RECTS, DetReply::Map);
    let r = recogniser(vec![(Key::Call(0), RecReply::Raw(vec![0.0; 2 * N + 1], N))]);
    let out = recognize_crop(&pattern(ONE.0, ONE.1), &d, &r, &FROZEN_DB_PARAMS);
    assert!(is_inference(&out), "{out:?}");
}

#[test]
// Requirement (§16.57 items 1 and 3: the recogniser has 838 classes; a buffer that does not match
// is a per-box failure): scores reported with 837 classes are an Inference error. The length,
// 837 * 838, is a whole number of rows at BOTH 837 and 838 classes, so only the reported class
// count can reject it. Fails if the composition decodes with 838 instead of the count the
// recogniser returned.
fn recogniser_scores_with_837_classes_are_an_inference_error_even_when_the_length_fits_838() {
    assert_eq!(one_control(), "Lx");
    let d = detector(&ONE_RECTS, DetReply::Map);
    let r = recogniser(vec![(Key::Call(0), RecReply::Raw(vec![0.0; 837 * N], 837))]);
    let out = recognize_crop(&pattern(ONE.0, ONE.1), &d, &r, &FROZEN_DB_PARAMS);
    assert!(is_inference(&out), "{out:?}");
}

#[test]
// Requirement (§16.57 item 3: a non-finite value in the recogniser output is a per-box failure):
// the one-hot scores of "Lx" with a NaN, or a +inf, at a non-maximal position of the first row
// are an Inference error.
fn a_non_finite_recogniser_score_is_an_inference_error() {
    assert_eq!(one_control(), "Lx");
    for value in [f32::NAN, f32::INFINITY] {
        let mut scores = one_hot(&[UPPER_L, LOWER_X]);
        scores[5] = value;
        let d = detector(&ONE_RECTS, DetReply::Map);
        let r = recogniser(vec![(Key::Call(0), RecReply::Raw(scores, N))]);
        let out = recognize_crop(&pattern(ONE.0, ONE.1), &d, &r, &FROZEN_DB_PARAMS);
        assert!(is_inference(&out), "{value}: {out:?}");
    }
}

#[test]
// Requirement (§16.57 item 3: an empty or zero-size crop is a per-box failure): a crop with a zero
// side is an Inference error -- not Ok(""), not a panic -- and neither model runs.
fn a_zero_size_crop_is_an_inference_error_and_runs_no_model() {
    for (w, h) in [(0, 10), (10, 0), (0, 0)] {
        let d = detector(&ONE_RECTS, DetReply::Map);
        let r = recogniser(vec![(Key::Call(0), RecReply::Classes(vec![UPPER_L]))]);
        let out = recognize_crop(&RgbImage::new(w, h), &d, &r, &FROZEN_DB_PARAMS);
        assert!(is_inference(&out), "{w}x{h}: {out:?}");
        assert_eq!(d.calls(), vec![], "{w}x{h}");
        assert_eq!(r.calls(), vec![], "{w}x{h}");
    }
}
