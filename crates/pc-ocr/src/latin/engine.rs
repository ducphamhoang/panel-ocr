//! The ONNX-backed Latin OCR engine (spec §16.57 items 1, 2 and 3), behind the `onnx` feature.
//!
//! Two `ort` sessions, the PP-OCRv3 mobile line detector and the PP-OCRv5 Latin recogniser, wrapped
//! as the [`LineDetector`] / [`LineRecognizer`] of [`recognize_crop`], which does everything else
//! (pre-processing, DB post-processing, O1 order, line crops, CTC decode, join). Each session sits
//! behind a `Mutex` because ort rc.12's `Session::run` takes `&mut self`, for the same reason and
//! with the same poison handling as `crate::onnx::MangaOcrSessions`. Sessions are built by the
//! manga-ocr mechanism, `crate::onnx::build_session` (Level3 optimisation, intra/inter threads 0,
//! the device policy through `pc_ort::apply_device_policy`, no denormal flush), always with the CPU
//! policy; their I/O metadata comes from `crate::onnx::collect_metas` and is kept for reporting.
//!
//! Failure classes (§16.57 item 3; cookbook rule 4):
//!
//! * run-fatal, `StageError::Model`, from the constructors: `device = "cuda"`, a missing model
//!   file, an ONNX load failure, an input or output name other than [`LATIN_INPUT_NAME`] /
//!   [`LATIN_OUTPUT_NAME`], a recogniser class dimension other than 838. (Plan choice, PLAN.md D3,
//!   not spec text: a symbolic class dimension is refused too, as it cannot be shown to be 838 at
//!   construction. Item 3's "wrong hash" is not checked here: the CLI checks the model hash before
//!   the engine is built, PLAN.md D1.)
//! * per box, `StageError::Inference`, from [`OcrEngine::recognize`]: an empty crop, an ORT run
//!   error, a buffer of the wrong size, a non-finite value. Every one passes through
//!   [`recognize_crop`], which labels any error of a session wrapper as `Inference`.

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
use std::sync::{Mutex, MutexGuard};

/// The input name of both official models (measured on the upload bundle with onnxruntime).
pub const LATIN_INPUT_NAME: &str = "x";
/// The output name of both official models.
pub const LATIN_OUTPUT_NAME: &str = "fetch_name_0";

/// Lock a session for one run. Poison recovery, justified here and not by precedent: ort rc.12's
/// `Session::run(&mut self)` (`session/mod.rs:212`) delegates to `run_inner(&self)` (`:272-273`),
/// which only reads the session; re-check both when `ort` is bumped. So a
/// panic inside an earlier guard cannot leave it half-updated (cookbook rule 5: a shared resource
/// must not turn one box's failure into a failure of every later box).
fn lock<'a>(session: &'a Mutex<Session>, what: &str) -> MutexGuard<'a, Session> {
    session.lock().unwrap_or_else(|poisoned| {
        tracing::warn!(
            "a previous Latin OCR {what} inference panicked inside the session lock; reusing the session"
        );
        poisoned.into_inner()
    })
}

/// One session file opened and checked: the session and its I/O metadata.
struct Opened {
    session: Session,
    inputs: Vec<TensorMeta>,
    outputs: Vec<TensorMeta>,
}

/// Open `path` on the CPU and check its single input and output names (§16.57 item 3). Every
/// failure is run-fatal `StageError::Model` naming the file.
fn open(path: &Path, what: &str) -> Result<Opened, StageError> {
    ensure_model_file(path)?;
    let session = build_session(path, &DevicePolicy::cpu())?;
    let in_file = |e: StageError| match e {
        StageError::Model(message) => StageError::Model(format!("{}: {message}", path.display())),
        other => other,
    };
    let inputs = collect_metas(session.inputs()).map_err(in_file)?;
    let outputs = collect_metas(session.outputs()).map_err(in_file)?;
    let names = |metas: &[TensorMeta]| metas.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    if names(&inputs) != [LATIN_INPUT_NAME] {
        return Err(StageError::Model(format!(
            "{}: the Latin OCR {what} must have exactly one input named `{LATIN_INPUT_NAME}`, found {:?}",
            path.display(),
            names(&inputs)
        )));
    }
    if names(&outputs) != [LATIN_OUTPUT_NAME] {
        return Err(StageError::Model(format!(
            "{}: the Latin OCR {what} must have exactly one output named `{LATIN_OUTPUT_NAME}`, found {:?}",
            path.display(),
            names(&outputs)
        )));
    }
    Ok(Opened {
        session,
        inputs,
        outputs,
    })
}

