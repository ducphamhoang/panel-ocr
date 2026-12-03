//! Task LO-6 -- the `panel-ocr` binary with `[preprocessor] ocr_engine = "latin"` (spec §16.57
//! items 2, 3, 4 and 9). These run the real binary (`CARGO_BIN_EXE_panel-ocr`), because the risk
//! this task carries is the WIRING from the loaded profile to the factory in `run_ocr` /
//! `run_clean`, which a library-level test of `build_factory_for_engine` cannot see (cookbook
//! rule 12).
//!
//! No test here runs an ONNX graph or needs a model file: every Latin outcome asserted is a
//! startup refusal (missing files, `device = "cuda"`, the `clean` decision) or a run that never
//! builds an OCR engine (`ocr_enabled = false`). Both tiers run every test; where the default tier
//! (no `onnx`) must give a different message, the expectation branches on `cfg!(feature = "onnx")`
//! and never skips.
//!
//! The two `clean` tests pin PLAN D6's RECOMMENDED option (loud refusal at startup while OCR is
//! on), which is PENDING THE MAINTAINER'S RULING: if another option is ruled, these two tests are
//! replaced through the joint-architect route before freezing (cookbook rule 8), not edited by an
//! implementer.
//!
//! FROZEN once committed (CLAUDE.md step 2).

use image::{Rgb, RgbImage};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const DEFAULT_ENGINE_LINE: &str = "ocr_engine                   = \"manga_ocr\"";
const DEFAULT_DEVICE_LINE: &str = "device                       = \"cpu\"";
const DEFAULT_OCR_ENABLED_LINE: &str = "ocr_enabled                  = true";

