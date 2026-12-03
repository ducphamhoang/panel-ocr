//! Task LO-6 -- `pc-cli`'s OCR engine dispatch (spec §16.57 items 2, 3, 4 and 9; §14 item 33):
//! `pc_cli::ocr::build_factory_for_engine` selects the manga-ocr factory or the Latin factory from
//! `[preprocessor] ocr_engine` (`pc_config::OcrEngine`), and every Latin startup refusal of item 3
//! that the CLI owns happens here, before any page.
//!
//! Tiers. Exactly one test in this file runs an ONNX graph (the first of the two marked B1). The
//! others are: refusals before any `ort` session is attempted (device, build features, missing
//! file, wrong digest); one refusal where the session build IS attempted and fails while parsing
//! a 30-byte non-ONNX file (`a_latin_file_with_the_expected_digest_that_is_not_onnx_..`, so no
//! graph exists to run); a pin of the two constants; and two source pins of `src/ocr.rs` (the
//! `DEVIATION(33)` marker and the manga arm of the dispatch). The two B1 tests read the toy ONNX
//! models of LO-4b (`crates/pc-ocr/tests/data/lo4b/`, digests pinned by the v04 freeze record);
//! see README "OPEN DECISION B1".
//!
//! Expected values are literals: the two Latin digests come from the upload bundle's `SHA256SUMS`
//! (§16.57 item 4), the two toy digests from `latin_tests_frozen_v04/SHA256SUMS`, the two garbage
//! files' digests from `sha256sum` run on their bytes (`evidence/garbage_sha256.txt`). None is
//! read back from the code under test; the one expected value computed by the code base,
//! `models_download_optional_command`'s output, is pinned independently by `x1_args.rs`.
//!
//! FROZEN once committed (CLAUDE.md step 2).

use pc_config::OcrEngine;
use pc_core::device::Device;
use pc_core::StageError;
use std::path::{Path, PathBuf};

const DETECTOR_FILE: &str = "PP-OCRv3_mobile_det.onnx";
const RECOGNIZER_FILE: &str = "latin_PP-OCRv5_mobile_rec.onnx";
/// sha256 of the upload bundle's files (spec §16.57 item 4; `hf_upload/SHA256SUMS`).
const DETECTOR_SHA256: &str = "803077781e618a57491d288d7c19454aeb2025b04f4f51dfa78a8811d6b33512";
const RECOGNIZER_SHA256: &str = "81296a50560c324fc698ec3885551124fbaada5bff2f967b4a0993b01a163c5c";

/// 30 bytes that are not a model, and their sha256 (`printf '...' | sha256sum`).
const GARBAGE: &[u8] = b"this is not a Latin OCR model\n";
#[cfg(feature = "onnx")]
const GARBAGE_SHA256: &str = "9849e96c3560b6703011971ecc915f10a91ba2caae0cfca4fcfb514d8ef21864";
/// 35 OTHER bytes that are not a model, and their sha256 (`printf '...' | sha256sum`): put under
/// the recogniser's name where each file's ACTUAL digest must be told apart from the other's.
#[cfg(feature = "onnx")]
const GARBAGE_REC: &[u8] = b"this is not a Latin OCR recogniser\n";
#[cfg(feature = "onnx")]
const GARBAGE_REC_SHA256: &str = "1b9a900c8fdd56ddd352781af7ada4cf038098133a149a2db409c3a19923e6f4";

fn model_message(result: Result<Box<dyn pc_ocr::OcrEngineFactory>, StageError>) -> String {
    match result {
        Ok(_) => panic!("expected a run-fatal refusal, got a factory"),
        Err(StageError::Model(message)) => message,
        Err(other) => {
            panic!("expected StageError::Model (run-fatal, §16.57 item 3), got {other:?}")
        }
    }
}

/// `<cache_root>/models`, written out rather than read from `pc_cli::paths::models_dir`.
fn models_dir(cache_root: &Path) -> PathBuf {
    cache_root.join("models")
}

