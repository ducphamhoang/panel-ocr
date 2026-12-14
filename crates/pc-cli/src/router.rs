//! The balloon router's `clean`-startup seam (spec §16.59, pending ratification; Fable ruling 4).
//!
//! `run_clean` builds the router ONCE, eagerly, before any page, and shares it across the batch
//! through `PipelineCtx::with_router`. Every refusal here is run-fatal (exit 1 before any page):
//! the model file and the build are independent of every image (cookbook rule 4). Per-image
//! router failures (inference, undecodable output) are the pipeline's, not this module's.
//!
//! `ocr` never ROUTES: routing is a cleaning policy (Fable ruling 6, maintainer Q4). Since task SD-3
//! (shared detect, ratification pending; E-R) `ocr --format csv` builds the router anyway, with
//! [`build_report_router`], because its CSV's `kind` column is the router's classification; that
//! build does not depend on the key. `ocr --format txt` never builds or reads it. With the key on,
//! `run_ocr` logs one notice: [`OCR_IGNORES_ROUTER_WARNING`] for txt, [`OCR_CSV_ROUTER_NOTICE`] for
//! csv.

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
/// (no second copy that could drift from what `models download` fetches).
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

/// The one WARN `ocr --format txt` logs when the profile turns the router on (Fable ruling 6 / 9;
/// since task SD-3 scoped to txt, the only `ocr` format that never uses the router).
pub const OCR_IGNORES_ROUTER_WARNING: &str = "`[text_detector] balloon_router = \"lenient\"` is \
ignored by `ocr --format txt`: no block is routed out and the balloon router is not used, so every \
detected block is read";

/// The one WARN `ocr --format csv` logs when the profile turns the router on (task SD-3): the key
/// still filters nothing on `ocr`, but the router IS used, for the `kind` column, so the txt
/// notice's "not used" would be false here.
pub const OCR_CSV_ROUTER_NOTICE: &str = "`[text_detector] balloon_router = \"lenient\"` does not \
filter `ocr`: every detected block is read and listed, and the balloon router only fills the CSV's \
`kind` column (`free_text` marks a block `clean` would leave untouched)";

/// The no-`onnx` refusal of `ocr --format csv` (task SD-3): unlike [`ROUTER_ONNX_UNAVAILABLE`] it
/// does not point at the profile key, which is not why `ocr` needs the router.
#[cfg(not(feature = "onnx"))]
pub const OCR_ROUTER_ONNX_UNAVAILABLE: &str = "the balloon router, which `ocr --format csv` needs \
for its `kind` column, is not available in this build (pc-cli was compiled without the `onnx` \
feature, so ONNX Runtime is not linked in). Rebuild with `--features onnx`, or use \
`ocr --format txt`, which needs no router.";

/// Why a run builds the router; decides only the wording of the refusals (the checks and their
/// order are the same).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RouterNeed {
    /// `clean` with `[text_detector] balloon_router = "lenient"`.
    LenientKey,
    /// `ocr --format csv`: the `kind` column (task SD-3).
    OcrKind,
}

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
///      `panel-ocr models download` (the router is `Requirement::Required` since 2026-12-14);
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
    build_router(cache_root, device, file, RouterNeed::LenientKey).map(Some)
}

/// Build the router `ocr --format csv` needs for its `kind` column (task SD-3; E-R: required,
/// whatever the profile's `balloon_router` key says). The checks and their order are
/// [`build_balloon_router`]'s steps 3-7 (device, file presence naming `panel-ocr models download`,
/// sha256, no-`onnx` refusal, session); every refusal is run-fatal. Only two
/// refusals name `ocr --format txt` as the way to run without a router: the missing-file message
/// (beside the download command) and `OCR_ROUTER_ONNX_UNAVAILABLE`. The others do not: a device
/// refusal carries the device policy's own message, a sha256 mismatch (e.g. a truncated file)
/// names only the download command, and a file-read or session error is passed through as it
/// comes. None of the messages built here names the lenient key.
pub fn build_report_router(
    cache_root: &Path,
    device: Device,
    file: &RouterModelFile,
) -> Result<Box<dyn BalloonRouter>, StageError> {
    build_router(cache_root, device, file, RouterNeed::OcrKind)
}

fn build_router(
    cache_root: &Path,
    device: Device,
    file: &RouterModelFile,
    need: RouterNeed,
) -> Result<Box<dyn BalloonRouter>, StageError> {
    let policy = pc_core::device::resolve(device, pc_core::device::DeviceSupport::compiled())
        .map_err(|refusal| StageError::Model(format!("balloon router: {}", refusal.message())))?;

    let path = crate::paths::models_dir(cache_root).join(file.file_name);
    // The router model is `Requirement::Required` (maintainer decision 2026-12-14, "Router thành
    // required."), so a plain `models download` fetches it, and `clean` / `ocr` fetch it at
    // startup on an ONNX run (`crate::models::ensure_required_models_at_startup`). These refusals
    // stay as defence in depth (a replay-detector run, a startup check that was skipped) and name
    // the plain command: pointing at `--include-optional` for a required model would send the user
    // to a flag they do not need -- the §16.46 item 11(b) precedent in `crate::inpainter`.
    let command = crate::models::models_download_command(Some(cache_root));
    if !path.is_file() {
        return Err(StageError::Model(match need {
            RouterNeed::LenientKey => format!(
                "balloon router model file missing: `{}` (model `{}`, needed because the profile \
                 sets `text_detector.balloon_router = \"lenient\"`); run `{command}`, or set \
                 `balloon_router = \"off\"`",
                path.display(),
                file.name
            ),
            RouterNeed::OcrKind => format!(
                "balloon router model file missing: `{}` (model `{}`, needed because \
                 `ocr --format csv` fills its `kind` column with it); run `{command}`, or use \
                 `ocr --format txt`, which needs no router",
                path.display(),
                file.name
            ),
        }));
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
        Err(StageError::Model(
            match need {
                RouterNeed::LenientKey => ROUTER_ONNX_UNAVAILABLE,
                RouterNeed::OcrKind => OCR_ROUTER_ONNX_UNAVAILABLE,
            }
            .to_string(),
        ))
    }
    #[cfg(feature = "onnx")]
    {
        let _ = need;
        let router =
            pc_detect::router_onnx::OnnxBalloonRouter::from_path_with_policy(&path, &policy)?;
        Ok(Box::new(router))
    }
}
