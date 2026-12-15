//! Router-required / startup model check (brief `router-required-autodownload_v01`, 2026-12-14),
//! the binary half: WHERE the check runs (cookbook rule 12: the risk is the wiring in `run_clean`
//! / `run_ocr`, so these run the real `panel-ocr`). Maintainer: "mỗi lần mở app, app kiểm tra
//! model, nếu chưa có thì tải" (every time the app starts it checks the models and downloads
//! whatever is missing).
//!
//! Requirements, each test names its own:
//!   * W1 (brief step 2): an ONNX `clean` / `ocr` (the default `--detector onnx`, in an `onnx`
//!     build) runs the check before anything else; with an empty cache it names the five required
//!     models, then exits 1 naming `panel-ocr models download`, exporting nothing. (Amended
//!     2026-12-15, brief `models_startup-prompt_impl_v01`: these spawns are not on a terminal, so
//!     the check now refuses without downloading -- "not an interactive terminal" -- instead of
//!     announcing a download that the dead proxy then fails. `rq2_startup_prompt_cli.rs` pins that
//!     no connection is made at all.)
//!   * W2 (brief step 2): `--detector mock` never triggers it (nor `--detector replay:`, the other
//!     non-ONNX detector).
//!   * W3 (brief step 2): `models *`, `cache *`, `profile *`, `--help`, `--version` never trigger it.
//!   * W4: a build WITHOUT `onnx` never triggers it (it cannot run the ONNX path, so a download
//!     would be wasted); it keeps refusing with the no-`onnx` message.
//!   * W5 (implementation addition, flagged in the report): `PANEL_OCR_SKIP_MODEL_CHECK=1` turns
//!     the check off; an ONNX run then resolves models lazily as before the check existed.
//!
//! No network: every spawn points the proxy variables (`HTTPS_PROXY` & co., `NO_PROXY` removed) at
//! a closed local port, so a request the production transport did make would fail at once with a
//! connection error. (Until 2026-12-15 that was the "offline" failure W1 asserted; since the
//! startup prompt, a run off a terminal never reaches the transport. Measured 2026-12-14:
//! with `HTTPS_PROXY` pointed at a listening local socket, the binary's first request arrived there
//! as `CONNECT github.com:443`, i.e. reqwest honours the variable in this build.) The skip switch
//! is deliberately NOT set by default here: W2 / W3 would pass vacuously with it. Every
//! config/cache discovery variable points into the test's own directory. Every spawn also removes
//! `CI` (added 2026-12-15, fix round 1 of the startup prompt: a set `CI` now also disables the
//! prompt, so the environment the suite runs in must not be an input).
//!
//! The announcement marker `required model(s)` is a literal fixed by this test, not read back from
//! the crate.
//!
//! FROZEN once committed.

use image::{Rgb, RgbImage};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The startup announcement's fixed words (stderr).
const ANNOUNCEMENT: &str = "required model(s)";
#[cfg(feature = "onnx")]
const REQUIRED_NAMES: [&str; 5] = [
    "comic-text-detector",
    "manga-ocr-encoder",
    "manga-ocr-decoder",
    "lama-manga-inpainter",
    "balloon-text-router",
];

fn panel_ocr(dir: &Path, args: &[&OsStr]) -> Output {
    panel_ocr_env(dir, args, &[])
}

