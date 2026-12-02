//! STUB for the red run of the LO-4b tests (`lo4b_latin_engine.rs`, `lo4b_latin_factory.rs`,
//! `lo4b_latin_engine_real.rs`). Not for merge: the public API with every body `todo!()`.

#![cfg(feature = "onnx")]

use super::compose::{LineDetector, LineRecognizer};
use crate::onnx::TensorMeta;
use crate::{OcrEngine, OcrEngineFactory};
use image::DynamicImage;
use pc_core::device::Device;
use pc_core::{Language, StageError};
use std::path::Path;

pub const LATIN_INPUT_NAME: &str = "x";
pub const LATIN_OUTPUT_NAME: &str = "fetch_name_0";

#[derive(Debug)]
pub struct LatinDetectorSession {
    _private: (),
}

impl LatinDetectorSession {
    pub fn from_path(_path: &Path) -> Result<Self, StageError> {
        todo!("LO-4b")
    }
    pub fn inputs(&self) -> &[TensorMeta] {
        todo!("LO-4b")
    }
    pub fn outputs(&self) -> &[TensorMeta] {
        todo!("LO-4b")
    }
}

impl LineDetector for LatinDetectorSession {
    fn probability_map(
        &self,
        _input: &[f32],
        _width: u32,
        _height: u32,
    ) -> Result<Vec<f32>, StageError> {
        todo!("LO-4b")
    }
}

#[derive(Debug)]
pub struct LatinRecognizerSession {
    _private: (),
}

impl LatinRecognizerSession {
    pub fn from_path(_path: &Path) -> Result<Self, StageError> {
        todo!("LO-4b")
    }
    pub fn inputs(&self) -> &[TensorMeta] {
        todo!("LO-4b")
    }
    pub fn outputs(&self) -> &[TensorMeta] {
        todo!("LO-4b")
    }
}

impl LineRecognizer for LatinRecognizerSession {
    fn class_scores(&self, _input: &[f32], _width: u32) -> Result<(Vec<f32>, usize), StageError> {
        todo!("LO-4b")
    }
}

#[derive(Debug)]
pub struct LatinOcrEngine {
    _private: (),
}

impl LatinOcrEngine {
    pub fn from_paths(_detector: &Path, _recognizer: &Path) -> Result<Self, StageError> {
        todo!("LO-4b")
    }
    pub fn from_paths_for_device(
        _detector: &Path,
        _recognizer: &Path,
        _device: Device,
    ) -> Result<Self, StageError> {
        todo!("LO-4b")
    }
    pub fn detector(&self) -> &LatinDetectorSession {
        todo!("LO-4b")
    }
    pub fn recognizer(&self) -> &LatinRecognizerSession {
        todo!("LO-4b")
    }
}

impl OcrEngine for LatinOcrEngine {
    fn languages(&self) -> &[Language] {
        todo!("LO-4b")
    }
    fn recognize(&self, _crop: &DynamicImage) -> Result<String, StageError> {
        todo!("LO-4b")
    }
}

pub struct LatinOcrFactory {
    _private: (),
}

impl LatinOcrFactory {
    pub fn new(_engine: LatinOcrEngine) -> Self {
        todo!("LO-4b")
    }
}

impl OcrEngineFactory for LatinOcrFactory {
    fn engine_for(&self, _lang: Option<Language>) -> Option<&dyn OcrEngine> {
        todo!("LO-4b")
    }
}
