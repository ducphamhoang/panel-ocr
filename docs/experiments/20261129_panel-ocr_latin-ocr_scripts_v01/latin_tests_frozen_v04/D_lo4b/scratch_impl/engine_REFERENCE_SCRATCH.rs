//! SCRATCH REFERENCE for the LO-4b frozen tests -- a starting point for the implementer, not
//! trusted code, not for merge as is. The ONNX-backed Latin OCR engine (spec §16.57 items 1 and 3).
//!
//! Two `ort` sessions, the PP-OCRv3 mobile line detector and the PP-OCRv5 Latin recogniser, each
//! behind a `Mutex` (ort rc.12's `Session::run` takes `&mut self`; same reason as
//! `crate::onnx::MangaOcrSessions`, DEVIATION(15)), wrapped as the [`LineDetector`] /
//! [`LineRecognizer`] of [`recognize_crop`]. Sessions are built by `crate::onnx::build_session`
//! (the manga-ocr mechanism: Level3 optimisation, intra/inter threads 0, the device policy through
//! `pc_ort::apply_device_policy`, no denormal flush), I/O metadata by `crate::onnx::collect_metas`.
//!
//! Failure classes (§16.57 item 3): run-fatal `StageError::Model` from the constructors (a missing
//! file, an ONNX load failure, an input or output name other than `x` / `fetch_name_0`, a
//! recogniser class dimension other than 838, `device = "cuda"`); per box `StageError::Inference`
//! from [`OcrEngine::recognize`] (an empty crop, a run error, a wrong-size buffer, a non-finite
//! value), every one through [`recognize_crop`].

#![cfg(feature = "onnx")]

use super::charset::LATIN_NUM_CLASSES;
use super::compose::{recognize_crop, LineDetector, LineRecognizer};
use super::params::{FROZEN_DB_PARAMS, REC_HEIGHT};
use crate::onnx::{build_session, collect_metas, ensure_model_file, TensorMeta};
use crate::{OcrEngine, OcrEngineFactory};
use image::DynamicImage;
use ort::{session::Session, value::Tensor};
use pc_core::device::{Device, DevicePolicy};
use pc_core::{Language, StageError};
use std::path::Path;
use std::sync::Mutex;

/// The input name of both official models (measured on the upload bundle with onnxruntime).
pub const LATIN_INPUT_NAME: &str = "x";
/// The output name of both official models.
pub const LATIN_OUTPUT_NAME: &str = "fetch_name_0";

fn lock(session: &Mutex<Session>) -> std::sync::MutexGuard<'_, Session> {
    // Poison recovery: ort rc.12's `Session::run(&mut self)` delegates to `run_inner(&self)`,
    // which only reads the session (cookbook rule 5, same justification as `crate::onnx`).
    session
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn check_names(
    path: &Path,
    what: &str,
    inputs: &[TensorMeta],
    outputs: &[TensorMeta],
) -> Result<(), StageError> {
    let names = |m: &[TensorMeta]| m.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    if names(inputs) != [LATIN_INPUT_NAME] {
        return Err(StageError::Model(format!(
            "{}: the Latin OCR {what} must have exactly one input named `{LATIN_INPUT_NAME}`, found {:?}",
            path.display(),
            names(inputs)
        )));
    }
    if names(outputs) != [LATIN_OUTPUT_NAME] {
        return Err(StageError::Model(format!(
            "{}: the Latin OCR {what} must have exactly one output named `{LATIN_OUTPUT_NAME}`, found {:?}",
            path.display(),
            names(outputs)
        )));
    }
    Ok(())
}

/// The PP-OCRv3 mobile detector session.
#[derive(Debug)]
pub struct LatinDetectorSession {
    session: Mutex<Session>,
    inputs: Vec<TensorMeta>,
    outputs: Vec<TensorMeta>,
}

impl LatinDetectorSession {
    /// Run-fatal on a missing file, a load failure or wrong I/O names (§16.57 item 3).
    pub fn from_path(path: &Path) -> Result<Self, StageError> {
        ensure_model_file(path)?;
        let session = build_session(path, &DevicePolicy::cpu())?;
        let inputs = collect_metas(session.inputs())?;
        let outputs = collect_metas(session.outputs())?;
        check_names(path, "detector", &inputs, &outputs)?;
        Ok(Self {
            session: Mutex::new(session),
            inputs,
            outputs,
        })
    }

    pub fn inputs(&self) -> &[TensorMeta] {
        &self.inputs
    }

    pub fn outputs(&self) -> &[TensorMeta] {
        &self.outputs
    }
}

impl LineDetector for LatinDetectorSession {
    fn probability_map(
        &self,
        input: &[f32],
        width: u32,
        height: u32,
    ) -> Result<Vec<f32>, StageError> {
        let (w, h) = (width as usize, height as usize);
        let tensor = Tensor::<f32>::from_array(([1_usize, 3, h, w], input.to_vec()))
            .map_err(|e| StageError::Inference(format!("Latin detector input tensor: {e}")))?;
        let mut session = lock(&self.session);
        let outputs = session
            .run(ort::inputs![LATIN_INPUT_NAME => tensor])
            .map_err(|e| {
                StageError::Inference(format!("Latin detector session run failed: {e}"))
            })?;
        let output = outputs.get(LATIN_OUTPUT_NAME).ok_or_else(|| {
            StageError::Inference(format!(
                "Latin detector output `{LATIN_OUTPUT_NAME}` missing"
            ))
        })?;
        let (shape, values) = output
            .try_extract_tensor::<f32>()
            .map_err(|e| StageError::Inference(format!("Latin detector output as f32: {e}")))?;
        if shape.to_vec() != [1, 1, h as i64, w as i64] || values.len() != w * h {
            return Err(StageError::Inference(format!(
                "Latin detector map has shape {:?} ({} values), expected [1, 1, {h}, {w}]",
                shape.to_vec(),
                values.len()
            )));
        }
        Ok(values.to_vec())
    }
}