fn put(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// The recovery command a Latin refusal must name for THIS cache root (§16.57 item 4): the
/// existing helper, whose output `x1_args.rs` pins independently. A temporary directory is never
/// the default cache root, so the command carries `--cache-dir '<root>'`; that premise is
/// asserted here so a refusal that drops the root cannot pass by comparing against the bare form.
#[cfg(feature = "onnx")]
fn optional_download_command(cache_root: &Path) -> String {
    let command = pc_cli::models::models_download_optional_command(Some(cache_root));
    assert!(
        command.starts_with("panel-ocr models download --include-optional --cache-dir "),
        "premise: a temporary cache root is not the default one: {command}"
    );
    command
}

/// The span of `message` from `needle` up to the next occurrence of any of `others` after it (or
/// the end): one file's entry in a message that lists several files.
#[cfg(feature = "onnx")]
fn entry<'m>(message: &'m str, needle: &str, others: &[&str]) -> &'m str {
    let start = message
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} not in {message}"));
    let rest = &message[start + needle.len()..];
    let end = others
        .iter()
        .filter_map(|other| rest.find(other))
        .min()
        .unwrap_or(rest.len());
    &message[start..start + needle.len() + end]
}

// ------------------------------------------------------------------ the single source of names

/// §16.57 item 4: the two files are "named by the upload bundle: `PP-OCRv3_mobile_det.onnx` and
/// `latin_PP-OCRv5_mobile_rec.onnx`", "URL and sha256 pinned". PLAN D1: until the registry entries
/// exist, pc-cli holds the names and digests in ONE place, these two constants. Red if a name or a
/// digest is mistyped or the two are swapped.
#[test]
fn the_latin_model_constants_are_the_upload_bundle_names_and_digests() {
    let det = pc_cli::ocr::LATIN_DETECTOR_MODEL;
    let rec = pc_cli::ocr::LATIN_RECOGNIZER_MODEL;
    assert_eq!(
        (det.file_name, det.sha256),
        (DETECTOR_FILE, DETECTOR_SHA256)
    );
    assert_eq!(
        (rec.file_name, rec.sha256),
        (RECOGNIZER_FILE, RECOGNIZER_SHA256)
    );
}

// ------------------------------------------------------------------ device (both tiers)

/// §16.57 item 3: "Run-fatal at factory construction, before any page: ... `device = "cuda"` with
/// the Latin engine (§14 item 7 and §16.22 item 5(c) applied: no silent fallback ...)". PLAN D3:
/// the device is checked FIRST, in every build (with or without `onnx` / `cuda`), so with both
/// files absent the refusal names the Latin engine and the CPU remedy rather than a missing file
/// or the generic not-compiled-in refusal (which also says `device = "cpu"` but never "Latin").
/// The models directory is not created (§16.18: no implicit provisioning). What is observed is
/// which refusal wins, not that no file was stat'ed.
#[test]
fn cuda_with_the_latin_engine_is_refused_in_preference_to_the_missing_files() {
    let cache = tempfile::tempdir().unwrap();
    let message = model_message(pc_cli::ocr::build_factory_for_engine(
        cache.path(),
        Device::Cuda,
        OcrEngine::Latin,
    ));
    assert!(message.contains("Latin"), "{message}");
    assert!(message.contains("cuda"), "{message}");
    assert!(message.contains("device = \"cpu\""), "{message}");
    assert!(!message.contains(DETECTOR_FILE), "{message}");
    assert!(!message.contains("missing"), "{message}");
    assert!(
        !models_dir(cache.path()).exists(),
        "no model directory may be created by a refusal"
    );
}

/// Same clause, the other half of the order (PLAN D3): with both files PRESENT (and wrong), the
/// device refusal still wins over the digest check. Red if the CLI resolves the files first and
/// leaves the device to the engine.
#[test]
fn cuda_with_the_latin_engine_is_refused_even_when_both_files_are_present() {
    let cache = tempfile::tempdir().unwrap();
    put(&models_dir(cache.path()), DETECTOR_FILE, GARBAGE);
    put(&models_dir(cache.path()), RECOGNIZER_FILE, GARBAGE);
    let message = model_message(pc_cli::ocr::build_factory_for_engine(
        cache.path(),
        Device::Cuda,
        OcrEngine::Latin,
    ));
    assert!(message.contains("Latin"), "{message}");
    assert!(message.contains("device = \"cpu\""), "{message}");
    assert!(!message.contains("sha256"), "{message}");
}

