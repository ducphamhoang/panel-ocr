//! Task LO-6, OPT-IN real-weights tests of the Latin dispatch (spec §16.57 items 1, 2 and 4).
//! Every test is `#[ignore]` and needs the two official model files:
//!
//! ```text
//! PANEL_OCR_LATIN_DETECTOR=/path/to/PP-OCRv3_mobile_det.onnx \
//! PANEL_OCR_LATIN_RECOGNIZER=/path/to/latin_PP-OCRv5_mobile_rec.onnx \
//!   cargo test -p pc-cli --features onnx --test lo6_latin_cli_real -- --ignored
//! ```
//!
//! With a variable unset the tests FAIL, they do not skip (the D9 pattern of LO-4b): a green
//! opt-in run proves they ran. Scope the run with `--test lo6_latin_cli_real`; a bare
//! `-- --ignored` over the crate or the workspace runs them too, and they are then red by design.
//!
//! Each test copies the two files into a temporary cache's `models/` directory under the upload
//! bundle's names, so what is exercised is the production resolution by name and digest
//! (`build_factory_for_engine(.., OcrEngine::Latin)`), not an injected path. The expected text
//! "Hello, world!" is the Python reference's reading of `real_one_line.png` (§16.57 item 1;
//! `latin_tests_frozen_v04/D_lo4b/evidence/lo4b_real_cases.out`, also pinned by the frozen
//! `lo4b_latin_engine_real.rs`).
//!
//! FROZEN once committed (CLAUDE.md step 2).
#![cfg(feature = "onnx")]

use pc_config::OcrEngine;
use pc_core::device::Device;
use pc_core::Language;
use std::path::{Path, PathBuf};
use std::process::Command;

const DETECTOR_ENV: &str = "PANEL_OCR_LATIN_DETECTOR";
const RECOGNIZER_ENV: &str = "PANEL_OCR_LATIN_RECOGNIZER";
const DETECTOR_FILE: &str = "PP-OCRv3_mobile_det.onnx";
const RECOGNIZER_FILE: &str = "latin_PP-OCRv5_mobile_rec.onnx";
/// sha256 of the upload bundle's files (spec §16.57 item 4; `hf_upload/SHA256SUMS`).
const DETECTOR_SHA256: &str = "803077781e618a57491d288d7c19454aeb2025b04f4f51dfa78a8811d6b33512";
const RECOGNIZER_SHA256: &str = "81296a50560c324fc698ec3885551124fbaada5bff2f967b4a0993b01a163c5c";
/// The committed LO-4b crop and its file digest (`latin_tests_frozen_v04/SHA256SUMS`).
const CROP: &str = "real_one_line.png";
const CROP_SHA256: &str = "6ed76ce5f62cf052085a21d6b2a4ab6a04622f1317a381f357b30886855560f6";
const CROP_TEXT: &str = "Hello, world!";

fn env_path(env: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(env).unwrap_or_else(|| {
        panic!("{env} is not set: this opt-in test needs the real model file (module comment)")
    }))
}

/// A cache root whose `models/` holds the two real files under the bundle's names. The digests
/// are NOT checked here: the production resolution under test does that, and a wrong file makes
/// it refuse (the tests then fail with its message).
fn cache_with_real_models() -> tempfile::TempDir {
    let cache = tempfile::tempdir().unwrap();
    let models = cache.path().join("models");
    std::fs::create_dir_all(&models).unwrap();
    std::fs::copy(env_path(DETECTOR_ENV), models.join(DETECTOR_FILE)).unwrap();
    std::fs::copy(env_path(RECOGNIZER_ENV), models.join(RECOGNIZER_FILE)).unwrap();
    cache
}

fn crop_path() -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../pc-ocr/tests/data/lo4b")
        .join(CROP);
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(
        pc_models::sha256_hex(&path).unwrap(),
        CROP_SHA256,
        "{} is not the frozen LO-4b crop ({} bytes)",
        path.display(),
        bytes.len()
    );
    path
}

/// §16.57 items 2 and 4: with the real files in the models directory, the production Latin
/// branch accepts them (names and digests) and builds a factory whose engine reads the committed
/// crop as the reference does, for the unknown language and both `Language` values.
#[test]
#[ignore = "opt-in: needs PANEL_OCR_LATIN_DETECTOR and PANEL_OCR_LATIN_RECOGNIZER"]
fn the_production_latin_branch_reads_the_real_crop_from_the_models_directory() {
    let cache = cache_with_real_models();
    let factory =
        pc_cli::ocr::build_factory_for_engine(cache.path(), Device::Cpu, OcrEngine::Latin)
            .unwrap_or_else(|e| panic!("the real files resolve and build: {e:?}"));
    let crop = image::open(crop_path()).unwrap();
    for lang in [None, Some(Language::Japanese), Some(Language::English)] {
        let engine = factory
            .engine_for(lang)
            .unwrap_or_else(|| panic!("{lang:?} has no engine"));
        assert_eq!(engine.recognize(&crop).unwrap(), CROP_TEXT, "{lang:?}");
    }
}

