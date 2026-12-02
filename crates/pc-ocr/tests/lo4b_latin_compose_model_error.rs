//! Task LO-4b -- closes the gap the LO-4a review recorded: no test sent a NON-`Inference` error
//! through `pc_ocr::latin::compose::recognize_crop` (a mutant that passed such errors through
//! unchanged survived). Spec §16.57 item 3: an ORT run error is "per box and fail-open"; cookbook
//! rule 4: fatality is declared, not inferred from the variant, and `recognize_crop` takes the image,
//! so whatever a session wrapper returns from a run is a per-box error. A wrapper that reported a
//! run failure as `StageError::Model` (the variant of the RUN-FATAL construction errors) must not
//! turn one bad box into something a caller could read as run-fatal.
//!
//! Model-free, no `onnx` feature: scripted runners, as in `lo4_latin_compose.rs`. These tests pin
//! behaviour the merged LO-4a code already has; they are expected GREEN on the current tree and
//! RED under the mutant "pass non-Inference errors through" (evidence: `mutations.txt`).
//!
//! FROZEN once committed (CLAUDE.md step 2).

use image::{Rgb, RgbImage};
use pc_core::StageError;
use pc_ocr::latin::compose::{recognize_crop, LineDetector, LineRecognizer};
use pc_ocr::latin::params::FROZEN_DB_PARAMS;

const MODEL_FAILURE: &str = "scripted run failure reported as a model error";

/// Fails every call with the given error (built fresh per call: `StageError` is not `Clone`).
struct FailingDetector(fn() -> StageError);

impl LineDetector for FailingDetector {
    fn probability_map(&self, _: &[f32], _: u32, _: u32) -> Result<Vec<f32>, StageError> {
        Err((self.0)())
    }
}

/// One full-map line: every map value 0.9 except a 2-value border, so exactly one box is kept
/// (the same shape as LO-4a's `one` case: a painted rectangle well inside the map).
struct OneLineDetector;

impl LineDetector for OneLineDetector {
    fn probability_map(&self, _: &[f32], width: u32, height: u32) -> Result<Vec<f32>, StageError> {
        let (w, h) = (width as usize, height as usize);
        let mut map = vec![0.0_f32; w * h];
        // the LO-4a `one` case's rectangle (map columns 100..220, rows 56..72) on a 120 x 24 crop
        for y in 56..72.min(h) {
            for x in 100..220.min(w) {
                map[y * w + x] = 0.9;
            }
        }
        Ok(map)
    }
}

struct FailingRecogniser(fn() -> StageError);

impl LineRecognizer for FailingRecogniser {
    fn class_scores(&self, _: &[f32], _: u32) -> Result<(Vec<f32>, usize), StageError> {
        Err((self.0)())
    }
}

/// Never called in these tests; panics if it is.
struct UnreachableRecogniser;

impl LineRecognizer for UnreachableRecogniser {
    fn class_scores(&self, _: &[f32], _: u32) -> Result<(Vec<f32>, usize), StageError> {
        panic!("the recogniser must not run after the detector failed")
    }
}

fn crop() -> RgbImage {
    RgbImage::from_pixel(120, 24, Rgb([200, 200, 200]))
}

fn per_box_message(result: Result<String, StageError>) -> String {
    match result {
        Err(StageError::Inference(message)) => message,
        other => panic!("expected a per-box StageError::Inference, got {other:?}"),
    }
}

/// A detector run failure reported as `StageError::Model` comes out of `recognize_crop` as a per-box
/// `StageError::Inference` that still carries the original message.
#[test]
fn a_model_error_from_the_detector_run_is_relabelled_as_a_per_box_inference_error() {
    let message = per_box_message(recognize_crop(
        &crop(),
        &FailingDetector(|| StageError::Model(MODEL_FAILURE.into())),
        &UnreachableRecogniser,
        &FROZEN_DB_PARAMS,
    ));
    assert!(message.contains(MODEL_FAILURE), "{message}");
}

/// The same for the recogniser run: one kept line, its recogniser call fails with
/// `StageError::Model`, the box fails with `StageError::Inference` carrying the message.
#[test]
fn a_model_error_from_the_recogniser_run_is_relabelled_as_a_per_box_inference_error() {
    let message = per_box_message(recognize_crop(
        &crop(),
        &OneLineDetector,
        &FailingRecogniser(|| StageError::Model(MODEL_FAILURE.into())),
        &FROZEN_DB_PARAMS,
    ));
    assert!(message.contains(MODEL_FAILURE), "{message}");
}

/// A third variant, `InvalidInput`, from the detector run: also per box (the relabelling is not
/// special-cased to `Model`).
#[test]
fn an_invalid_input_error_from_the_detector_run_is_relabelled_as_a_per_box_inference_error() {
    let message = per_box_message(recognize_crop(
        &crop(),
        &FailingDetector(|| StageError::InvalidInput(MODEL_FAILURE.into())),
        &UnreachableRecogniser,
        &FROZEN_DB_PARAMS,
    ));
    assert!(message.contains(MODEL_FAILURE), "{message}");
}