/// The manga-ocr default keeps its own device handling (§16.57 item 2 changes nothing for
/// `"manga_ocr"`): the Latin refusal must not leak into it. Same runtime-branch technique as the
/// frozen `g3_ocr_seam_cuda_path.rs`: without the `onnx` feature the manga path's unavailability
/// message; with `onnx` and without `cuda` the generic not-compiled-in refusal; with `cuda` model
/// resolution (an empty cache). In no branch the Latin refusal.
#[test]
fn cuda_with_the_manga_default_is_not_refused_as_a_latin_request() {
    let cache = tempfile::tempdir().unwrap();
    let message = model_message(pc_cli::ocr::build_factory_for_engine(
        cache.path(),
        Device::Cuda,
        OcrEngine::MangaOcr,
    ));
    assert!(!message.contains("Latin"), "{message}");
    #[cfg(not(feature = "onnx"))]
    assert_eq!(message, pc_cli::ocr::ONNX_UNAVAILABLE);
    #[cfg(feature = "onnx")]
    {
        use pc_core::device::{DeviceRefusal, DeviceSupport};
        if DeviceSupport::compiled().supports(Device::Cuda) {
            assert!(message.contains("managed model is missing"), "{message}");
            assert!(message.contains("encoder_model.onnx"), "{message}");
        } else {
            assert_eq!(
                message,
                DeviceRefusal::NotCompiledIn {
                    requested: Device::Cuda
                }
                .message()
            );
        }
    }
}

// ------------------------------------------------------------------ default tier only

/// Without the `onnx` feature neither engine is linked in; the Latin selection must say that the
/// LATIN engine is unavailable (PLAN D7), not repeat manga-ocr's message, and name the rebuild.
#[cfg(not(feature = "onnx"))]
#[test]
fn without_the_onnx_feature_the_latin_engine_reports_its_own_unavailability() {
    let cache = tempfile::tempdir().unwrap();
    let message = model_message(pc_cli::ocr::build_factory_for_engine(
        cache.path(),
        Device::Cpu,
        OcrEngine::Latin,
    ));
    assert!(message.contains("Latin"), "{message}");
    assert!(message.contains("--features onnx"), "{message}");
    assert!(!message.contains("manga-ocr"), "{message}");
}

/// §16.57 item 2, default `"manga_ocr"`: without `onnx` the manga selection still gives the
/// verbatim, pre-existing `ONNX_UNAVAILABLE` (whose text is frozen by `ocr.rs`'s unit test and
/// names "the manga-ocr engine").
#[cfg(not(feature = "onnx"))]
#[test]
fn without_the_onnx_feature_the_manga_default_keeps_its_verbatim_message() {
    let cache = tempfile::tempdir().unwrap();
    let message = model_message(pc_cli::ocr::build_factory_for_engine(
        cache.path(),
        Device::Cpu,
        OcrEngine::MangaOcr,
    ));
    assert_eq!(message, pc_cli::ocr::ONNX_UNAVAILABLE);
    assert!(message.starts_with("the manga-ocr engine"), "{message}");
}

// ------------------------------------------------------------------ onnx tier, no graph run

/// §16.57 item 4: "With the Latin engine selected and a file absent the run stops at startup with
/// a message that names `models download --include-optional`." PLAN D3/D4: presence of BOTH files
/// is checked before any digest, and the message names EVERY missing file by its full path (a set
/// of two, both asserted). Nothing is created (§16.18).
#[cfg(feature = "onnx")]
#[test]
fn both_missing_latin_files_are_named_with_the_include_optional_command() {
    let cache = tempfile::tempdir().unwrap();
    let dir = models_dir(cache.path());
    let message = model_message(pc_cli::ocr::build_factory_for_engine(
        cache.path(),
        Device::Cpu,
        OcrEngine::Latin,
    ));
    assert!(
        message.contains(&optional_download_command(cache.path())),
        "{message}"
    );
    assert!(
        message.contains(&format!("`{}`", dir.join(DETECTOR_FILE).display())),
        "{message}"
    );
    assert!(
        message.contains(&format!("`{}`", dir.join(RECOGNIZER_FILE).display())),
        "{message}"
    );
    assert!(!message.contains("encoder_model.onnx"), "{message}");
    assert!(!dir.exists(), "a refusal must not create {}", dir.display());
}

