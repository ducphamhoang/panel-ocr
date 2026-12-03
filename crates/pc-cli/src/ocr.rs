//! `--ocr-enabled`'s effect: constructing an `OcrEngineFactory` (spec §16.30/§16.31), for the
//! engine `[preprocessor] ocr_engine` selects (spec §16.57 item 2).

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

/// The Latin engine's refusal of any device other than the CPU (spec §16.57 item 3; §16.22 item
/// 5(c): no silent fallback to the CPU). Returned before any model file is looked at, in every
/// build, and before `pc_core::device::resolve` (whose not-compiled-in refusal never names the
/// Latin engine).
pub const LATIN_CUDA_REFUSAL: &str = "the Latin OCR engine (`[preprocessor] ocr_engine = \
\"latin\"`) runs on the CPU only: `device = \"cuda\"` is not supported with it and is not \
silently replaced by the CPU (spec §16.57 item 3). Set `device = \"cpu\"` under `[general]` in \
the profile, or `ocr_engine = \"manga_ocr\"`.";

/// The Latin engine's own no-`onnx` message (PLAN D7; every "PLAN Dn" below is
/// `docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/latin_tests_frozen_v05/PLAN.md`; D6 and
/// D12 are ruled in spec §16.58 items 3 and 4): [`ONNX_UNAVAILABLE`] names manga-ocr,
/// which is not what a Latin profile selected.
#[cfg(not(feature = "onnx"))]
pub const LATIN_ONNX_UNAVAILABLE: &str = "the Latin OCR engine (`[preprocessor] ocr_engine = \
\"latin\"`) is not available in this build (pc-cli was compiled without the `onnx` feature, so \
ONNX Runtime is not linked in). Rebuild with `--features onnx`, or disable OCR \
(`ocr_enabled = false` in the profile) to run without it.";

/// `clean`'s refusal of the Latin engine while OCR is on. §16.57 item 9 leaves open whether
/// `clean` uses the Latin engine, and §14 item 7 forbids an opt-in setting silently behaving
/// differently, so `clean` neither uses it nor silently substitutes manga-ocr. Ruled by the
/// maintainer in spec §16.58 item 3 (the v05 plan's D6, option (B)); item 9 stays open.
pub const CLEAN_LATIN_REFUSAL: &str = "`clean` does not use the Latin OCR engine: whether it \
should is not decided yet (spec §16.57 item 9), and it does not silently read the boxes with \
manga-ocr instead. The profile sets `[preprocessor] ocr_engine = \"latin\"` with \
`ocr_enabled = true`; for `clean`, set `ocr_engine = \"manga_ocr\"` or `ocr_enabled = false` \
(the `ocr` command does use the Latin engine).";

/// One Latin model file, resolved BY NAME in the models directory and checked against its sha256
/// (spec §16.57 items 3 and 4). Deliberately not a `pc_models::ModelSpec`: the two files are not
/// registry entries yet, and a `ModelSpec` outside `pc_models::ALL` is what §16.57 item 10 /
/// §16.38 item 19(a) reject (PLAN D1; the interim window is accepted in spec §16.58 item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LatinModelFile {
    pub file_name: &'static str,
    pub sha256: &'static str,
}

// The ONE place pc-cli holds the two Latin model names and digests (PLAN D1). The registry task
// replaces these two initialisers with the `pc_models` entries' fields and deletes the interim
// sentence of the missing-file message in `build_latin_factory`.
/// The PP-OCRv3 mobile line detector (spec §16.57 item 4; the upload bundle's `SHA256SUMS`).
pub const LATIN_DETECTOR_MODEL: LatinModelFile = LatinModelFile {
    file_name: "PP-OCRv3_mobile_det.onnx",
    sha256: "803077781e618a57491d288d7c19454aeb2025b04f4f51dfa78a8811d6b33512",
};
/// The PP-OCRv5 Latin recogniser (spec §16.57 item 4; the upload bundle's `SHA256SUMS`).
pub const LATIN_RECOGNIZER_MODEL: LatinModelFile = LatinModelFile {
    file_name: "latin_PP-OCRv5_mobile_rec.onnx",
    sha256: "81296a50560c324fc698ec3885551124fbaada5bff2f967b4a0993b01a163c5c",
};