/// The PP-OCRv5 Latin recogniser session.
#[derive(Debug)]
pub struct LatinRecognizerSession {
    session: Mutex<Session>,
    inputs: Vec<TensorMeta>,
    outputs: Vec<TensorMeta>,
}

impl LatinRecognizerSession {
    /// Run-fatal on a missing file, a load failure, wrong I/O names or a class dimension other
    /// than 838 (§16.57 item 3).
    pub fn from_path(path: &Path) -> Result<Self, StageError> {
        ensure_model_file(path)?;
        let session = build_session(path, &DevicePolicy::cpu())?;
        let inputs = collect_metas(session.inputs())?;
        let outputs = collect_metas(session.outputs())?;
        check_names(path, "recogniser", &inputs, &outputs)?;
        let classes = outputs[0].shape.last().copied();
        if outputs[0].shape.len() != 3 || classes != Some(LATIN_NUM_CLASSES as i64) {
            return Err(StageError::Model(format!(
                "{}: the Latin OCR recogniser output `{LATIN_OUTPUT_NAME}` has shape {:?}; its class dimension must be {LATIN_NUM_CLASSES}",
                path.display(),
                outputs[0].shape
            )));
        }
        Ok(Self {
            session: Mutex::new(session),
            inputs,
            outputs,
        })
    }

    pub fn inputs(&self) -> &[TensorMeta] {
        &self.inputs
    }

    pub fn outputs(&self) -> &[TensorMeta] {
        &self.outputs
    }
}

impl LineRecognizer for LatinRecognizerSession {
    fn class_scores(&self, input: &[f32], width: u32) -> Result<(Vec<f32>, usize), StageError> {
        let tensor = Tensor::<f32>::from_array((
            [1_usize, 3, REC_HEIGHT as usize, width as usize],
            input.to_vec(),
        ))
        .map_err(|e| StageError::Inference(format!("Latin recogniser input tensor: {e}")))?;
        let mut session = lock(&self.session);
        let outputs = session
            .run(ort::inputs![LATIN_INPUT_NAME => tensor])
            .map_err(|e| {
                StageError::Inference(format!("Latin recogniser session run failed: {e}"))
            })?;
        let output = outputs.get(LATIN_OUTPUT_NAME).ok_or_else(|| {
            StageError::Inference(format!(
                "Latin recogniser output `{LATIN_OUTPUT_NAME}` missing"
            ))
        })?;
        let (shape, values) = output
            .try_extract_tensor::<f32>()
            .map_err(|e| StageError::Inference(format!("Latin recogniser output as f32: {e}")))?;
        let shape = shape.to_vec();
        if shape.len() != 3 || shape[0] != 1 || shape[2] < 1 {
            return Err(StageError::Inference(format!(
                "Latin recogniser scores have shape {shape:?}, expected [1, time, classes]"
            )));
        }
        Ok((values.to_vec(), shape[2] as usize))
    }
}

/// The Latin OCR engine (§16.57 item 1): CPU only.
#[derive(Debug)]
pub struct LatinOcrEngine {
    detector: LatinDetectorSession,
    recognizer: LatinRecognizerSession,
}

impl LatinOcrEngine {
    pub fn from_paths(detector: &Path, recognizer: &Path) -> Result<Self, StageError> {
        Self::from_paths_for_device(detector, recognizer, Device::Cpu)
    }

    /// `device = "cuda"` is refused, run-fatal, before any file is read (§16.57 item 3; §14 item 7
    /// and §16.22 item 5(c): no silent fallback).
    pub fn from_paths_for_device(
        detector: &Path,
        recognizer: &Path,
        device: Device,
    ) -> Result<Self, StageError> {
        if device != Device::Cpu {
            return Err(StageError::Model(format!(
                "the Latin OCR engine runs on the CPU only; `device = \"{}\"` is not supported with \
                 `ocr_engine = \"latin\"`: set `device = \"cpu\"` under `[general]`",
                device.as_str()
            )));
        }
        ensure_model_file(detector)?;
        ensure_model_file(recognizer)?;
        Ok(Self {
            detector: LatinDetectorSession::from_path(detector)?,
            recognizer: LatinRecognizerSession::from_path(recognizer)?,
        })
    }

    pub fn detector(&self) -> &LatinDetectorSession {
        &self.detector
    }

    pub fn recognizer(&self) -> &LatinRecognizerSession {
        &self.recognizer
    }
}

impl OcrEngine for LatinOcrEngine {
    fn languages(&self) -> &[Language] {
        &[Language::English]
    }

    fn recognize(&self, crop: &DynamicImage) -> Result<String, StageError> {
        recognize_crop(
            &crop.to_rgb8(),
            &self.detector,
            &self.recognizer,
            &FROZEN_DB_PARAMS,
        )
    }
}

/// Routes every box, whatever its language, to the one Latin engine (§16.57 item 2: "a selected
/// Latin engine reads every box").
pub struct LatinOcrFactory {
    engine: LatinOcrEngine,
}

impl LatinOcrFactory {
    pub fn new(engine: LatinOcrEngine) -> Self {
        Self { engine }
    }
}

impl OcrEngineFactory for LatinOcrFactory {
    fn engine_for(&self, _lang: Option<Language>) -> Option<&dyn OcrEngine> {
        Some(&self.engine)
    }
}