/// Same clause: a present (even corrupt) detector does not hide a missing recogniser behind a
/// digest refusal (PLAN D3, presence before digests). The detector's path is NOT reported missing.
/// The two negative assertions read the WHOLE message, so they also constrain the interim
/// sentence of PLAN D4: it may not contain the present detector's backticked full path nor the
/// string "sha256" (PLAN section 4).
#[cfg(feature = "onnx")]
#[test]
fn a_missing_latin_recogniser_is_named_even_when_the_detector_file_is_present() {
    let cache = tempfile::tempdir().unwrap();
    let dir = models_dir(cache.path());
    let det = put(&dir, DETECTOR_FILE, GARBAGE);
    let message = model_message(pc_cli::ocr::build_factory_for_engine(
        cache.path(),
        Device::Cpu,
        OcrEngine::Latin,
    ));
    assert!(
        message.contains(&format!("`{}`", dir.join(RECOGNIZER_FILE).display())),
        "{message}"
    );
    assert!(
        !message.contains(&format!("`{}`", det.display())),
        "the present detector is not missing: {message}"
    );
    assert!(!message.contains("sha256"), "{message}");
    assert!(
        message.contains(&optional_download_command(cache.path())),
        "{message}"
    );
}

/// §16.57 item 3: "a model file missing or with a wrong hash" is run-fatal at construction. PLAN
/// D5: both files are hashed and every mismatch is reported with the file's path, `expected <hex>`
/// (the upload bundle's digest, a literal here) and `actual <hex>` (the bytes on disk), the labels
/// of the manga path's own mismatch message; the remedy is the `--include-optional` command for
/// this cache root. The two files hold DIFFERENT garbage, so each entry's actual digest is told
/// apart from the other's. Red if a file is checked against the other file's digest, if the
/// labels are swapped (`expected <actual>`), if either file's actual digest is missing, if the
/// check stops at the first mismatch, or if the command loses `--cache-dir`.
#[cfg(feature = "onnx")]
#[test]
fn wrong_latin_bytes_are_refused_naming_each_file_with_its_own_expected_and_actual_digest() {
    let cache = tempfile::tempdir().unwrap();
    let dir = models_dir(cache.path());
    let det = format!("`{}`", put(&dir, DETECTOR_FILE, GARBAGE).display());
    let rec = format!("`{}`", put(&dir, RECOGNIZER_FILE, GARBAGE_REC).display());
    let message = model_message(pc_cli::ocr::build_factory_for_engine(
        cache.path(),
        Device::Cpu,
        OcrEngine::Latin,
    ));
    assert!(message.contains("sha256"), "{message}");
    assert!(
        message.contains(&optional_download_command(cache.path())),
        "{message}"
    );
    // Each file's entry runs from its path to the other file's path (or the end).
    let det_entry = entry(&message, &det, &[&rec]);
    let rec_entry = entry(&message, &rec, &[&det]);
    for (entry, expected, actual, foreign) in [
        (
            det_entry,
            DETECTOR_SHA256,
            GARBAGE_SHA256,
            [RECOGNIZER_SHA256, GARBAGE_REC_SHA256],
        ),
        (
            rec_entry,
            RECOGNIZER_SHA256,
            GARBAGE_REC_SHA256,
            [DETECTOR_SHA256, GARBAGE_SHA256],
        ),
    ] {
        assert!(
            entry.contains(&format!("expected {expected}")),
            "{entry:?} in {message}"
        );
        assert!(
            entry.contains(&format!("actual {actual}")),
            "{entry:?} in {message}"
        );
        for other in foreign {
            assert!(!entry.contains(other), "{entry:?} in {message}");
        }
    }
}

/// §16.57 item 2: the default `"manga_ocr"` is the pre-existing path, unchanged. The expected
/// message is the manga path's own text written out here (`ocr.rs::resolve_managed_model`), with
/// the recovery command from `models_download_command`, whose output `x1_args.rs` pins
/// independently. Red if the default selects the Latin branch or the manga message changes.
#[cfg(feature = "onnx")]
#[test]
fn the_manga_default_resolves_the_manga_encoder_with_its_unchanged_message() {
    let cache = tempfile::tempdir().unwrap();
    let message = model_message(pc_cli::ocr::build_factory_for_engine(
        cache.path(),
        Device::Cpu,
        OcrEngine::default(),
    ));
    assert_eq!(
        message,
        format!(
            "managed model is missing at `{}`; run `{}`",
            models_dir(cache.path())
                .join("encoder_model.onnx")
                .display(),
            pc_cli::models::models_download_command(Some(cache.path()))
        )
    );
}