/// `clean` with the Latin engine and OCR on is refused at startup, before any model lookup and
/// any page ([`CLEAN_LATIN_REFUSAL`]; spec §16.58 item 3). With OCR off no engine is built,
/// so the key changes nothing and `clean` runs.
pub fn check_clean_ocr_engine(profile: &Profile) -> Result<(), String> {
    if profile.preprocessor.ocr_enabled && profile.preprocessor.ocr_engine == OcrEngine::Latin {
        return Err(CLEAN_LATIN_REFUSAL.to_string());
    }
    Ok(())
}

// DEVIATION(33) (§14 item 33; §16.57 items 2 and 9): the OCR engine dispatch. Upstream has no
// Latin engine; the default `OcrEngine::MangaOcr` takes exactly the pre-existing manga-ocr path
// (upstream's behaviour with Tesseract off), and `OcrEngine::Latin` the opt-in Latin engine.
/// Build the OCR factory for the profile's `[preprocessor] ocr_engine` (spec §16.57 item 2).
/// `Err` is run-fatal (§16.57 item 3), before any page.
pub fn build_factory_for_engine(
    cache_root: &Path,
    device: Device,
    engine: OcrEngine,
) -> Result<Box<dyn pc_ocr::OcrEngineFactory>, StageError> {
    match engine {
        OcrEngine::MangaOcr => build_factory_for_device(cache_root, device),
        OcrEngine::Latin => build_latin_factory(
            cache_root,
            device,
            &LATIN_DETECTOR_MODEL,
            &LATIN_RECOGNIZER_MODEL,
        ),
    }
}

/// The Latin branch of [`build_factory_for_engine`] with the two files injectable, so the success
/// path can be tested with toy models whose digests are not the production ones (PLAN D2).
///
/// Order (PLAN D3), every refusal run-fatal (`StageError::Model`): the device; the build's
/// features; the presence of BOTH files (every missing one named, so a bad detector does not
/// hide a missing recogniser); the sha256 of BOTH files (every mismatch named with `expected` and
/// `actual`, the manga path's labels); then the engine's own construction checks. Nothing is
/// created (§16.18).
#[doc(hidden)]
pub fn build_latin_factory(
    cache_root: &Path,
    device: Device,
    detector: &LatinModelFile,
    recognizer: &LatinModelFile,
) -> Result<Box<dyn pc_ocr::OcrEngineFactory>, StageError> {
    if device != Device::Cpu {
        return Err(StageError::Model(LATIN_CUDA_REFUSAL.to_string()));
    }
    #[cfg(not(feature = "onnx"))]
    {
        let _ = (cache_root, detector, recognizer);
        Err(StageError::Model(LATIN_ONNX_UNAVAILABLE.to_string()))
    }
    #[cfg(feature = "onnx")]
    {
        let models_dir = crate::paths::models_dir(cache_root);
        let files = [detector, recognizer];
        let paths: Vec<PathBuf> = files
            .iter()
            .map(|file| models_dir.join(file.file_name))
            .collect();
        let command = crate::models::models_download_optional_command(Some(cache_root));

        let missing: Vec<String> = paths
            .iter()
            .filter(|path| !path.is_file())
            .map(|path| format!("`{}`", path.display()))
            .collect();
        if !missing.is_empty() {
            // The interim sentence states the code base's own state: until the registry task,
            // `--include-optional` (which §16.57 item 4 requires the message to name) does not
            // fetch these two files.
            return Err(StageError::Model(format!(
                "Latin OCR model file missing: {}; run `{command}`. The Latin models are not in \
                 the download registry yet, so that command does not fetch them: place `{}` and \
                 `{}` in `{}` by hand",
                missing.join(", "),
                detector.file_name,
                recognizer.file_name,
                models_dir.display()
            )));
        }

        let mut mismatches = Vec::new();
        for (file, path) in files.iter().zip(&paths) {
            match pc_models::verify_sha256(path, file.sha256) {
                Ok(()) => {}
                Err(pc_models::ModelError::HashMismatch {
                    path,
                    expected,
                    actual,
                }) => mismatches.push(format!(
                    "`{}`: expected {expected}, actual {actual}",
                    path.display()
                )),
                Err(error) => return Err(error.into()),
            }
        }
        if !mismatches.is_empty() {
            return Err(StageError::Model(format!(
                "Latin OCR model sha256 mismatch for {}; run `{command}`",
                mismatches.join("; ")
            )));
        }

        let engine = pc_ocr::latin::engine::LatinOcrEngine::from_paths_for_device(
            &paths[0], &paths[1], device,
        )?;
        Ok(Box::new(pc_ocr::latin::engine::LatinOcrFactory::new(
            engine,
        )))
    }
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