/// [`panel_ocr`] with extra environment variables set last (fix round 1: the skip switch's values).
fn panel_ocr_env(dir: &Path, args: &[&OsStr], extra_env: &[(&str, &str)]) -> Output {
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
    for key in [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ] {
        command.env(key, "http://127.0.0.1:9");
    }
    command
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .env_remove("PANEL_OCR_SKIP_MODEL_CHECK")
        .env_remove("RUST_LOG")
        .env_remove("CI")
        .envs(extra_env.iter().copied())
        .args(args)
        .output()
        .expect("run panel-ocr")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn write_page(dir: &Path) -> PathBuf {
    let image = RgbImage::from_pixel(64, 64, Rgb([255, 255, 255]));
    let path = dir.join("page01.png");
    image.save(&path).unwrap();
    path
}

/// The default profile with OCR off, so a mock run needs no OCR model either (as `x1_cli.rs`).
fn write_no_ocr_profile(dir: &Path) -> PathBuf {
    let path = dir.join("no-ocr.toml");
    let profile = pc_config::DEFAULT_PROFILE_TOML.replace(
        "ocr_enabled                  = true",
        "ocr_enabled                  = false",
    );
    assert_ne!(profile, pc_config::DEFAULT_PROFILE_TOML, "premise: OCR off");
    std::fs::write(&path, profile).unwrap();
    path
}

fn models_dir(dir: &Path) -> PathBuf {
    dir.join("cache").join("models")
}

/// Names of the files in the models directory (none when it does not exist).
#[cfg(feature = "onnx")]
fn model_files(dir: &Path) -> Vec<String> {
    std::fs::read_dir(models_dir(dir)).map_or_else(
        |_| Vec::new(),
        |entries| {
            entries
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        },
    )
}

/// `panel-ocr <sub> <page> --profile-path <no-ocr> --cache-dir <dir>/cache [extra...]`.
fn run_on_page(dir: &Path, sub: &str, extra: &[&str]) -> Output {
    let page = write_page(dir);
    let profile = write_no_ocr_profile(dir);
    let cache = dir.join("cache");
    let mut args: Vec<&OsStr> = vec![
        OsStr::new(sub),
        page.as_os_str(),
        OsStr::new("--profile-path"),
        profile.as_os_str(),
        OsStr::new("--cache-dir"),
        cache.as_os_str(),
    ];
    args.extend(extra.iter().map(OsStr::new));
    panel_ocr(dir, &args)
}

/// W1's shared assertions for an ONNX run with an empty cache, off a terminal (amended
/// 2026-12-15: the refusal now says why nothing was downloaded).
#[cfg(feature = "onnx")]
fn assert_checked_announced_and_refused(dir: &Path, output: &Output) {
    let err = stderr(output);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(err.contains(ANNOUNCEMENT), "{err}");
    assert!(err.contains("not an interactive terminal"), "{err}");
    for name in REQUIRED_NAMES {
        assert!(err.contains(name), "{name} missing from: {err}");
    }
    assert!(err.contains("931568442 bytes in total"), "{err}");
    assert!(err.contains("panel-ocr models download"), "{err}");
    assert!(!err.contains("--include-optional"), "{err}");
    assert_eq!(model_files(dir), Vec::<String>::new(), "nothing installed");
}

#[cfg(feature = "onnx")]
#[test]
// W1 for `clean`: red if the check is not wired into `clean` (the run would go on to the lazy
// per-provider refusal, which names no `required model(s)`), if it names another set, if its
// failure is not run-fatal (exit 2 / 0) or names the optional flag, or (since 2026-12-15) if the
// refusal does not say the run is not on an interactive terminal. Also: no page is exported.
fn an_onnx_clean_checks_the_required_models_first_and_exits_1_naming_models_download_off_a_terminal(
) {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let output = run_on_page(
        dir.path(),
        "clean",
        &["--output-dir", out.to_str().unwrap()],
    );
    assert_checked_announced_and_refused(dir.path(), &output);
    assert!(!out.exists(), "nothing may be exported");
}

#[cfg(feature = "onnx")]
#[test]
// W1 for `ocr` (default csv): red if the check is not wired into `ocr`. A refusal reached without
// it (the OCR factory's missing-file message) names no `required model(s)`. No report is written.
fn an_onnx_ocr_checks_the_required_models_first_and_exits_1_naming_models_download_off_a_terminal()
{
    let dir = tempfile::tempdir().unwrap();
    let report = dir.path().join("report.csv");
    let output = run_on_page(dir.path(), "ocr", &["--output", report.to_str().unwrap()]);
    assert_checked_announced_and_refused(dir.path(), &output);
    assert!(!report.exists(), "no report may be written");
}

#[test]
// W2: `--detector mock` with an empty cache runs to completion (exit 0) without announcing,
// fetching or creating anything in the models directory. Red if the check runs for every
// detector (its refusal off a terminal would then make this run exit 1).
fn a_mock_clean_never_runs_the_startup_check() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let output = run_on_page(
        dir.path(),
        "clean",
        &["--detector", "mock", "--output-dir", out.to_str().unwrap()],
    );
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(0), "{err}");
    assert!(!err.contains(ANNOUNCEMENT), "{err}");
    assert!(!models_dir(dir.path()).exists(), "{err}");
    assert!(out.join("page01_clean.png").exists(), "{err}");
}