/// §16.57 item 3 "wrong hash", the half the CI test cannot reach: with the REAL detector (which
/// passes its digest) and a corrupt recogniser, the refusal names the recogniser's path and its
/// expected digest, and does not report the detector.
#[test]
#[ignore = "opt-in: needs PANEL_OCR_LATIN_DETECTOR and PANEL_OCR_LATIN_RECOGNIZER"]
fn a_real_detector_with_a_corrupt_recogniser_is_refused_naming_only_the_recogniser() {
    let cache = cache_with_real_models();
    let rec = cache.path().join("models").join(RECOGNIZER_FILE);
    let mut bytes = std::fs::read(&rec).unwrap();
    bytes[1000] ^= 0xff;
    std::fs::write(&rec, bytes).unwrap();
    let message =
        match pc_cli::ocr::build_factory_for_engine(cache.path(), Device::Cpu, OcrEngine::Latin) {
            Ok(_) => panic!("a corrupt recogniser must be refused"),
            Err(pc_core::StageError::Model(message)) => message,
            Err(other) => panic!("expected StageError::Model, got {other:?}"),
        };
    assert!(message.contains(&rec.display().to_string()), "{message}");
    assert!(message.contains(RECOGNIZER_SHA256), "{message}");
    assert!(!message.contains(DETECTOR_SHA256), "{message}");
    assert!(!message.contains(DETECTOR_FILE), "{message}");
}

/// §16.57 items 1 and 2 through the real binary: `panel-ocr ocr` with `ocr_engine = "latin"`,
/// the real models in the cache, and a replay detector that reports one block covering the whole
/// page (the committed crop, 167 x 49), writes the TXT report with the reference text. §12.6's TXT
/// form is "{filename}: " + newline, then one line per box. The replay mask is filled (255) under
/// the block, as `x1_ocr_report_rows.rs` does with `with_block_fill(255)`: with an all-zero mask
/// the run reports the page as "no text detected" and writes an empty report (observed while
/// drafting, `evidence/real_weights.log`).
#[test]
#[ignore = "opt-in: needs PANEL_OCR_LATIN_DETECTOR and PANEL_OCR_LATIN_RECOGNIZER"]
fn the_ocr_command_reads_a_latin_page_with_the_real_models() {
    let cache = cache_with_real_models();
    let dir = tempfile::tempdir().unwrap();
    let page = dir.path().join("page01.png");
    std::fs::copy(crop_path(), &page).unwrap();
    let replay = dir.path().join("replay");
    pc_detect::write_replay_fixture(
        &replay,
        "page01",
        &image::GrayImage::from_pixel(167, 49, image::Luma([255])),
        &[pc_detect::RawBlock {
            rect: pc_core::Rect::new(0, 0, 167, 49),
            class_index: 0,
            confidence: 0.9,
        }],
    );
    let toml = pc_config::DEFAULT_PROFILE_TOML.replace(
        "ocr_engine                   = \"manga_ocr\"",
        "ocr_engine = \"latin\"",
    );
    assert!(
        toml.contains("ocr_engine = \"latin\""),
        "premise: the edit applied"
    );
    let profile = dir.path().join("latin.toml");
    std::fs::write(&profile, toml).unwrap();
    let report = dir.path().join("report.txt");
    // Hermetic, as in `lo6_latin_cli.rs`: every variable the config and cache discovery reads
    // (`crates/pc-cli/src/paths.rs`) points into the temporary directory; `RUST_LOG` is removed.
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_panel-ocr"));
    for key in [
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
    ] {
        command.env(key, &home);
    }
    let output = command
        .env_remove("RUST_LOG")
        .args([
            "ocr",
            page.to_str().unwrap(),
            "--format",
            "txt",
            "--detector",
            &format!("replay:{}", replay.display()),
            "--profile-path",
            profile.to_str().unwrap(),
            "--cache-dir",
            cache.path().to_str().unwrap(),
            "--output",
            report.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(&report).unwrap(),
        format!("page01.png: \n{CROP_TEXT}\n")
    );
}
