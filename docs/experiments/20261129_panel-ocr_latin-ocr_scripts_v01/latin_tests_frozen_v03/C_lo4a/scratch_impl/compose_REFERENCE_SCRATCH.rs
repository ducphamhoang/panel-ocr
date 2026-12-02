//! Per-box composition of the Latin engine, model-free (spec §16.57 items 1, 3 and 7). SCRATCH
//! reference used to show tests/lo4_latin_compose.rs red -> green; not for merge as is.
//!
//! The reference is `run_variant(rgb, "O1")` of
//! `docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/order/ocr_order.py`: `detect()`
//! (input, map at the detector input's size, axis-aligned DB boxes), O1 order, the padded and
//! clamped line crops of at least 6 px, `rec_text()` and the join of item 7(b).

use super::ctc::greedy_decode;
use super::db::{line_boxes, ProbMap};
use super::geometry::line_crop_rect;
use super::order::{join_lines, order_o1};
use super::params::DbParams;
use super::preprocess::{det_tensor, rec_tensor};
use image::RgbImage;
use pc_core::StageError;

/// The line detector session: one NCHW batch-1 input of `3 * height * width` values in, the
/// probability map out, row-major, exactly `width * height` values (checked by the caller).
pub trait LineDetector {
    fn probability_map(
        &self,
        input: &[f32],
        width: u32,
        height: u32,
    ) -> Result<Vec<f32>, StageError>;
}

/// The line recogniser session: one NCHW batch-1 input of `3 * 48 * width` values in, the
/// row-major `[time_steps, classes]` scores and `classes` out.
pub trait LineRecognizer {
    fn class_scores(&self, input: &[f32], width: u32) -> Result<(Vec<f32>, usize), StageError>;
}

/// The text of one box crop. Every error is per box (§16.57 item 3); zero lines is `Ok("")`.
pub fn recognize_crop(
    crop: &RgbImage,
    detector: &impl LineDetector,
    recogniser: &impl LineRecognizer,
    params: &DbParams,
) -> Result<String, StageError> {
    let det = det_tensor(crop, params)?;
    let data = detector.probability_map(&det.data, det.width, det.height)?;
    let map = ProbMap {
        width: det.width as usize,
        height: det.height as usize,
        data: &data,
    };
    let (cw, ch) = crop.dimensions();
    let boxes = order_o1(line_boxes(
        &map,
        det.padded_width,
        det.padded_height,
        cw,
        ch,
        params,
    )?);
    let mut texts = Vec::with_capacity(boxes.len());
    for b in &boxes {
        let Some((x, y, w, h)) = line_crop_rect(b, cw, ch) else {
            continue;
        };
        let line = image::imageops::crop_imm(crop, x, y, w, h).to_image();
        let input = rec_tensor(&line)?;
        let (scores, classes) = recogniser.class_scores(&input.data, input.width)?;
        texts.push(greedy_decode(&scores, classes)?);
    }
    Ok(join_lines(&texts))
}
