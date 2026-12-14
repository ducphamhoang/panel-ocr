//! Router-required / startup model check (brief `router-required-autodownload_v01`, 2026-12-14),
//! the library half. Maintainer decisions, verbatim: "Router thành required." and "Nghĩa là mỗi
//! lần mở app, app kiểm tra model, nếu chưa có thì tải." (every time the app starts it checks the
//! models and downloads them if they are not there).
//!
//! Requirements, each test names its own:
//!   * S1 (brief step 2): every `Required` model is verified with `pc_models::verify` (size +
//!     digest); only those absent or wrong are fetched, through `pc_models::ensure_available` and
//!     the injected `ModelFetcher`.
//!   * S2: already-valid files are not touched, and no network is used when everything is present
//!     (zero fetch calls).
//!   * S3: before downloading, the model names and the total bytes are announced (to the `notice`
//!     writer; stderr in production).
//!   * S4: a failed fetch (offline / HTTP error / wrong digest after download) is an error naming
//!     the recovery command; nothing wrong is published.
//!   * S5 (maintainer: "Router thành required."): the production check covers exactly the five
//!     `Required` registry entries, the router among them, 931,568,442 bytes in total.
//!
//! No test here touches the network: the transport is `MemoryFetcher`, the same in-memory fake the
//! `pc-models` suites use (shared by path, not copied). The fake specs' URLs use the reserved
//! `.invalid` TLD. Digests are literals from `sha256sum`, never computed by the code under test.
//!
//! FROZEN once committed.

#[path = "../../pc-models/tests/common/mod.rs"]
mod common;

use common::{MemoryFetcher, RecordingProgress, FAKE_SPEC, PAYLOAD};
use pc_core::StageError;
use pc_models::{ModelSpec, Requirement};
use std::path::Path;

/// `printf 'alpha model bytes\n' | sha256sum`.
const ALPHA: &[u8] = b"alpha model bytes\n";
const ALPHA_SHA256: &str = "d1ce3d1564ace18e04c1a29d31abeb3acc4c584e99b485ac561f4f9c342aca23";
const ALPHA_SPEC: ModelSpec = ModelSpec {
    name: "alpha-model",
    file_name: "alpha.onnx",
    url: "https://example.invalid/alpha.onnx",
    sha256: ALPHA_SHA256,
    requirement: Requirement::Required,
};
const RECOVERY: &str = "panel-ocr models download --cache-dir /somewhere";

/// The two fake specs' byte lengths, as the production size table would pin them.
fn fake_size(spec: &ModelSpec) -> Option<u64> {
    match spec.file_name {
        "alpha.onnx" => Some(18),
        "fake-detector.onnx" => Some(28),
        _ => None,
    }
}