#[test]
// W2 for the other non-ONNX detector: a replay run whose fixture is missing for the page fails
// that page (exit 2, per-image) -- it gets that far only because no startup check stopped it
// first. Red if the check runs for replay too (exit 1 with the announcement).
fn a_replay_clean_never_runs_the_startup_check() {
    let dir = tempfile::tempdir().unwrap();
    let replay = dir.path().join("replay");
    std::fs::create_dir_all(&replay).unwrap();
    let detector = format!("replay:{}", replay.display());
    let out = dir.path().join("out");
    let output = run_on_page(
        dir.path(),
        "clean",
        &[
            "--detector",
            &detector,
            "--output-dir",
            out.to_str().unwrap(),
        ],
    );
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(2), "{err}");
    assert!(!err.contains(ANNOUNCEMENT), "{err}");
    assert!(!models_dir(dir.path()).exists(), "{err}");
}

#[test]
// W3: none of the management commands, nor `--help` / `--version`, runs the check. Each would
// otherwise print the announcement (the cache is empty) and `pc_models::install` would create the
// models directory before its first fetch; neither may happen. Red if the check is hoisted into
// `run` for every subcommand.
fn management_commands_help_and_version_never_run_the_startup_check() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let cache = cache.to_str().unwrap();
    let cases: [&[&str]; 9] = [
        &["models", "path", "--cache-dir", cache],
        &["models", "verify", "--cache-dir", cache],
        &["cache", "show", "--cache-dir", cache],
        &["cache", "clear", "--images", "--cache-dir", cache],
        &["profile", "list"],
        &["--help"],
        &["--version"],
        &["clean", "--help"],
        &["ocr", "--help"],
    ];
    for args in cases {
        let argv: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let output = panel_ocr(dir.path(), &argv);
        let err = stderr(&output);
        assert!(!err.contains(ANNOUNCEMENT), "{args:?}: {err}");
        assert!(
            !models_dir(dir.path()).exists(),
            "{args:?} created the models directory: {err}"
        );
    }
}

#[cfg(not(feature = "onnx"))]
#[test]
// W4: in a build without `onnx` the default detector still refuses with the no-`onnx` message and
// never announces a download. Red if the check runs before the build can tell it is useless.
fn a_build_without_onnx_never_runs_the_startup_check() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    let output = run_on_page(
        dir.path(),
        "clean",
        &["--output-dir", out.to_str().unwrap()],
    );
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(err.contains("not available in this build"), "{err}");
    assert!(!err.contains(ANNOUNCEMENT), "{err}");
    assert!(!models_dir(dir.path()).exists(), "{err}");
}