/// Every variable the binary's config and cache discovery reads (`crates/pc-cli/src/paths.rs`:
/// `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `HOME`, `APPDATA`, `LOCALAPPDATA`) points into the test's
/// own temporary directory, so the developer's or CI runner's app config (which may name a
/// profile, a cache root or be invalid) cannot change the outcome; `RUST_LOG` is removed so no
/// extra log line reaches stderr. The cache root is also passed explicitly (`--cache-dir`).
fn run(dir: &Path, args: &[&str]) -> Output {
    let home = dir.join("home");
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
    command
        .env_remove("RUST_LOG")
        .args(args)
        .output()
        .expect("run panel-ocr")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn write_page(dir: &Path) -> PathBuf {
    let mut image = RgbImage::from_pixel(64, 64, Rgb([255, 255, 255]));
    for y in 16..32 {
        for x in 16..32 {
            image.put_pixel(x, y, Rgb([20, 20, 20]));
        }
    }
    let path = dir.join("page01.png");
    image.save(&path).unwrap();
    path
}

/// The shipped default profile with each `(line, replacement)` applied; each line must occur
/// exactly once, so a reformatted default profile fails here instead of silently testing the
/// default engine.
fn write_profile(dir: &Path, edits: &[(&str, &str)]) -> PathBuf {
    let mut toml = pc_config::DEFAULT_PROFILE_TOML.to_string();
    for (line, replacement) in edits {
        assert_eq!(
            toml.matches(line).count(),
            1,
            "premise: {line:?} occurs once"
        );
        toml = toml.replace(line, replacement);
    }
    let path = dir.join("profile.toml");
    std::fs::write(&path, toml).unwrap();
    path
}

const LATIN: (&str, &str) = (DEFAULT_ENGINE_LINE, "ocr_engine = \"latin\"");
const CUDA: (&str, &str) = (DEFAULT_DEVICE_LINE, "device = \"cuda\"");
const OCR_OFF: (&str, &str) = (DEFAULT_OCR_ENABLED_LINE, "ocr_enabled = false");

/// `panel-ocr ocr <page> --detector mock --profile-path <p> --cache-dir <c> --output <o>`.
fn ocr(dir: &Path, profile: &Path) -> (Output, PathBuf) {
    let page = write_page(dir);
    let report = dir.join("report.csv");
    let output = run(
        dir,
        &[
            "ocr",
            page.to_str().unwrap(),
            "--detector",
            "mock",
            "--profile-path",
            profile.to_str().unwrap(),
            "--cache-dir",
            dir.join("cache").to_str().unwrap(),
            "--output",
            report.to_str().unwrap(),
        ],
    );
    (output, report)
}

/// `panel-ocr clean <page> --detector mock --profile-path <p> --cache-dir <c> --output-dir <o>`.
fn clean(dir: &Path, profile: &Path) -> (Output, PathBuf) {
    let page = write_page(dir);
    let out = dir.join("out");
    let output = run(
        dir,
        &[
            "clean",
            page.to_str().unwrap(),
            "--detector",
            "mock",
            "--profile-path",
            profile.to_str().unwrap(),
            "--cache-dir",
            dir.join("cache").to_str().unwrap(),
            "--output-dir",
            out.to_str().unwrap(),
        ],
    );
    (output, out)
}

/// "Before any page": exit 1 (fatal, §5.5), no report file, nothing on stdout (no report, no
/// batch summary).
fn assert_refused_at_startup(output: &Output, report: &Path) {
    assert_eq!(output.status.code(), Some(1), "{}", stderr(output));
    assert!(!report.exists(), "a startup refusal writes no report");
    assert!(
        output.stdout.is_empty(),
        "a startup refusal prints neither a report nor a summary: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

/// §16.57 item 2 (the key selects the engine for the `ocr` command) and item 4 ("With the Latin
/// engine selected and a file absent the run stops at startup with a message that names
/// `models download --include-optional`"). With `onnx`: the Latin files are what is missing, not
/// manga-ocr's encoder. Without `onnx`: the LATIN engine's unavailability (PLAN D7). Red if
/// `run_ocr` keeps calling the manga-only factory.
#[test]
fn ocr_with_a_latin_profile_stops_at_startup_on_the_latin_models() {
    let dir = tempfile::tempdir().unwrap();
    let profile = write_profile(dir.path(), &[LATIN]);
    let (output, report) = ocr(dir.path(), &profile);
    let err = stderr(&output);
    assert_refused_at_startup(&output, &report);
    assert!(!err.contains("encoder_model.onnx"), "{err}");
    assert!(err.contains("Latin"), "{err}");
    if cfg!(feature = "onnx") {
        assert!(err.contains("PP-OCRv3_mobile_det.onnx"), "{err}");
        assert!(err.contains("latin_PP-OCRv5_mobile_rec.onnx"), "{err}");
        assert!(
            err.contains("panel-ocr models download --include-optional"),
            "{err}"
        );
    } else {
        assert!(err.contains("--features onnx"), "{err}");
    }
}

/// §16.57 item 3: "`device = "cuda"` with the Latin engine" is run-fatal "before any page", "no
/// silent fallback". The binary refuses at startup naming the Latin engine and the CPU remedy, in
/// both tiers (PLAN D3: device first). Red if the `ocr` path loads the Latin engine on the CPU
/// anyway, or reports a missing file instead.
#[test]
fn ocr_with_a_latin_profile_and_device_cuda_is_refused_at_startup() {
    let dir = tempfile::tempdir().unwrap();
    let profile = write_profile(dir.path(), &[LATIN, CUDA]);
    let (output, report) = ocr(dir.path(), &profile);
    let err = stderr(&output);
    assert_refused_at_startup(&output, &report);
    assert!(err.contains("Latin"), "{err}");
    assert!(err.contains("device = \"cpu\""), "{err}");
    assert!(!err.contains("PP-OCRv3_mobile_det.onnx"), "{err}");
}

/// §16.57 item 2: default `"manga_ocr"`. A profile WITHOUT the `ocr_engine` line takes the manga
/// path exactly as before (onnx: manga-ocr's missing-encoder refusal naming the plain
/// `models download`; default tier: the verbatim manga-ocr unavailability). Red if an absent key
/// selects the Latin engine or the manga message changes.
#[test]
fn ocr_without_the_ocr_engine_key_uses_the_manga_default() {
    let dir = tempfile::tempdir().unwrap();
    let profile = write_profile(dir.path(), &[(DEFAULT_ENGINE_LINE, "")]);
    let (output, report) = ocr(dir.path(), &profile);
    let err = stderr(&output);
    assert_refused_at_startup(&output, &report);
    assert!(!err.contains("Latin"), "{err}");
    assert!(!err.contains("--include-optional"), "{err}");
    if cfg!(feature = "onnx") {
        assert!(err.contains("managed model is missing"), "{err}");
        assert!(err.contains("encoder_model.onnx"), "{err}");
        assert!(err.contains("panel-ocr models download"), "{err}");
    } else {
        assert!(
            err.contains("the manga-ocr engine is not available in this build"),
            "{err}"
        );
    }
}

/// PENDING RULING (PLAN D6, recommended option "loud refusal"). §16.57 item 9 leaves open whether
/// `clean` uses the Latin engine; §14 item 7: "an opt-in setting must not silently behave
/// differently". So `clean` with `ocr_engine = "latin"` and OCR on refuses at startup, before any
/// model lookup (no missing-file text) and before any page (no output directory content, no
/// stdout), naming `clean`, the key and both ways out. Red if `clean` silently reads with
/// manga-ocr (onnx tier: a manga missing-model message; default tier: manga's unavailability),
/// or uses the Latin engine (a Latin missing-file message).
#[test]
fn clean_with_the_latin_engine_and_ocr_on_is_refused_at_startup() {
    let dir = tempfile::tempdir().unwrap();
    let profile = write_profile(dir.path(), &[LATIN]);
    let (output, out) = clean(dir.path(), &profile);
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(
        output.stdout.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(
        !out.exists() || std::fs::read_dir(&out).unwrap().next().is_none(),
        "nothing may be exported"
    );
    assert!(err.contains("`clean`"), "{err}");
    assert!(err.contains("ocr_engine"), "{err}");
    assert!(err.contains("ocr_engine = \"manga_ocr\""), "{err}");
    assert!(err.contains("ocr_enabled = false"), "{err}");
    assert!(!err.contains("missing"), "{err}");
    assert!(!err.contains("not available in this build"), "{err}");
}

/// PENDING RULING (PLAN D6), the scope of the refusal: with OCR off, `clean` builds no OCR
/// engine, so `ocr_engine = "latin"` changes nothing and the mock run exports the page and exits
/// 0. Red if the refusal ignores `ocr_enabled`.
#[test]
fn clean_with_the_latin_engine_and_ocr_off_runs_and_exports_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let profile = write_profile(dir.path(), &[LATIN, OCR_OFF]);
    let (output, out) = clean(dir.path(), &profile);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(out.join("page01_clean.png").exists(), "{}", out.display());
}
