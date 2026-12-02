//! Per-box composition of the Latin engine, model-free (spec §16.57 items 1, 3 and 7).
//!
//! The reference is `run_variant(rgb, "O1")` of
//! `docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/order/ocr_order.py` (§16.57 item 1):
//! `detect()` builds the detector input of the padded box crop and reads the map at the detector
//! input's own size into axis-aligned DB boxes, the kept boxes are read in O1 order, each line crop
//! is the box padded by 4 px, `rec_text()` builds the recogniser input and greedy-decodes its
//! scores, and the line texts are joined. This module follows that code with the differences of
//! §16.57 item 7, each implemented by the merged piece it calls: (a) [`line_crop_rect`], (b)
//! [`join_lines`], (c) [`order_o1`], (d) [`line_boxes`].
//!
//! The two ONNX sessions are behind [`LineDetector`] and [`LineRecognizer`], so the composition
//! runs with scripted models; the engine that wraps the real sessions is a separate task.
//!
//! Every error is a per-box [`StageError::Inference`] (§16.57 item 3: per box and fail-open), whose
//! message names the step that failed. Zero detected lines is not an error: the text is empty and
//! the recogniser is never called.

use super::ctc::greedy_decode;
use super::db::{line_boxes, ProbMap};
use super::geometry::line_crop_rect;
use super::order::{join_lines, order_o1};
use super::params::DbParams;
use super::preprocess::{det_tensor, rec_tensor};
use image::RgbImage;
use pc_core::StageError;

/// The line detector session (reference `detect()`'s `det.run`).
///
/// `input` is the NCHW batch-1 detector input of `3 * height * width` values; the reply is the
/// row-major probability map of exactly `width * height` values (checked by [`recognize_crop`]: any
/// other length is a per-box error, §16.57 item 3: "a decode buffer of the wrong size"). A run error is reported as an `Err`; it is
/// per box whatever its variant.
pub trait LineDetector {
    fn probability_map(
        &self,
        input: &[f32],
        width: u32,
        height: u32,
    ) -> Result<Vec<f32>, StageError>;
}

/// The line recogniser session (reference `rec_text()`'s `rec.run`).
///
/// `input` is the NCHW batch-1 recogniser input of `3 * 48 * width` values; the reply is the
/// row-major `[time_steps, classes]` score buffer and `classes`, which must be 838 (§16.57 item 1;
/// any other count, a buffer that is not a whole number of rows, or a non-finite score is a per-box
/// error). At run time a count other than 838 is a wrong-size decode buffer (item 3, per box);
/// the construction-time class-dimension check is run-fatal (item 3) and belongs to the engine. A run error is reported as an `Err`; it is per box whatever its variant.
pub trait LineRecognizer {
    fn class_scores(&self, input: &[f32], width: u32) -> Result<(Vec<f32>, usize), StageError>;
}

/// Re-label an error as a per-box [`StageError::Inference`] naming `step`, keeping the original
/// message (cookbook rule 4: this function takes the image, so its failures are per image; §16.57 item 3: the run-fatal checks belong to
/// the engine's construction, not to a box).
fn at_step(step: &str, e: StageError) -> StageError {
    match e {
        StageError::Inference(message) => StageError::Inference(format!("{step}: {message}")),
        other => StageError::Inference(format!("{step}: {other}")),
    }
}

/// The text of one box crop: §16.57 item 1's reference `run_variant(rgb, "O1")`, with item 7's
/// differences.
///
/// Steps, in order:
/// 1. the detector input of the padded crop ([`det_tensor`], reference `detect()`); a crop with a
///    zero side fails here, before either model runs;
/// 2. one detector run, asked for the detector input's own `width x height`;
/// 3. the map, read at that size (not resized back to the padded crop: item 1's reference `detect()` reads it at `nh x nw` and scales the boxes), becomes the
///    kept line boxes in crop coordinates ([`line_boxes`]: wrong length or a non-finite value is an
///    error); the far edges are clamped to the crop, not to the padded crop;
/// 4. the boxes in O1 order ([`order_o1`], item 7(c));
/// 5. per line box, the line crop padded by 4 px and clamped to the crop, skipped with no recogniser
///    call when a side is under 6 px ([`line_crop_rect`], item 7(a));
/// 6. per kept line, the recogniser input of that rectangle of the crop ([`rec_tensor`], reference
///    `rec_text()`), one recogniser run, and the greedy decode with the class count the recogniser
///    returned ([`greedy_decode`]: anything but 838 classes, a partial row or a non-finite score is
///    an error);
/// 7. the line texts trimmed, empty ones dropped, the rest joined with one U+0020 ([`join_lines`],
///    item 7(b)).
///
/// Every error is a per-box [`StageError::Inference`] naming the failing step; the box is the unit,
/// so one line's error fails the whole box (no partial text is returned). Zero lines, or only lines
/// under 6 px, give `Ok("")` without a recogniser call.
pub fn recognize_crop(
    crop: &RgbImage,
    detector: &impl LineDetector,
    recogniser: &impl LineRecognizer,
    params: &DbParams,
) -> Result<String, StageError> {
    let (crop_w, crop_h) = crop.dimensions();
    let det = det_tensor(crop, params).map_err(|e| at_step("Latin OCR detector input", e))?;
    let map_data = detector
        .probability_map(&det.data, det.width, det.height)
        .map_err(|e| at_step("Latin OCR detector run", e))?;
    let map = ProbMap {
        width: det.width as usize,
        height: det.height as usize,
        data: &map_data,
    };
    let boxes = line_boxes(
        &map,
        det.padded_width,
        det.padded_height,
        crop_w,
        crop_h,
        params,
    )
    .map_err(|e| at_step("Latin OCR detector map", e))?;
    let boxes = order_o1(boxes);

    let mut texts = Vec::with_capacity(boxes.len());
    for (index, line) in boxes.iter().enumerate() {
        let Some((x, y, w, h)) = line_crop_rect(line, crop_w, crop_h) else {
            continue;
        };
        let step = |what: &str| format!("Latin OCR line {} of {} ({what})", index + 1, boxes.len());
        let line_crop = image::imageops::crop_imm(crop, x, y, w, h).to_image();
        let input = rec_tensor(&line_crop).map_err(|e| at_step(&step("recogniser input"), e))?;
        let (scores, classes) = recogniser
            .class_scores(&input.data, input.width)
            .map_err(|e| at_step(&step("recogniser run"), e))?;
        let text =
            greedy_decode(&scores, classes).map_err(|e| at_step(&step("recogniser output"), e))?;
        texts.push(text);
    }
    Ok(join_lines(&texts))
}