#[cfg(feature = "onnx")]
#[test]
// W5: with `PANEL_OCR_SKIP_MODEL_CHECK=1` an ONNX `clean` announces nothing and fetches nothing;
// the detector is resolved lazily and refused as before the check existed ("managed model is
// missing", naming the command), exit 1, and the models directory is never created. Red if the
// switch is ignored (the announcement appears and `install` creates the directory) or if it skips
// more than the check (no refusal, exit 0).
fn the_skip_switch_turns_the_startup_check_off_and_leaves_the_lazy_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let page = write_page(dir.path());
    let profile = write_no_ocr_profile(dir.path());
    let cache = dir.path().join("cache");
    let out = dir.path().join("out");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_panel-ocr"))
        .envs(
            [
                "XDG_CONFIG_HOME",
                "XDG_CACHE_HOME",
                "HOME",
                "APPDATA",
                "LOCALAPPDATA",
            ]
            .map(|key| (key, home.as_os_str())),
        )
        .envs(
            [
                "HTTPS_PROXY",
                "https_proxy",
                "HTTP_PROXY",
                "http_proxy",
                "ALL_PROXY",
                "all_proxy",
            ]
            .map(|key| (key, OsStr::new("http://127.0.0.1:9"))),
        )
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .env_remove("RUST_LOG")
        .env_remove("CI")
        .env("PANEL_OCR_SKIP_MODEL_CHECK", "1")
        .args([OsStr::new("clean"), page.as_os_str()])
        .args([OsStr::new("--profile-path"), profile.as_os_str()])
        .args([OsStr::new("--cache-dir"), cache.as_os_str()])
        .args([OsStr::new("--output-dir"), out.as_os_str()])
        .output()
        .expect("run panel-ocr");
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(!err.contains(ANNOUNCEMENT), "{err}");
    assert!(err.contains("managed model is missing"), "{err}");
    assert!(err.contains("panel-ocr models download"), "{err}");
    assert!(!models_dir(dir.path()).exists(), "{err}");
}

// ------------------------------------------------------------------ fix round 1 (2026-12-14)

/// The default profile with OCR off and `[text_detector] model_path` set to `model_path`
/// (a TOML literal string, so no escaping is involved).
#[cfg(feature = "onnx")]
fn write_override_profile(dir: &Path, model_path: &Path) -> PathBuf {
    let path = dir.join("override.toml");
    let line = "model_path                   = \"\"        # empty = use managed cache";
    let profile = std::fs::read_to_string(write_no_ocr_profile(dir))
        .unwrap()
        .replace(line, &format!("model_path = '{}'", model_path.display()));
    assert!(
        profile.contains(&format!("model_path = '{}'", model_path.display())),
        "premise: override set"
    );
    std::fs::write(&path, profile).unwrap();
    path
}

/// `panel-ocr <sub> <page> --profile-path <profile> --cache-dir <dir>/cache [extra...]`.
#[cfg(feature = "onnx")]
fn run_with_profile(dir: &Path, sub: &str, profile: &Path, extra: &[&OsStr]) -> Output {
    let page = write_page(dir);
    let cache = dir.join("cache");
    let mut args: Vec<&OsStr> = vec![
        OsStr::new(sub),
        page.as_os_str(),
        OsStr::new("--profile-path"),
        profile.as_os_str(),
        OsStr::new("--cache-dir"),
        cache.as_os_str(),
    ];
    args.extend_from_slice(extra);
    panel_ocr(dir, &args)
}

/// D5's shared assertions for an overridden run over an empty cache, off a terminal: the check
/// still runs (exit 1, the plain `models download` named) but names exactly the four
/// non-detector `Required` models and their 836,898,686-byte total (931,568,442 - 94,669,756, by
/// hand), never `comic-text-detector`; nothing is installed. (Amended 2026-12-15: the run off a
/// terminal refuses instead of "downloading", so the count is matched without that word.)
#[cfg(feature = "onnx")]
fn assert_checked_without_the_detector(dir: &Path, output: &Output) {
    let err = stderr(output);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(err.contains("4 required model(s)"), "{err}");
    assert!(err.contains("not an interactive terminal"), "{err}");
    for name in [
        "manga-ocr-encoder",
        "manga-ocr-decoder",
        "lama-manga-inpainter",
        "balloon-text-router",
    ] {
        assert!(err.contains(name), "{name} missing from: {err}");
    }
    assert!(!err.contains("comic-text-detector"), "{err}");
    assert!(err.contains("836898686 bytes in total"), "{err}");
    assert!(err.contains("panel-ocr models download"), "{err}");
    assert_eq!(model_files(dir), Vec::<String>::new(), "nothing installed");
}

