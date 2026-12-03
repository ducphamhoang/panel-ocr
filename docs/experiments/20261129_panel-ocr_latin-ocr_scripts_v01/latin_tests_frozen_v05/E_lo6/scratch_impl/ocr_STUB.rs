//! `--ocr-enabled`'s effect: constructing an `OcrEngineFactory` (spec §16.30/§16.31).

use pc_config::{OcrEngine, Profile};
use pc_core::device::Device;
use pc_core::StageError;
use std::path::Path;
#[cfg(feature = "onnx")]
use std::path::PathBuf;

#[cfg(not(feature = "onnx"))]
pub const ONNX_UNAVAILABLE: &str = "the manga-ocr engine is not available in this build \
(pc-cli was compiled without the `onnx` feature, so the OCR model provisioning and ONNX \
session are not linked in). Rebuild with `--features onnx`, or disable OCR \
(`ocr_enabled = false` in the profile) to run without it.";

// STUB (LO-6 red evidence): the API the frozen tests need, every body `todo!()`, every
// constant empty. NOT the implementation; no DEVIATION marker.
pub const LATIN_CUDA_REFUSAL: &str = "";
#[cfg(not(feature = "onnx"))]
pub const LATIN_ONNX_UNAVAILABLE: &str = "";
pub const CLEAN_LATIN_REFUSAL: &str = "";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LatinModelFile {
    pub file_name: &'static str,
    pub sha256: &'static str,
}

pub const LATIN_DETECTOR_MODEL: LatinModelFile = LatinModelFile {
    file_name: "",
    sha256: "",
};
pub const LATIN_RECOGNIZER_MODEL: LatinModelFile = LatinModelFile {
    file_name: "",
    sha256: "",
};

pub fn check_clean_ocr_engine(_profile: &Profile) -> Result<(), String> {
    todo!()
}

pub fn build_factory_for_engine(
    _cache_root: &Path,
    _device: Device,
    _engine: OcrEngine,
) -> Result<Box<dyn pc_ocr::OcrEngineFactory>, StageError> {
    todo!()
}

#[doc(hidden)]
pub fn build_latin_factory(
    _cache_root: &Path,
    _device: Device,
    _detector: &LatinModelFile,
    _recognizer: &LatinModelFile,
) -> Result<Box<dyn pc_ocr::OcrEngineFactory>, StageError> {
    todo!()
}

/// Build the OCR engine factory. `Err` here is fatal (§5.3) -- construction is eager and
/// image-independent, matching upstream's `MangaOcr()` (constructed once, up front, with
/// no per-image lazy resolution -- unlike the detector, `OcrEngineFactory::engine_for`
/// takes no image path, so there is nothing to bind lazily).
pub fn build_factory(cache_root: &Path) -> Result<Box<dyn pc_ocr::OcrEngineFactory>, StageError> {
    build_factory_for_device(cache_root, Device::Cpu)
}

pub fn build_factory_for_device(
    cache_root: &Path,
    device: Device,
) -> Result<Box<dyn pc_ocr::OcrEngineFactory>, StageError> {
    #[cfg(not(feature = "onnx"))]
    {
        let _ = (cache_root, device);
        Err(StageError::Model(ONNX_UNAVAILABLE.to_string()))
    }
    #[cfg(feature = "onnx")]
    {
        let policy = pc_core::device::resolve(device, pc_core::device::DeviceSupport::compiled())
            .map_err(|refusal| StageError::Model(refusal.message()))?;
        // The resolved policy is deliberately discarded here: OCR's own seam
        // (`MangaOcrSessions::from_paths_for_device`) re-resolves the same requested
        // device itself. This does NOT mirror `pc-detect`'s precedent -- the detector's
        // `pc-cli` seam (`crates/pc-cli/src/detector.rs`) binds and threads its resolved
        // policy through `from_path_with_config_and_policy` rather than discarding it
        // (§16.47 item 5: "`pc-cli` binds the policy it currently discards"). Threading
        // the policy through here instead of re-resolving was left as optional by the
        // GPU-3 G3-B/C implementation brief; re-resolving is correct but independent of
        // the detector's approach, not a mirror of it. GPU-3 removed the OCR
        // `ensure_stage_supports` call -- OCR now has a real CUDA path, so there is no
        // stage check left at this seam.
        let _ = &policy;

        let models_dir = crate::paths::models_dir(cache_root);
        let encoder_path =
            resolve_managed_model(&pc_models::MANGA_OCR_ENCODER, &models_dir, cache_root)?;
        let decoder_path =
            resolve_managed_model(&pc_models::MANGA_OCR_DECODER, &models_dir, cache_root)?;
        let engine = pc_ocr::manga::MangaOcrEngine::from_paths_for_device(
            &encoder_path,
            &decoder_path,
            device,
        )?;
        Ok(Box::new(pc_ocr::manga::MangaOcrFactory::new(engine)))
    }
}