/// §16.57 item 3, "an ONNX load failure" is run-fatal at construction: a file whose digest is the
/// expected one but that is not ONNX reaches the engine constructor, and its refusal comes back
/// as `StageError::Model` through the CLI. Uses the injectable seam (PLAN D2) with the garbage
/// file's own digest; no ONNX graph is run (the session build fails on parsing).
#[cfg(feature = "onnx")]
#[test]
fn a_latin_file_with_the_expected_digest_that_is_not_onnx_is_refused_at_startup() {
    let cache = tempfile::tempdir().unwrap();
    let dir = models_dir(cache.path());
    let det = put(&dir, "garbage_det.onnx", GARBAGE);
    put(&dir, "garbage_rec.onnx", GARBAGE);
    let file = |file_name| pc_cli::ocr::LatinModelFile {
        file_name,
        sha256: GARBAGE_SHA256,
    };
    let message = model_message(pc_cli::ocr::build_latin_factory(
        cache.path(),
        Device::Cpu,
        &file("garbage_det.onnx"),
        &file("garbage_rec.onnx"),
    ));
    assert!(message.contains(&det.display().to_string()), "{message}");
    assert!(!message.contains("sha256"), "{message}");
    assert!(!message.contains("missing"), "{message}");
}

// ------------------------------------------------------------------ onnx tier, toy graphs (B1)

#[cfg(feature = "onnx")]
fn lo4b_toy(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../pc-ocr/tests/data/lo4b")
        .join(name)
}

/// The two toy models' digests (`latin_tests_frozen_v04/SHA256SUMS`).
#[cfg(feature = "onnx")]
const TOY_DET_SHA256: &str = "179010f34b4f39be3bed1decee8f90cf883e5ca7c72fb055eeca278f8274d74c";
#[cfg(feature = "onnx")]
const TOY_REC_SHA256: &str = "69f644241af0e3cb33b8429d3d9bb2ada7d3850df1d6863676be909f47a41f62";

/// The `one_line` toy crop of LO-4b (`lo4b_latin_factory.rs`), reference text "Lati".
#[cfg(feature = "onnx")]
fn one_line_crop() -> image::DynamicImage {
    use image::{Rgb, RgbImage};
    let mut img = RgbImage::from_pixel(100, 34, Rgb([255, 255, 255]));
    let colours = [
        Rgb([0, 0, 0]),
        Rgb([255, 0, 0]),
        Rgb([0, 255, 0]),
        Rgb([0, 0, 255]),
    ];
    for (k, colour) in colours.into_iter().enumerate() {
        let x0 = 12 + 14 * k as u32;
        for y in 9..23 {
            for x in x0..x0 + 10 {
                img.put_pixel(x, y, colour);
            }
        }
    }
    for y in 23..26 {
        for x in 12..12 + 14 * 4 - 4 {
            img.put_pixel(x, y, Rgb([0, 0, 0]));
        }
    }
    image::DynamicImage::ImageRgb8(img)
}

/// B1: RUNS the two toy ONNX graphs. §16.57 item 2, "a selected Latin engine reads every box": the
/// Latin branch, given two files that pass their digests, returns a factory whose engine, for the
/// unknown language and both `Language` values, reads the toy crop as the LO-4b reference ("Lati").
/// Red if the branch swaps the detector and the recogniser (the toy detector fails the
/// recogniser's 838-class check), builds the manga factory, or routes a language to no engine.
#[cfg(feature = "onnx")]
#[test]
fn the_latin_branch_builds_a_factory_that_reads_every_box_with_the_latin_engine() {
    use pc_core::Language;
    let det_bytes = std::fs::read(lo4b_toy("det_ok.onnx")).unwrap();
    let rec_bytes = std::fs::read(lo4b_toy("rec_ok.onnx")).unwrap();
    let cache = tempfile::tempdir().unwrap();
    let dir = models_dir(cache.path());
    put(&dir, "toy_det.onnx", &det_bytes);
    put(&dir, "toy_rec.onnx", &rec_bytes);
    let factory = pc_cli::ocr::build_latin_factory(
        cache.path(),
        Device::Cpu,
        &pc_cli::ocr::LatinModelFile {
            file_name: "toy_det.onnx",
            sha256: TOY_DET_SHA256,
        },
        &pc_cli::ocr::LatinModelFile {
            file_name: "toy_rec.onnx",
            sha256: TOY_REC_SHA256,
        },
    )
    .unwrap_or_else(|e| panic!("toy files with matching digests build a factory: {e:?}"));
    for lang in [None, Some(Language::Japanese), Some(Language::English)] {
        let engine = factory
            .engine_for(lang)
            .unwrap_or_else(|| panic!("{lang:?} has no engine"));
        assert_eq!(
            engine.recognize(&one_line_crop()).unwrap(),
            "Lati",
            "{lang:?}"
        );
    }
}