#[cfg(feature = "onnx")]
#[test]
// D5 (MAJOR), `clean --model-path <existing file>`: the detector the run will read is the override,
// so the startup check neither requires nor announces the managed `comic-text-detector`; the other
// four `Required` models are still checked (named in the off-terminal refusal since 2026-12-15).
// Red if the detector stays in the checked set while an override is in effect.
fn a_clean_with_a_model_path_override_checks_the_other_four_models_but_not_the_detector() {
    let dir = tempfile::tempdir().unwrap();
    let detector = dir.path().join("my-detector.onnx");
    std::fs::write(&detector, b"not a real model").unwrap();
    let out = dir.path().join("out");
    let output = run_on_page(
        dir.path(),
        "clean",
        &[
            "--model-path",
            detector.to_str().unwrap(),
            "--output-dir",
            out.to_str().unwrap(),
        ],
    );
    assert_checked_without_the_detector(dir.path(), &output);
    assert!(!out.exists(), "nothing may be exported");
}

#[cfg(feature = "onnx")]
#[test]
// D5 (MAJOR), the profile's `[text_detector] model_path` override, on BOTH `clean` and `ocr`
// (`ocr` has no `--model-path`; the profile key is its only override). Same property as above.
// Red if either command ignores the profile override when choosing what the check requires.
fn a_profile_model_path_override_leaves_the_detector_out_of_the_check_for_clean_and_ocr() {
    for sub in ["clean", "ocr"] {
        let dir = tempfile::tempdir().unwrap();
        let detector = dir.path().join("my-detector.onnx");
        std::fs::write(&detector, b"not a real model").unwrap();
        let profile = write_override_profile(dir.path(), &detector);
        let target = dir.path().join("target-out");
        let target_flag = if sub == "clean" {
            "--output-dir"
        } else {
            "--output"
        };
        let output = run_with_profile(
            dir.path(),
            sub,
            &profile,
            &[OsStr::new(target_flag), target.as_os_str()],
        );
        assert_checked_without_the_detector(dir.path(), &output);
        assert!(!target.exists(), "{sub}: nothing may be written");
    }
}

#[cfg(feature = "onnx")]
#[test]
// D5 (MAJOR), a typo'd override with an empty cache: the run is refused with the EXISTING
// override-path error of `models::resolve_detector_model` ("model path `<p>` supplied by <source>
// does not exist", its two sources) BEFORE any download -- no announcement, no models directory.
// Red if the typo is discovered only after the ~837 MB download (announcement present), or with
// a second wording.
fn a_typoed_detector_override_is_refused_before_any_download() {
    // `clean --model-path`.
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("typo-detector.onnx");
    let out = dir.path().join("out");
    let output = run_on_page(
        dir.path(),
        "clean",
        &[
            "--model-path",
            missing.to_str().unwrap(),
            "--output-dir",
            out.to_str().unwrap(),
        ],
    );
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(
        err.contains(&format!(
            "model path `{}` supplied by --model-path does not exist",
            missing.display()
        )),
        "{err}"
    );
    assert!(!err.contains(ANNOUNCEMENT), "{err}");
    assert!(!models_dir(dir.path()).exists(), "{err}");
    assert!(!out.exists(), "{err}");

    // `ocr` with the profile's `model_path`.
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("typo-detector.onnx");
    let profile = write_override_profile(dir.path(), &missing);
    let report = dir.path().join("report.csv");
    let output = run_with_profile(
        dir.path(),
        "ocr",
        &profile,
        &[OsStr::new("--output"), report.as_os_str()],
    );
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(
        err.contains(&format!(
            "model path `{}` supplied by profile [text_detector].model_path does not exist",
            missing.display()
        )),
        "{err}"
    );
    assert!(!err.contains(ANNOUNCEMENT), "{err}");
    assert!(!models_dir(dir.path()).exists(), "{err}");
    assert!(!report.exists(), "{err}");
}