fn run(models: &Path, fetcher: &MemoryFetcher) -> (Result<Vec<&'static str>, StageError>, String) {
    let mut progress = RecordingProgress::default();
    let mut notice = Vec::new();
    let specs: [&'static ModelSpec; 2] = [&ALPHA_SPEC, &FAKE_SPEC];
    let result = pc_cli::models::ensure_models(
        &specs,
        models,
        &fake_size,
        fetcher,
        &mut progress,
        &mut notice,
        RECOVERY,
    );
    (result, String::from_utf8(notice).unwrap())
}

fn model_message(result: Result<Vec<&'static str>, StageError>) -> String {
    match result {
        Err(StageError::Model(message)) => message,
        other => panic!("expected a run-fatal StageError::Model, got {other:?}"),
    }
}

#[test]
// S2. Both models present and valid: no fetch call at all, nothing announced, nothing reported as
// fetched, both files byte-identical and not rewritten (same mtime). Red if the check fetches
// unconditionally, announces when there is nothing to download, or re-publishes valid files.
fn every_required_model_present_makes_zero_fetch_calls_and_announces_nothing() {
    let (_root, models) = common::models_dir();
    std::fs::write(models.join("alpha.onnx"), ALPHA).unwrap();
    std::fs::write(models.join("fake-detector.onnx"), PAYLOAD).unwrap();
    let before = std::fs::metadata(models.join("alpha.onnx"))
        .unwrap()
        .modified()
        .unwrap();
    let fetcher = MemoryFetcher::offline("the network must not be used");

    let (result, notice) = run(&models, &fetcher);

    assert_eq!(result.unwrap(), Vec::<&str>::new());
    assert_eq!(fetcher.calls(), 0);
    assert_eq!(notice, "");
    assert_eq!(std::fs::read(models.join("alpha.onnx")).unwrap(), ALPHA);
    assert_eq!(
        std::fs::read(models.join("fake-detector.onnx")).unwrap(),
        PAYLOAD
    );
    assert_eq!(
        std::fs::metadata(models.join("alpha.onnx"))
            .unwrap()
            .modified()
            .unwrap(),
        before
    );
}

#[test]
// S1 + S2 + S3. One present, one missing: exactly one fetch, of the missing model's URL; the
// missing file is installed with the served bytes; the present file is untouched; the
// announcement names the missing model and its 28 bytes, and not the present one. Red if the
// present model is fetched too, the missing one is not, or the announcement is absent/wrong.
fn only_the_missing_required_model_is_fetched_and_the_present_one_is_untouched() {
    let (_root, models) = common::models_dir();
    std::fs::write(models.join("alpha.onnx"), ALPHA).unwrap();
    let before = std::fs::metadata(models.join("alpha.onnx"))
        .unwrap()
        .modified()
        .unwrap();
    let fetcher = MemoryFetcher::new(PAYLOAD);

    let (result, notice) = run(&models, &fetcher);

    assert_eq!(result.unwrap(), vec!["fake-detector"]);
    assert_eq!(
        fetcher.urls(),
        vec!["https://example.invalid/fake-detector.onnx".to_string()]
    );
    assert_eq!(
        std::fs::read(models.join("fake-detector.onnx")).unwrap(),
        PAYLOAD
    );
    assert_eq!(std::fs::read(models.join("alpha.onnx")).unwrap(), ALPHA);
    assert_eq!(
        std::fs::metadata(models.join("alpha.onnx"))
            .unwrap()
            .modified()
            .unwrap(),
        before
    );
    assert!(notice.contains("fake-detector"), "{notice}");
    assert!(notice.contains("28 bytes in total"), "{notice}");
    assert!(!notice.contains("alpha-model"), "{notice}");
}

#[test]
// S1: "verify ... (size + digest)": a present file of the wrong size is NOT valid and is fetched
// again; the result is the served, correct file. Red if presence alone counts as valid.
fn a_present_required_model_with_the_wrong_bytes_is_fetched_again() {
    let (_root, models) = common::models_dir();
    std::fs::write(models.join("alpha.onnx"), b"not alpha").unwrap();
    std::fs::write(models.join("fake-detector.onnx"), PAYLOAD).unwrap();
    let fetcher = MemoryFetcher::new(ALPHA);

    let (result, notice) = run(&models, &fetcher);

    assert_eq!(result.unwrap(), vec!["alpha-model"]);
    assert_eq!(
        fetcher.urls(),
        vec!["https://example.invalid/alpha.onnx".to_string()]
    );
    assert_eq!(std::fs::read(models.join("alpha.onnx")).unwrap(), ALPHA);
    assert!(notice.contains("alpha-model"), "{notice}");
    assert!(notice.contains("18 bytes in total"), "{notice}");
}

#[test]
// S4, offline / HTTP error: a transport failure is a run-fatal `StageError::Model` naming the
// model, the transport's reason and the recovery command; the missing file stays missing and no
// partial file is left behind. Red if the failure is swallowed (Ok), names no command, or leaves
// a file.
fn a_failed_fetch_is_a_model_error_naming_the_recovery_command() {
    let (_root, models) = common::models_dir();
    std::fs::write(models.join("alpha.onnx"), ALPHA).unwrap();
    let fetcher = MemoryFetcher::offline("network is unreachable");

    let (result, _notice) = run(&models, &fetcher);

    let message = model_message(result);
    assert!(message.contains("fake-detector"), "{message}");
    assert!(message.contains("network is unreachable"), "{message}");
    assert!(message.contains(RECOVERY), "{message}");
    assert_eq!(common::entries(&models), vec!["alpha.onnx".to_string()]);
}

#[test]
// S4, wrong digest after download: the served bytes have the right length but the wrong digest;
// the error names the recovery command and the expected digest, and nothing is published at the
// destination. Red if a wrong download is accepted or published.
fn a_download_with_the_wrong_digest_is_refused_and_not_published() {
    let (_root, models) = common::models_dir();
    std::fs::write(models.join("alpha.onnx"), ALPHA).unwrap();
    // 28 bytes, like PAYLOAD, so only the digest can reject it.
    let fetcher = MemoryFetcher::new(b"twenty-eight wrong bytes!!!\n");

    let (result, _notice) = run(&models, &fetcher);

    let message = model_message(result);
    assert!(message.contains(RECOVERY), "{message}");
    assert!(message.contains(FAKE_SPEC.sha256), "{message}");
    assert_eq!(common::entries(&models), vec!["alpha.onnx".to_string()]);
}

#[test]
// S5 + S3 + S4 through the PRODUCTION wrapper and the REAL registry, with an empty cache and a
// transport that fails: the announcement names exactly the five `Required` models -- the router
// among them -- and their 931,568,442-byte total (a literal: the sum of the five pinned sizes,
// 94,669,756 + 343,454,249 + 117,480,262 + 207,482,644 + 168,481,531, done by hand, not read back
// from the code), and no `Optional` Latin file; the first failure stops the run (one fetch); the
// error names the plain `panel-ocr models download`, never `--include-optional`. Red if the router
// is `Optional` again (its name and 168,481,531 bytes drop out), if an `Optional` model is
// included, or if the remedy names the optional flag.
fn the_production_check_covers_the_five_required_models_and_names_the_plain_download() {
    let cache = tempfile::tempdir().unwrap();
    let fetcher = MemoryFetcher::offline("network is unreachable");
    let mut progress = RecordingProgress::default();
    let mut notice = Vec::new();

    let result =
        pc_cli::models::ensure_required_models(cache.path(), &fetcher, &mut progress, &mut notice);

    let notice = String::from_utf8(notice).unwrap();
    for name in [
        "comic-text-detector",
        "manga-ocr-encoder",
        "manga-ocr-decoder",
        "lama-manga-inpainter",
        "balloon-text-router",
    ] {
        assert!(notice.contains(name), "{name} missing from: {notice}");
    }
    for name in ["latin-ocr-detector", "latin-ocr-recognizer"] {
        assert!(!notice.contains(name), "{name} in: {notice}");
    }
    assert!(notice.contains("931568442 bytes in total"), "{notice}");
    assert_eq!(fetcher.calls(), 1);
    let message = model_message(result);
    assert!(message.contains("panel-ocr models download"), "{message}");
    assert!(!message.contains("--include-optional"), "{message}");
}

#[test]
// D5 (fix round 1, MAJOR D5): with a detector override in effect the run never reads the managed
// `comic-text-detector`, so the startup check must neither require nor download it. Through the
// production selection with `detector_overridden = true`, the real registry and an empty cache: the
// announcement names exactly the OTHER four `Required` models -- `comic-text-detector` absent --
// and their 836,898,686-byte total (a literal: 931,568,442 - 94,669,756, the detector's pinned
// size, done by hand); the first fetch is not the detector's URL. Red if the detector stays in the
// overridden set (its name and the 931,568,442 total come back), or if more than the detector is
// dropped (a name or the total goes missing).
fn with_a_detector_override_the_check_leaves_out_only_the_detector() {
    let cache = tempfile::tempdir().unwrap();
    let fetcher = MemoryFetcher::offline("network is unreachable");
    let mut progress = RecordingProgress::default();
    let mut notice = Vec::new();

    let result = pc_cli::models::ensure_startup_models(
        cache.path(),
        true,
        &fetcher,
        &mut progress,
        &mut notice,
    );

    let notice = String::from_utf8(notice).unwrap();
    for name in [
        "manga-ocr-encoder",
        "manga-ocr-decoder",
        "lama-manga-inpainter",
        "balloon-text-router",
    ] {
        assert!(notice.contains(name), "{name} missing from: {notice}");
    }
    assert!(!notice.contains("comic-text-detector"), "{notice}");
    assert!(notice.contains("836898686 bytes in total"), "{notice}");
    assert!(
        notice.contains("downloading 4 required model(s)"),
        "{notice}"
    );
    assert_eq!(fetcher.calls(), 1);
    assert!(
        !fetcher.urls()[0].contains("comictextdetector"),
        "{:?}",
        fetcher.urls()
    );
    let message = model_message(result);
    assert!(message.contains("panel-ocr models download"), "{message}");
}

#[test]
// D5, the negative control of the test above: WITHOUT an override the same entry point still
// requires the detector (five models, 931,568,442 bytes). Red if `detector_overridden` is ignored
// in the other direction (the detector dropped always).
fn without_a_detector_override_the_check_still_requires_the_detector() {
    let cache = tempfile::tempdir().unwrap();
    let fetcher = MemoryFetcher::offline("network is unreachable");
    let mut progress = RecordingProgress::default();
    let mut notice = Vec::new();

    let result = pc_cli::models::ensure_startup_models(
        cache.path(),
        false,
        &fetcher,
        &mut progress,
        &mut notice,
    );

    let notice = String::from_utf8(notice).unwrap();
    assert!(notice.contains("comic-text-detector"), "{notice}");
    assert!(
        notice.contains("downloading 5 required model(s)"),
        "{notice}"
    );
    assert!(notice.contains("931568442 bytes in total"), "{notice}");
    let _ = model_message(result);
}