/// B1: needs the toy file; with the reference order (PLAN D3) no session is built, but this test
/// cannot observe that. §16.57 item 3 "wrong hash", through the seam: a real ONNX file whose
/// digest is not the expected one is refused on its digest, naming its path and both digests,
/// and the recogniser (whose digest matches) is not reported.
#[cfg(feature = "onnx")]
#[test]
fn a_valid_onnx_file_with_an_unexpected_digest_is_refused_on_its_digest() {
    let det_bytes = std::fs::read(lo4b_toy("det_ok.onnx")).unwrap();
    let rec_bytes = std::fs::read(lo4b_toy("rec_ok.onnx")).unwrap();
    let cache = tempfile::tempdir().unwrap();
    let dir = models_dir(cache.path());
    let det = put(&dir, "toy_det.onnx", &det_bytes);
    put(&dir, "toy_rec.onnx", &rec_bytes);
    let message = model_message(pc_cli::ocr::build_latin_factory(
        cache.path(),
        Device::Cpu,
        &pc_cli::ocr::LatinModelFile {
            file_name: "toy_det.onnx",
            sha256: DETECTOR_SHA256,
        },
        &pc_cli::ocr::LatinModelFile {
            file_name: "toy_rec.onnx",
            sha256: TOY_REC_SHA256,
        },
    ));
    assert!(message.contains("sha256"), "{message}");
    assert!(message.contains(&det.display().to_string()), "{message}");
    assert!(message.contains(DETECTOR_SHA256), "{message}");
    assert!(message.contains(TOY_DET_SHA256), "{message}");
    assert!(
        !message.contains(TOY_REC_SHA256),
        "the recogniser matched: {message}"
    );
}

// ------------------------------------------------------------------ DEVIATION(33) at the dispatch

/// §16.57 item 9 / §14 item 33: "the engine dispatch in `crates/pc-cli` ... will carry
/// [`DEVIATION(33)`] when written". Pins only that the marker is in the file that holds the
/// dispatch, next to the dispatch function: within the 5 lines above `fn build_factory_for_engine`.
#[test]
fn the_ocr_dispatch_carries_the_deviation_33_marker() {
    let source =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ocr.rs")).unwrap();
    let lines: Vec<&str> = source.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.contains("pub fn build_factory_for_engine("))
        .expect("the dispatch function is in src/ocr.rs");
    let window = &lines[at.saturating_sub(5)..at];
    assert!(
        window.iter().any(|l| l.contains("DEVIATION(33)")),
        "{window:#?}"
    );
}

// ------------------------------------------------------------------ manga arm of the dispatch

/// §16.57 item 2: the default `"manga_ocr"` keeps the pre-existing path. PLAN section 2 defines
/// "unchanged" as: the dispatch's `MangaOcr` arm IS the call `build_factory_for_device(cache_root,
/// device)`, the function every pre-existing manga test (`g3_ocr_seam_cuda_path.rs`, `ocr.rs`'s
/// unit tests) exercises. A source pin, like the `DEVIATION(33)` test: it reads the body of
/// `build_factory_for_engine` in `src/ocr.rs` (from its `pub fn` line to the next line that is
/// exactly `}`) with all whitespace removed. Red if the arm re-implements the manga path (e.g.
/// without the sha256 check), wraps it, or calls something else. It does NOT pin that
/// `build_factory_for_device`'s own body is unchanged; that is reviewable in the diff only.
#[test]
fn the_dispatch_sends_manga_ocr_straight_to_build_factory_for_device() {
    let source =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ocr.rs")).unwrap();
    let lines: Vec<&str> = source.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.contains("pub fn build_factory_for_engine("))
        .expect("the dispatch function is in src/ocr.rs");
    let len = lines[at..]
        .iter()
        .position(|l| *l == "}")
        .expect("the dispatch function ends with a line `}`");
    let body: String = lines[at..at + len]
        .concat()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    assert!(
        body.contains("OcrEngine::MangaOcr=>build_factory_for_device(cache_root,device),"),
        "{body}"
    );
    assert_eq!(
        body.matches("OcrEngine::MangaOcr").count(),
        1,
        "one manga arm: {body}"
    );
}