/// Environment variable naming a directory that holds the five real `Required` model files under
/// their registry file names (e.g. a populated `panel-ocr models path`), for the opt-in test below.
#[cfg(feature = "onnx")]
const REAL_MODELS_DIR_ENV: &str = "PANEL_OCR_REAL_MODELS_DIR";

#[cfg(feature = "onnx")]
#[test]
#[ignore = "opt-in: needs PANEL_OCR_REAL_MODELS_DIR (the five real required model files) and ONNX Runtime"]
// D5 (MAJOR), the brief's literal scenario, which needs the real ~837 MB of non-detector models
// and so cannot run in CI: the four non-detector `Required` models present and valid in the
// cache, `comic-text-detector` ABSENT from it, `--model-path` pointing at the real detector file
// outside the cache, dead proxy. The run gets past the startup check -- no announcement -- and
// completes (exit 0, the page exported); the cache still has no detector file. Red if the check
// still requires the managed detector (`required model(s)` named, then exit 1: off a terminal
// the check refuses since 2026-12-15, before that the dead proxy failed the fetch).
fn opt_in_real_models_an_overridden_detector_absent_from_the_cache_needs_no_download() {
    let source = PathBuf::from(std::env::var_os(REAL_MODELS_DIR_ENV).unwrap_or_else(|| {
        panic!("{REAL_MODELS_DIR_ENV} is not set: this opt-in test needs the real model files")
    }));
    let dir = tempfile::tempdir().unwrap();
    let models = models_dir(dir.path());
    std::fs::create_dir_all(&models).unwrap();
    for file in [
        "encoder_model.onnx",
        "decoder_model.onnx",
        "lama-manga.onnx",
        "comic-text-and-bubble-detector.onnx",
    ] {
        let from = source.join(file);
        if std::fs::hard_link(&from, models.join(file)).is_err() {
            std::fs::copy(&from, models.join(file)).unwrap();
        }
    }
    let detector = source.join("comictextdetector.pt.onnx");
    assert!(detector.is_file(), "premise: {}", detector.display());
    let out = dir.path().join("out");
    let output = run_on_page(
        dir.path(),
        "clean",
        &[
            "--model-path",
            detector.to_str().unwrap(),
            "--output-dir",
            out.to_str().unwrap(),
        ],
    );
    let err = stderr(&output);
    assert!(!err.contains(ANNOUNCEMENT), "{err}");
    assert_eq!(output.status.code(), Some(0), "{err}");
    assert!(out.join("page01_clean.png").exists(), "{err}");
    assert!(
        !models.join("comictextdetector.pt.onnx").exists(),
        "the managed detector must not be fetched"
    );
}