/// The PP-OCRv3 mobile line detector session.
#[derive(Debug)]
pub struct LatinDetectorSession {
    session: Mutex<Session>,
    inputs: Vec<TensorMeta>,
    outputs: Vec<TensorMeta>,
}

impl LatinDetectorSession {
    /// Run-fatal (`StageError::Model`) on a missing file, an ONNX load failure or wrong I/O names
    /// (§16.57 item 3).
    pub fn from_path(path: &Path) -> Result<Self, StageError> {
        let opened = open(path, "detector")?;
        Ok(Self {
            session: Mutex::new(opened.session),
            inputs: opened.inputs,
            outputs: opened.outputs,
        })
    }

    /// The input metadata as the session reports it (symbolic dimensions as -1).
    pub fn inputs(&self) -> &[TensorMeta] {
        &self.inputs
    }

    /// The output metadata as the session reports it (symbolic dimensions as -1).
    pub fn outputs(&self) -> &[TensorMeta] {
        &self.outputs
    }
}

impl LineDetector for LatinDetectorSession {
    /// `input` is NCHW `[1, 3, height, width]`; the reply is the row-major `[height, width]` map,
    /// which the model must return as `[1, 1, height, width]`.
    fn probability_map(
        &self,
        input: &[f32],
        width: u32,
        height: u32,
    ) -> Result<Vec<f32>, StageError> {
        let (w, h) = (width as usize, height as usize);
        let tensor = Tensor::<f32>::from_array(([1_usize, 3, h, w], input.to_vec()))
            .map_err(|e| StageError::Inference(format!("Latin detector input tensor: {e}")))?;
        let (shape, values) = {
            let mut session = lock(&self.session, "detector");
            let outputs = session
                .run(ort::inputs![LATIN_INPUT_NAME => tensor])
                .map_err(|e| StageError::Inference(format!("Latin detector run failed: {e}")))?;
            let output = outputs.get(LATIN_OUTPUT_NAME).ok_or_else(|| {
                StageError::Inference(format!(
                    "Latin detector output `{LATIN_OUTPUT_NAME}` missing"
                ))
            })?;
            let (shape, values) = output.try_extract_tensor::<f32>().map_err(|e| {
                StageError::Inference(format!("Latin detector output is not f32: {e}"))
            })?;
            (shape.to_vec(), values.to_vec())
        };
        if shape != [1, 1, h as i64, w as i64] || values.len() != w * h {
            return Err(StageError::Inference(format!(
                "Latin detector map has shape {shape:?} ({} values), expected [1, 1, {h}, {w}]",
                values.len()
            )));
        }
        Ok(values)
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
    /// Run-fatal (`StageError::Model`) on a missing file, an ONNX load failure, wrong I/O names, or
    /// an output that is not rank 3 with a static last (class) dimension of 838 (§16.57 item 3).
    pub fn from_path(path: &Path) -> Result<Self, StageError> {
        let opened = open(path, "recogniser")?;
        let shape = &opened.outputs[0].shape;
        if shape.len() != 3 || shape[2] != LATIN_NUM_CLASSES as i64 {
            return Err(StageError::Model(format!(
                "{}: the Latin OCR recogniser output `{LATIN_OUTPUT_NAME}` has shape {shape:?} \
                 (-1 = symbolic); expected [batch, time, {LATIN_NUM_CLASSES}] with a fixed class \
                 dimension of {LATIN_NUM_CLASSES}",
                path.display()
            )));
        }
        Ok(Self {
            session: Mutex::new(opened.session),
            inputs: opened.inputs,
            outputs: opened.outputs,
        })
    }

    /// The input metadata as the session reports it (symbolic dimensions as -1).
    pub fn inputs(&self) -> &[TensorMeta] {
        &self.inputs
    }

    /// The output metadata as the session reports it (symbolic dimensions as -1).
    pub fn outputs(&self) -> &[TensorMeta] {
        &self.outputs
    }
}

impl LineRecognizer for LatinRecognizerSession {
    /// `input` is NCHW `[1, 3, 48, width]`; the reply is the row-major `[time, classes]` buffer and
    /// `classes`, from a `[1, time, classes]` output. The class count and the row completeness are
    /// checked again by the decode in [`recognize_crop`].
    fn class_scores(&self, input: &[f32], width: u32) -> Result<(Vec<f32>, usize), StageError> {
        let tensor = Tensor::<f32>::from_array((
            [1_usize, 3, REC_HEIGHT as usize, width as usize],
            input.to_vec(),
        ))
        .map_err(|e| StageError::Inference(format!("Latin recogniser input tensor: {e}")))?;
        let (shape, values) = {
            let mut session = lock(&self.session, "recogniser");
            let outputs = session
                .run(ort::inputs![LATIN_INPUT_NAME => tensor])
                .map_err(|e| StageError::Inference(format!("Latin recogniser run failed: {e}")))?;
            let output = outputs.get(LATIN_OUTPUT_NAME).ok_or_else(|| {
                StageError::Inference(format!(
                    "Latin recogniser output `{LATIN_OUTPUT_NAME}` missing"
                ))
            })?;
            let (shape, values) = output.try_extract_tensor::<f32>().map_err(|e| {
                StageError::Inference(format!("Latin recogniser output is not f32: {e}"))
            })?;
            (shape.to_vec(), values.to_vec())
        };
        let classes = match shape.as_slice() {
            [1, _, classes] => usize::try_from(*classes).ok().filter(|&c| c >= 1),
            _ => None,
        }
        .ok_or_else(|| {
            StageError::Inference(format!(
                "Latin recogniser scores have shape {shape:?}, expected [1, time, classes]"
            ))
        })?;
        Ok((values, classes))
    }
}

/// The Latin OCR engine (§16.57 item 1): CPU only, the frozen detector settings.
#[derive(Debug)]
pub struct LatinOcrEngine {
    detector: LatinDetectorSession,
    recognizer: LatinRecognizerSession,
}

impl LatinOcrEngine {
    /// [`Self::from_paths_for_device`] on the CPU.
    pub fn from_paths(detector: &Path, recognizer: &Path) -> Result<Self, StageError> {
        Self::from_paths_for_device(detector, recognizer, Device::Cpu)
    }

