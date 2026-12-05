//! §16.59 (pending ratification) -- the balloon router's ONNX Runtime session (task T3), behind
//! the `onnx` feature.
//!
//! [`OnnxBalloonRouter`] implements [`BalloonRouter`] for the pinned model
//! (`ogkalu/comic-text-and-bubble-detector`, `detector.onnx`): [`router_input`] builds `images`
//! (`[1,3,640,640]`, planar RGB `/ 255`) and `orig_target_sizes` (`[[W, H]]` of the image), one
//! `Session::run`, then [`decode_router_outputs`] turns `labels` / `boxes` / `scores` into
//! detections in the image's own pixel coordinates.
//!
//! Session (Fable ruling 5): `Session::builder()`, the device policy through
//! [`pc_ort::apply_device_policy`] (so it follows `[general] device`; NOT measured on CUDA),
//! `GraphOptimizationLevel::Level3`, intra/inter threads 0, then `commit_from_file`. **No
//! `with_flush_to_zero()` and no `DenormalFlushGuard`**: the router is built on the caller's
//! thread, and a flushing session that happened to be the process's first would set FTZ/DAZ on
//! that thread for good through ONNX Runtime's process-wide `call_once` (§16.52 item 1), breaking
//! §16.52 item 3(b) ("no `ort` call may leave the calling thread's MXCSR changed"). Pinned by
//! `tests/br6_router_mxcsr.rs`.
//!
//! Failure classes (cookbook rule 4, declared here, not inferred from a signature):
//!
//! * run-fatal, `StageError::Model` naming the file, from [`OnnxBalloonRouter::from_path_with_policy`]:
//!   a missing or non-regular model file (checked before any ONNX Runtime use), a builder or
//!   execution-provider failure, a load failure, input names other than exactly
//!   [`ROUTER_IMAGE_INPUT`] and [`ROUTER_SIZE_INPUT`], output names other than exactly
//!   [`ROUTER_OUTPUTS`];
//! * per image, `StageError::Inference`, from [`BalloonRouter::detect_balloons`]: a tensor that
//!   cannot be built, an ONNX Runtime run error, a missing output or one of the wrong element type,
//!   and every refusal of [`decode_router_outputs`] (lengths, label outside `0..=2`, non-finite).

use crate::onnx::ensure_model_file;
use crate::router::{
    decode_router_outputs, router_input, BalloonDetection, BalloonRouter, ROUTER_INPUT_SIZE,
};
use image::RgbImage;
use ort::{
    session::{builder::GraphOptimizationLevel, Session},
    value::Tensor,
};
use pc_core::device::DevicePolicy;
use pc_core::StageError;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

/// The model's image input.
pub const ROUTER_IMAGE_INPUT: &str = "images";
/// The model's size input, `[[W, H]]`.
pub const ROUTER_SIZE_INPUT: &str = "orig_target_sizes";
/// The model's three outputs, in the order [`decode_router_outputs`] takes them.
pub const ROUTER_OUTPUTS: [&str; 3] = ["labels", "boxes", "scores"];

/// The balloon router's ONNX Runtime session.
#[derive(Debug)]
pub struct OnnxBalloonRouter {
    session: Mutex<Session>,
}

