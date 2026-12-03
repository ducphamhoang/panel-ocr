//! Task LO-7, OPT-IN: `models verify --include-optional` accepts the two REAL Latin OCR files
//! placed by hand (spec §16.57 items 4 and 10; §16.38 item 19(d); §16.58 item 4, whose recorded
//! harm was that `models verify` "cannot check a hand-placed Latin file"). `#[ignore]`; needs the
//! two official files (no network):
//!
//! ```text
//! PANEL_OCR_LATIN_DETECTOR=/path/to/PP-OCRv3_mobile_det.onnx \
//! PANEL_OCR_LATIN_RECOGNIZER=/path/to/latin_PP-OCRv5_mobile_rec.onnx \
//!   cargo test -p pc-cli --test lo7_latin_registry_cli_real -- --ignored
//! ```
//!
//! With a variable unset the test FAILS, it does not skip (the D9 pattern of LO-4b and LO-6).
//! Runs in both tiers (`models verify` needs no ONNX Runtime). Scope the run with
//! `--test lo7_latin_registry_cli_real`.
//!
//! FROZEN once committed (CLAUDE.md step 2).

use std::path::{Path, PathBuf};
use std::process::Command;

const DETECTOR_ENV: &str = "PANEL_OCR_LATIN_DETECTOR";
const RECOGNIZER_ENV: &str = "PANEL_OCR_LATIN_RECOGNIZER";

fn env_path(env: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(env).unwrap_or_else(|| {
        panic!("{env} is not set: this opt-in test needs the real model file (module comment)")
    }))
}

/// With the two real files copied under the upload bundle's names into an otherwise empty cache,
/// `models verify --include-optional` prints `OK` for both Latin rows (size 2,467,348 / 8,069,654
/// and the registry digest all match) at their managed paths. Red if `expected_size` or a registry
/// digest is wrong for the real bytes (a mismatch row), or if the entries are not verified.
#[test]
#[ignore = "opt-in: needs PANEL_OCR_LATIN_DETECTOR and PANEL_OCR_LATIN_RECOGNIZER"]
fn models_verify_with_the_flag_reports_the_real_latin_files_ok() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let cache = dir.path().join("cache");
    let models = cache.join("models");
    std::fs::create_dir_all(&models).unwrap();
    let det = models.join("PP-OCRv3_mobile_det.onnx");
    let rec = models.join("latin_PP-OCRv5_mobile_rec.onnx");
    std::fs::copy(env_path(DETECTOR_ENV), &det).unwrap();
    std::fs::copy(env_path(RECOGNIZER_ENV), &rec).unwrap();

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
        .args(["models", "verify", "--include-optional", "--cache-dir"])
        .arg(&cache)
        .output()
        .expect("run panel-ocr");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    for (name, path) in [
        ("latin-ocr-detector", det.as_path()),
        ("latin-ocr-recognizer", rec.as_path()),
    ] {
        let row = format!("{name}\tOK\t{}", display(path));
        assert!(lines.contains(&row.as_str()), "{row:?} in {lines:#?}");
    }
}

fn display(path: &Path) -> String {
    path.display().to_string()
}