    /// Build both sessions. Run-fatal (`StageError::Model`): `device = "cuda"`, refused before any
    /// file is touched and whatever the build's features (§16.57 item 3; no silent fallback,
    /// §16.22 item 5(c)); then a missing file (both paths are checked before any ONNX load, so a
    /// missing recogniser is not hidden behind a bad detector); then each session's own checks.
    pub fn from_paths_for_device(
        detector: &Path,
        recognizer: &Path,
        device: Device,
    ) -> Result<Self, StageError> {
        match device {
            Device::Cpu => {}
            Device::Cuda => {
                return Err(StageError::Model(format!(
                    "the Latin OCR engine runs on the CPU only: `device = \"{}\"` is not \
                     supported with the Latin engine; set `device = \"cpu\"`",
                    device.as_str()
                )));
            }
        }
        ensure_model_file(detector)?;
        ensure_model_file(recognizer)?;
        Ok(Self {
            detector: LatinDetectorSession::from_path(detector)?,
            recognizer: LatinRecognizerSession::from_path(recognizer)?,
        })
    }

    /// The detector session (for its I/O metadata).
    pub fn detector(&self) -> &LatinDetectorSession {
        &self.detector
    }

    /// The recogniser session (for its I/O metadata).
    pub fn recognizer(&self) -> &LatinRecognizerSession {
        &self.recognizer
    }
}

impl OcrEngine for LatinOcrEngine {
    /// Advisory only (the factory routes): the one Latin-script value of [`Language`].
    fn languages(&self) -> &[Language] {
        &[Language::English]
    }

    /// The crop as RGB (alpha dropped, as the reference's `convert("RGB")`), read with the frozen
    /// detector settings.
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
#[derive(Debug)]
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
