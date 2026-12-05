//! The balloon router's `clean`-startup seam (spec §16.59, pending ratification; Fable ruling 4).
//!
//! `run_clean` builds the router ONCE, eagerly, before any page, and shares it across the batch
//! through `PipelineCtx::with_router`. Every refusal here is run-fatal (exit 1 before any page):
//! the model file and the build are independent of every image (cookbook rule 4). Per-image
//! router failures (inference, undecodable output) are the pipeline's, not this module's.
//!
//! `ocr` never builds a router: routing is a cleaning policy (Fable ruling 6, maintainer Q4); with
//! the key on, `run_ocr` logs [`OCR_IGNORES_ROUTER_WARNING`] once.

use pc_config::BalloonRouterMode;
use pc_core::device::Device;
use pc_core::StageError;
use pc_detect::router::BalloonRouter;
use std::path::Path;

/// One router model file, resolved BY NAME in the managed models directory and checked against
/// its sha256: the three fields of the registry entry this seam reads. Its own type (the
/// `LatinModelFile` pattern in `ocr.rs`) so the success path can be tested with a toy graph whose
/// digest is not the production one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RouterModelFile {
    /// Registry name, as `models verify` / `models path` print it.
    pub name: &'static str,
    /// File name in the managed models directory.
    pub file_name: &'static str,
    /// Pinned sha256 (lowercase hex).
    pub sha256: &'static str,
}

/// The production router model: [`pc_models::BALLOON_TEXT_ROUTER`]'s name, file name and digest
/// (no second copy that could drift from what `models download --include-optional` fetches).
pub const BALLOON_ROUTER_MODEL: RouterModelFile = RouterModelFile {
    name: pc_models::BALLOON_TEXT_ROUTER.name,
    file_name: pc_models::BALLOON_TEXT_ROUTER.file_name,
    sha256: pc_models::BALLOON_TEXT_ROUTER.sha256,
};

/// The router's own no-`onnx` refusal (mirrors `ocr::LATIN_ONNX_UNAVAILABLE`). Returned only
/// after the file passed its presence and digest checks (Fable ruling 4's order), so a user is
/// first told about the file they can fix without rebuilding.
#[cfg(not(feature = "onnx"))]
pub const ROUTER_ONNX_UNAVAILABLE: &str = "the balloon router (`[text_detector] balloon_router = \
\"lenient\"`) is not available in this build (pc-cli was compiled without the `onnx` feature, so \
ONNX Runtime is not linked in). Rebuild with `--features onnx`, or set `balloon_router = \"off\"` \
in the profile to run without it.";

/// The one WARN `ocr` logs when the profile turns the router on (Fable ruling 6 / 9).
pub const OCR_IGNORES_ROUTER_WARNING: &str = "`[text_detector] balloon_router = \"lenient\"` is \
ignored by `ocr`: the balloon router applies to `clean` only, so every detected block is read";

/// The one WARN `clean` logs when the key is `lenient` but the run skips preprocessing
/// (`--skip-preprocess`, or `--skip-mask` which implies it): [`build_balloon_router`] builds
/// nothing there, so the cached blocks are used unrouted (T6 fix round, review F7b, Orchestrator
/// ruling "WARN only"; §16.59 pending ratification). No behaviour change, only the notice.
pub const PREPROCESS_SKIPPED_ROUTER_WARNING: &str = "balloon_router is lenient but this run skips \
preprocess; blocks in the cache are used as they are (routing is not applied)";

/// Build the router a `clean` run needs, or `None` when it cannot route.
///
/// Order (Fable ruling 4; every refusal run-fatal `StageError::Model`, before any page):
///   1. `mode == Off` -> `None`; nothing is resolved, not even the device, and the cache is not
///      touched (proposal: "key off = no model read").
///   2. `preprocess_skipped` (the NORMALISED skip flags: `--skip-preprocess`, or `--skip-mask`
///      which implies it) -> `None`: the run resumes after the routing step and must not be
///      blocked by a model it will never read (§16.19 item 1's ground). `--skip-text-detection`
///      alone is NOT a skip here: the router runs on the cached `#raw.json` blocks (ruling 1).
///   3. the device policy (`[general] device`, `pc_core::device::resolve`);
///   4. file presence in the managed models directory, naming the file and
///      `panel-ocr models download --include-optional`;
///   5. sha256 against `file.sha256` (`expected` / `actual`, the existing runtime convention; the
///      size check stays `models verify`'s, as for every other model at run time);
///   6. a build without `onnx` -> [`ROUTER_ONNX_UNAVAILABLE`];
///   7. session construction (`OnnxBalloonRouter::from_path_with_policy`: load, I/O names,
///      execution provider).
pub fn build_balloon_router(
    mode: BalloonRouterMode,
    preprocess_skipped: bool,
    cache_root: &Path,
    device: Device,
    file: &RouterModelFile,
) -> Result<Option<Box<dyn BalloonRouter>>, StageError> {
    if mode == BalloonRouterMode::Off || preprocess_skipped {
        return Ok(None);
    }
    let policy = pc_core::device::resolve(device, pc_core::device::DeviceSupport::compiled())
        .map_err(|refusal| StageError::Model(format!("balloon router: {}", refusal.message())))?;

    let path = crate::paths::models_dir(cache_root).join(file.file_name);
    let command = crate::models::models_download_optional_command(Some(cache_root));
    if !path.is_file() {
        return Err(StageError::Model(format!(
            "balloon router model file missing: `{}` (model `{}`, needed because the profile sets \
             `text_detector.balloon_router = \"lenient\"`); run `{command}`, or set \
             `balloon_router = \"off\"`",
            path.display(),
            file.name
        )));
    }
    match pc_models::verify_sha256(&path, file.sha256) {
        Ok(()) => {}
        Err(pc_models::ModelError::HashMismatch {
            path,
            expected,
            actual,
        }) => {
            return Err(StageError::Model(format!(
                "balloon router model sha256 mismatch for `{}` (model `{}`): expected {expected}, \
                 actual {actual}; run `{command}`",
                path.display(),
                file.name
            )))
        }
        Err(error) => return Err(error.into()),
    }

    #[cfg(not(feature = "onnx"))]
    {
        let _ = policy;
        Err(StageError::Model(ROUTER_ONNX_UNAVAILABLE.to_string()))
    }
    #[cfg(feature = "onnx")]
    {
        let router =
            pc_detect::router_onnx::OnnxBalloonRouter::from_path_with_policy(&path, &policy)?;
        Ok(Some(Box::new(router)))
    }
}