#[cfg(feature = "onnx")]
#[test]
// F1: `PANEL_OCR_SKIP_MODEL_CHECK` skips the check only for `1` or `true`, ASCII case-insensitive.
// Every other value -- `0`, `false`, the empty string, `yes`, `2` -- still runs it: on the empty
// cache it names the required models and (off a terminal, since 2026-12-15) refuses (exit 1).
// The skipping values produce no announcement and the lazy refusal instead ("managed model is
// missing", exit 1, no models directory). Red if `0` / `false` (or any non-listed value) skip, or if `true` /
// `TRUE` do not.
fn only_1_or_true_in_any_ascii_case_skips_the_startup_check() {
    for (value, skips) in [
        ("1", true),
        ("true", true),
        ("TRUE", true),
        ("True", true),
        ("0", false),
        ("false", false),
        ("", false),
        ("yes", false),
        ("2", false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let page = write_page(dir.path());
        let profile = write_no_ocr_profile(dir.path());
        let cache = dir.path().join("cache");
        let out = dir.path().join("out");
        let args: [&OsStr; 8] = [
            OsStr::new("clean"),
            page.as_os_str(),
            OsStr::new("--profile-path"),
            profile.as_os_str(),
            OsStr::new("--cache-dir"),
            cache.as_os_str(),
            OsStr::new("--output-dir"),
            out.as_os_str(),
        ];
        let output = panel_ocr_env(dir.path(), &args, &[("PANEL_OCR_SKIP_MODEL_CHECK", value)]);
        let err = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{value:?}: {err}");
        if skips {
            assert!(!err.contains(ANNOUNCEMENT), "{value:?} must skip: {err}");
            assert!(err.contains("managed model is missing"), "{value:?}: {err}");
            assert!(!models_dir(dir.path()).exists(), "{value:?}: {err}");
        } else {
            assert!(err.contains(ANNOUNCEMENT), "{value:?} must NOT skip: {err}");
            assert!(err.contains("931568442 bytes in total"), "{value:?}: {err}");
        }
    }
}

#[test]
// F2: `clean --help` and `ocr --help` tell the user about the startup check: the env var that
// skips it and the ~932 MB it may download. Literals fixed here. The ocr help keeps no
// `--include-optional` (the router is Required; `sd3_ocr_kind_cli.rs` pins that too). Red if
// either help lacks the note.
fn clean_and_ocr_help_name_the_skip_switch_and_the_932_mb_download() {
    let dir = tempfile::tempdir().unwrap();
    for sub in ["clean", "ocr"] {
        let output = panel_ocr(dir.path(), &[OsStr::new(sub), OsStr::new("--help")]);
        assert_eq!(output.status.code(), Some(0), "{sub}");
        let help = String::from_utf8_lossy(&output.stdout);
        assert!(
            help.contains("PANEL_OCR_SKIP_MODEL_CHECK=1"),
            "{sub}: {help}"
        );
        assert!(help.contains("932 MB"), "{sub}: {help}");
        assert!(help.contains("five required models"), "{sub}: {help}");
        assert!(!help.contains("--include-optional"), "{sub}: {help}");
    }
}

#[cfg(all(feature = "onnx", not(feature = "cuda")))]
#[test]
// F4: `ocr --detector onnx` with a profile `device = "cuda"` in a build without `cuda`, an empty
// cache and the dead proxy is refused with the exact device refusal (exit 1) and WITHOUT any
// download announcement: §16.36 item 6 orders the device refusal before model resolution, and a
// run that cannot use its device must not fetch ~932 MB first. The expected message comes from
// `pc_core::device::resolve` with the explicit CPU-only capability (the oracle `g1_c` uses), not
// from the CLI. Red if the device is resolved after the model check (`required model(s)` named --
// since 2026-12-15 in the off-terminal refusal, before that in the announcement -- instead of the
// device refusal).
fn an_onnx_ocr_with_a_cuda_profile_is_refused_before_any_download() {
    use pc_core::device::{resolve, Device, DeviceSupport};
    let refusal = resolve(Device::Cuda, DeviceSupport::CPU_ONLY)
        .expect_err("CPU-only refuses cuda")
        .message();
    let dir = tempfile::tempdir().unwrap();
    let profile = dir.path().join("cuda.toml");
    let text = pc_config::DEFAULT_PROFILE_TOML.replace(
        "device                       = \"cpu\"",
        "device                       = \"cuda\"",
    );
    assert_ne!(text, pc_config::DEFAULT_PROFILE_TOML, "premise: cuda");
    std::fs::write(&profile, text).unwrap();
    let report = dir.path().join("report.csv");
    let page = write_page(dir.path());
    let cache = dir.path().join("cache");
    let output = panel_ocr(
        dir.path(),
        &[
            OsStr::new("ocr"),
            page.as_os_str(),
            OsStr::new("--detector"),
            OsStr::new("onnx"),
            OsStr::new("--profile-path"),
            profile.as_os_str(),
            OsStr::new("--cache-dir"),
            cache.as_os_str(),
            OsStr::new("--output"),
            report.as_os_str(),
        ],
    );
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(err.contains(&refusal), "{err}");
    assert!(!err.contains(ANNOUNCEMENT), "{err}");
    assert!(!models_dir(dir.path()).exists(), "{err}");
    assert!(!report.exists(), "{err}");
}
