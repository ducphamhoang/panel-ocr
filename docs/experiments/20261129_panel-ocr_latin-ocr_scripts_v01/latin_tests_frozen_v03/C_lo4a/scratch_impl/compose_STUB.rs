//! STUB for the red run of tests/lo4_latin_compose.rs (LO-4a). Not for merge.

use super::params::DbParams;
use image::RgbImage;
use pc_core::StageError;

pub trait LineDetector {
    fn probability_map(
        &self,
        input: &[f32],
        width: u32,
        height: u32,
    ) -> Result<Vec<f32>, StageError>;
}

pub trait LineRecognizer {
    fn class_scores(&self, input: &[f32], width: u32) -> Result<(Vec<f32>, usize), StageError>;
}

pub fn recognize_crop(
    _crop: &RgbImage,
    _detector: &impl LineDetector,
    _recogniser: &impl LineRecognizer,
    _params: &DbParams,
) -> Result<String, StageError> {
    todo!("LO-4a")
}
