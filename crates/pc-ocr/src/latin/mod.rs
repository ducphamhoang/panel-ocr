//! The model-free parts of the opt-in Latin OCR engine (spec §16.57): the PP-OCRv5 Latin
//! character set and CTC greedy decode, the DB line post-processing of the PP-OCRv3 mobile
//! detector's probability map, the O1 reading order, the line join and the line-crop geometry.
//!
//! **The oracle is the measured Python reference, not PaddleOCR's own post-processing** (§16.57
//! item 1): `docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/order/ocr_order.py`,
//! `detect()` (axis-aligned branch), `run_variant(rgb, "O1")` and `rec_text()`, with the detector
//! settings of `order/heldout2_frozen_v01.json`. This port follows that code except for the four
//! differences ratified in §16.57 item 7, each named at the site that implements it:
//!
//! * (a) no numpy wrap-around in line crops ([`geometry::line_crop_rect`]);
//! * (b) trim, drop empty, join with one U+0020 ([`order::join_lines`]);
//! * (c) O1 is a total order on `(centre_y, x0, y0, x1, y1)` ([`order::order_o1`]);
//! * (d) the box score is the `f64` mean cast to `f32`, dropped when `< 0.6_f32`
//!   ([`db::line_boxes`]).
//!
//! [`compose::recognize_crop`] composes these pieces for one box crop behind two session traits.
//! Nothing here loads a model or depends on the `onnx` feature except `engine` (feature `onnx`),
//! which runs the two ONNX sessions behind those traits.

pub mod charset;
pub mod compose;
pub mod ctc;
pub mod db;
#[cfg(feature = "onnx")]
pub mod engine;
pub mod geometry;
pub mod order;
pub mod params;
pub mod preprocess;
