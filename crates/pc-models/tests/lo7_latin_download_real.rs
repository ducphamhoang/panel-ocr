//! Task LO-7, OPT-IN: the two Latin OCR registry entries really download from the pinned commit
//! (spec §16.57 item 4, §16.58 item 5). Every test is `#[ignore]` and performs a REAL network
//! transfer (2,467,348 + 8,069,654 bytes) through the production transport
//! (`pc_models::ReqwestFetcher`) and the production acquisition path `models download` uses
//! (`pc_models::ensure_available`):
//!
//! ```text
//! PANEL_OCR_ALLOW_NETWORK=1 cargo test -p pc-models --test lo7_latin_download_real -- --ignored
//! ```
//!
//! With `PANEL_OCR_ALLOW_NETWORK` unset the tests FAIL, they do not skip (the D9 pattern of LO-4b
//! and LO-6): a green opt-in run proves the transfer happened. This differs on purpose from the
//! older `d1_install.rs` smoke test, which returns early (green) when the same variable is unset.
//! Scope the run with `--test lo7_latin_download_real`; a bare `-- --ignored` over the crate or the
//! workspace runs these too, and they are then red by design.
//!
//! What is checked is the artifact that carries the risk (cookbook rule 12): the bytes the
//! registry URL serves, against literals that do not come from the registry -- the byte counts
//! §16.57 item 10 records (measured on the files) and the upload bundle's sha256 values, hashed
//! here with the `sha2` crate directly rather than with `pc_models::sha256_hex`.
//!
//! FROZEN once committed (CLAUDE.md step 2).

use pc_models::{ensure_available, ModelSpec, NoProgress, ReqwestFetcher};
use sha2::{Digest, Sha256};

const NETWORK_ENV: &str = "PANEL_OCR_ALLOW_NETWORK";

fn require_network() {
    assert!(
        std::env::var_os(NETWORK_ENV).is_some(),
        "{NETWORK_ENV} is not set: this opt-in test performs a real download (module comment)"
    );
}

fn sha256_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Download `spec` into a fresh managed cache and return the installed file's bytes, asserting
/// it landed at `<models>/<file>`.
fn download(spec: &ModelSpec, file: &str) -> Vec<u8> {
    require_network();
    let root = tempfile::TempDir::new().expect("temp dir");
    let models = root.path().join("models");
    let installed = ensure_available(spec, &models, None, &ReqwestFetcher::new(), &mut NoProgress)
        .unwrap_or_else(|error| panic!("{} downloads and verifies: {error}", spec.name));
    assert_eq!(installed, models.join(file));
    std::fs::read(&installed).expect("read the installed file")
}

#[test]
#[ignore = "opt-in: REAL 2.4 MB download; set PANEL_OCR_ALLOW_NETWORK=1"]
fn the_latin_ocr_detector_downloads_from_the_pinned_commit_with_its_size_and_digest() {
    let bytes = download(&pc_models::LATIN_OCR_DETECTOR, "PP-OCRv3_mobile_det.onnx");
    assert_eq!(bytes.len(), 2_467_348);
    assert_eq!(
        sha256_of(&bytes),
        "803077781e618a57491d288d7c19454aeb2025b04f4f51dfa78a8811d6b33512"
    );
}

#[test]
#[ignore = "opt-in: REAL 8.1 MB download; set PANEL_OCR_ALLOW_NETWORK=1"]
fn the_latin_ocr_recognizer_downloads_from_the_pinned_commit_with_its_size_and_digest() {
    let bytes = download(
        &pc_models::LATIN_OCR_RECOGNIZER,
        "latin_PP-OCRv5_mobile_rec.onnx",
    );
    assert_eq!(bytes.len(), 8_069_654);
    assert_eq!(
        sha256_of(&bytes),
        "81296a50560c324fc698ec3885551124fbaada5bff2f967b4a0993b01a163c5c"
    );
}