#[cfg(feature = "onnx")]
fn resolve_managed_model(
    spec: &pc_models::ModelSpec,
    models_dir: &Path,
    cache_root: &Path,
) -> Result<PathBuf, StageError> {
    let resolution = pc_models::resolve(spec, models_dir, None)?;
    match resolution {
        pc_models::Resolution::Missing(path) => Err(StageError::Model(format!(
            "managed model is missing at `{}`; run `{}`",
            path.display(),
            crate::models::models_download_command(Some(cache_root))
        ))),
        pc_models::Resolution::Cached(path) => {
            match pc_models::verify_sha256(&path, spec.sha256) {
                Ok(()) => Ok(path),
                Err(pc_models::ModelError::HashMismatch {
                    path,
                    expected,
                    actual,
                }) => Err(StageError::Model(format!(
                    "managed model sha256 mismatch for `{}`: expected {expected}, actual {actual}; run `{}`",
                    path.display(),
                    crate::models::models_download_command(Some(cache_root))
                ))),
                Err(error) => Err(error.into()),
            }
        }
        pc_models::Resolution::Override(_) => {
            unreachable!("managed model resolution never supplies an override")
        }
    }
}

/// Apply the upstream `ocr` report-path overrides from §15.5.
pub fn apply_report_overrides(profile: &mut Profile) {
    profile.preprocessor.ocr_enabled = true;
    profile.preprocessor.ocr_blacklist_pattern = ".*".to_string();
    profile.preprocessor.ocr_max_size = 10_000_000_000;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(feature = "onnx"))]
    #[test]
    fn build_factory_reports_the_verbatim_onnx_unavailable_message() {
        let cache = tempfile::tempdir().unwrap();

        let error = match build_factory(cache.path()) {
            Ok(_) => panic!("the backend is not linked"),
            Err(error) => error,
        };
        match error {
            StageError::Model(message) => assert_eq!(message, ONNX_UNAVAILABLE),
            other => panic!("expected a model error, got {other:?}"),
        }
    }

    #[cfg(feature = "onnx")]
    #[test]
    fn missing_managed_model_names_the_download_command() {
        let cache = tempfile::tempdir().unwrap();

        let error = match build_factory(cache.path()) {
            Ok(_) => panic!("the managed models are absent"),
            Err(error) => error,
        };
        match error {
            StageError::Model(message) => {
                assert!(message.contains("managed model is missing"), "{message}");
                assert!(message.contains("panel-ocr models download"), "{message}");
            }
            other => panic!("expected a model error, got {other:?}"),
        }
    }

    #[test]
    fn report_profile_overrides_disable_report_filtering() {
        let mut profile = Profile::default();

        apply_report_overrides(&mut profile);

        assert_eq!(profile.preprocessor.ocr_blacklist_pattern, ".*");
        assert_eq!(profile.preprocessor.ocr_max_size, 10_000_000_000);
    }

    /// §16.34 item 3 — upstream's `run_ocr` sets **three** overrides
    /// (`pcleaner/main.py:862-868`), and the port set only two: without
    /// `profile.preprocessor.ocr_enabled = true` a profile that disabled OCR makes
    /// `panel-ocr ocr` a second silent-empty-report path (no factory + `ocr_enabled ==
    /// false` means the step-7 pass never runs per §16.8 item 3, `analytics.ocr` stays
    /// `None`, and the run exits 0 having rendered `""`).
    ///
    /// The starting profile sets `ocr_enabled = false` explicitly — `Profile::default()`
    /// already has it `true`, so building from the default would make this pass vacuously
    /// (cookbook rule 1). The `assert!` above `apply_report_overrides` pins that premise.
    ///
    /// What turns this red: the third override being absent, exactly as at `HEAD`.
    #[test]
    fn report_profile_overrides_force_ocr_enabled_back_on() {
        let mut profile = Profile::default();
        profile.preprocessor.ocr_enabled = false;
        assert!(
            !profile.preprocessor.ocr_enabled,
            "premise: this profile disables OCR, so the assertion below can fail"
        );

        apply_report_overrides(&mut profile);

        assert!(
            profile.preprocessor.ocr_enabled,
            "§16.34 item 3: the report path forces ocr_enabled back to true"
        );
    }
}