impl OnnxBalloonRouter {
    /// Build the session for `path` on `policy`'s device. Every failure is run-fatal
    /// [`StageError::Model`] naming the file (see the module docs for the list).
    pub fn from_path_with_policy(path: &Path, policy: &DevicePolicy) -> Result<Self, StageError> {
        ensure_model_file(path)?;
        let configure = |error: &dyn std::fmt::Display| {
            StageError::Model(format!(
                "failed to configure the balloon router session for {}: {error}",
                path.display()
            ))
        };
        let mut builder = Session::builder().map_err(|e| configure(&e))?;
        builder = pc_ort::apply_device_policy(builder, policy).map_err(|error| match error {
            StageError::Model(message) => {
                StageError::Model(format!("balloon router {}: {message}", path.display()))
            }
            other => other,
        })?;
        builder = builder
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| configure(&e))?;
        builder = builder.with_intra_threads(0).map_err(|e| configure(&e))?;
        builder = builder.with_inter_threads(0).map_err(|e| configure(&e))?;
        let session = builder.commit_from_file(path).map_err(|error| {
            StageError::Model(format!(
                "failed to load the balloon router model {}: {error}",
                path.display()
            ))
        })?;
        check_names(
            path,
            "input",
            session.inputs().iter().map(|outlet| outlet.name()),
            &[ROUTER_IMAGE_INPUT, ROUTER_SIZE_INPUT],
        )?;
        check_names(
            path,
            "output",
            session.outputs().iter().map(|outlet| outlet.name()),
            &ROUTER_OUTPUTS,
        )?;
        Ok(Self {
            session: Mutex::new(session),
        })
    }

    /// Lock the session for one run. Poison recovery, justified here and not by precedent: ort
    /// rc.12's `Session::run(&mut self)` (`session/mod.rs:212`) delegates to `run_inner(&self)`
    /// (`:272-273`), which only reads the session; re-check both when `ort` is bumped. So a panic
    /// inside an earlier guard cannot leave it half-updated (cookbook rule 5: one page's failure
    /// must not become a failure of every later page).
    fn lock(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(|poisoned| {
            tracing::warn!(
                "a previous balloon router inference panicked inside the session lock; reusing the session"
            );
            poisoned.into_inner()
        })
    }
}

/// Refuse a session whose input or output names are not exactly `expected` (as a set: tensors are
/// bound and fetched by name).
fn check_names<'a>(
    path: &Path,
    what: &str,
    found: impl Iterator<Item = &'a str>,
    expected: &[&str],
) -> Result<(), StageError> {
    let found = found.map(str::to_owned).collect::<Vec<_>>();
    let found_set = found.iter().map(String::as_str).collect::<BTreeSet<_>>();
    let expected_set = expected.iter().copied().collect::<BTreeSet<_>>();
    if found.len() == expected.len() && found_set == expected_set {
        return Ok(());
    }
    let expected_list = expected
        .iter()
        .map(|name| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(", ");
    Err(StageError::Model(format!(
        "{}: the balloon router model must have exactly the {what}s {expected_list}, found {found:?}",
        path.display()
    )))
}

impl BalloonRouter for OnnxBalloonRouter {
    fn detect_balloons(&self, image: &RgbImage) -> Result<Vec<BalloonDetection>, StageError> {
        let input = router_input(image);
        let side = ROUTER_INPUT_SIZE as usize;
        let images = Tensor::<f32>::from_array(([1_usize, 3, side, side], input.images))
            .map_err(|e| StageError::Inference(format!("balloon router `images` tensor: {e}")))?;
        let sizes = Tensor::<i64>::from_array(([1_usize, 2], input.orig_target_size.to_vec()))
            .map_err(|e| {
                StageError::Inference(format!("balloon router `orig_target_sizes` tensor: {e}"))
            })?;
        // Hold the lock only for the run and the copy-out (cookbook rule 5); decode outside.
        let (labels, boxes, scores) = {
            let mut session = self.lock();
            let outputs = session
                .run(ort::inputs![ROUTER_IMAGE_INPUT => images, ROUTER_SIZE_INPUT => sizes])
                .map_err(|e| StageError::Inference(format!("balloon router run failed: {e}")))?;
            let output = |name: &str| {
                outputs.get(name).ok_or_else(|| {
                    StageError::Inference(format!("balloon router output `{name}` missing"))
                })
            };
            let [labels_name, boxes_name, scores_name] = ROUTER_OUTPUTS;
            let labels = output(labels_name)?
                .try_extract_tensor::<i64>()
                .map_err(|e| {
                    StageError::Inference(format!("balloon router `labels` is not i64: {e}"))
                })?
                .1
                .to_vec();
            let boxes = output(boxes_name)?
                .try_extract_tensor::<f32>()
                .map_err(|e| {
                    StageError::Inference(format!("balloon router `boxes` is not f32: {e}"))
                })?
                .1
                .to_vec();
            let scores = output(scores_name)?
                .try_extract_tensor::<f32>()
                .map_err(|e| {
                    StageError::Inference(format!("balloon router `scores` is not f32: {e}"))
                })?
                .1
                .to_vec();
            (labels, boxes, scores)
        };
        decode_router_outputs(&labels, &boxes, &scores)
    }
}
