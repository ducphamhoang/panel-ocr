//! Task T5 (BR-5 / RT-6) -- `clean` / `ocr` with `[text_detector] balloon_router` (spec §16.59,
//! PENDING ratification; Fable ruling 4 "eager at `clean` startup, skipped exactly when the run
//! cannot reach the routing step", ruling 6 / 9 "`clean` only, `ocr` logs one WARN", ruling 7.1
//! analytics in original-image coordinates with `tb`/`tf`; proposal "Failure behaviour: model
//! missing while the key is on = a clear error naming `models download --include-optional` (no
//! silent fallback)"; "key off = no model read").
//!
//! Adapted from the engineer's draft `br5_router_cli.rs` (its `expected_size` test already landed
//! in T1's `br4_router_registry_cli.rs` and is not repeated) plus the architect's RT-6 items 2, 4,
//! 5, 6, 7 and Fable ruling 4's added `--skip-preprocess` / `--skip-mask` tests.
//!
//! Binary-level tests run the real `panel-ocr` (`CARGO_BIN_EXE_panel-ocr`), because the risk is
//! the WIRING from the loaded profile through `run_clean` / `run_ocr` (cookbook rule 12). Hermetic:
//! every discovery variable points into the test's own directory (as in `lo6_latin_cli.rs`), the
//! cache root is passed explicitly, no network. Both tiers run every binary-level test; the
//! refusals asserted here are ordered before any ONNX Runtime use (Fable ruling 4's check order:
//! key, skip condition, device, file presence, sha256, no-`onnx` refusal, session).
//!
//! The library-level success path injects the toy graph `router_ok.onnx` from `pc-detect`'s
//! `tests/data/br6/` (maintainer ruling 2026-12-05 extending §16.58 B1 to the router's toy graphs)
//! under its producer-pinned sha256, because the production digest pins the real 168 MB file.
//! The opt-in real-model test needs `$ROUTER_MODEL` and is `#[ignore]` (§7.2).
//!
//! FROZEN once committed.
//!
//! **Amended 2026-12-14 (maintainer decision "Router thành required."; brief
//! `router-required-autodownload_v01` step 3):** the router model is `Requirement::Required`, so
//! the refusals' remedy is the plain `panel-ocr models download`, never `--include-optional` (the
//! §16.46 item 11(b) LaMa precedent in `inpainter.rs`). `OPTIONAL_DOWNLOAD` is replaced by
//! `REQUIRED_DOWNLOAD` at its four uses, each now paired with a negative pin on
//! `--include-optional` (`contains` of the plain command alone would also accept the old text);
//! the two tests whose names said "optional download" are renamed
//! (`..._naming_the_required_download`). No other test in this file changed.

use pc_cli::router::{build_balloon_router, RouterModelFile};
use pc_config::BalloonRouterMode;
use pc_core::device::Device;
use pc_core::{Rect, StageError};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const ROUTER_NAME: &str = "balloon-text-router";
const ROUTER_FILE: &str = "comic-text-and-bubble-detector.onnx";
const ROUTER_SHA256: &str = "065744e91c0594ad8663aa8b870ce3fb27222942eded5a3cc388ce23421bd195";
/// Amended 2026-12-14: the router is Required, so its remedy is the plain download.
const REQUIRED_DOWNLOAD: &str = "panel-ocr models download";
const OPTIONAL_FLAG: &str = "--include-optional";
/// The toy graph and the sha256 its producer (`pc-detect/tests/oracle/br6_router_toy_models.py`)
/// printed; the same literal `pc-detect/tests/br6_router_onnx.rs` pins.
const TOY_GRAPH: &str = "router_ok.onnx";
const TOY_SHA256: &str = "0238dcdc46f60f238a0b0c24923f9a20a28d0bc8f1519bbe1a9e7505b05e31e3";

fn panel_ocr(dir: &Path, args: &[&OsStr]) -> Output {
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

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A 64x64 white page with one dark square, and a replay fixture for it holding one block over the
/// square, so a run has a block to route (the router is never called on a page without blocks).
fn write_page_and_replay(dir: &Path) -> (PathBuf, PathBuf) {
    let mut image = image::RgbImage::from_pixel(64, 64, image::Rgb([255, 255, 255]));
    for y in 16..32 {
        for x in 16..32 {
            image.put_pixel(x, y, image::Rgb([20, 20, 20]));
        }
    }
    let page = dir.join("page01.png");
    image.save(&page).unwrap();
    let replay = dir.join("replay");
    let mut mask = image::GrayImage::new(64, 64);
    for y in 16..32 {
        for x in 16..32 {
            mask.put_pixel(x, y, image::Luma([255]));
        }
    }
    pc_detect::write_replay_fixture(
        &replay,
        "page01",
        &mask,
        &[pc_detect::RawBlock {
            rect: Rect::new(14, 14, 34, 34),
            class_index: 0,
            confidence: 0.9,
        }],
    );
    (page, replay)
}

/// OCR and inpainting off (no manga-ocr or LaMa model needed) and the router set to `mode`.
fn write_profile(dir: &Path, mode: &str) -> PathBuf {
    let path = dir.join(format!("profile-{mode}.toml"));
    std::fs::write(
        &path,
        format!(
            "[preprocessor]\nocr_enabled = false\n\n[inpainter]\ninpainting_enabled = false\n\n\
             [text_detector]\nballoon_router = \"{mode}\"\n"
        ),
    )
    .unwrap();
    path
}

fn cache_root(dir: &Path) -> PathBuf {
    dir.join("cache")
}

fn models_dir(dir: &Path) -> PathBuf {
    pc_cli::paths::models_dir(&cache_root(dir))
}

fn files_under(dir: &Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |entries| entries.count())
}

/// `panel-ocr clean <page> --detector replay:<r> --profile-path <p> --cache-dir <c>
/// --output-dir <out> [extra...]`.
fn clean(dir: &Path, mode: &str, out: &str, extra: &[&str]) -> (Output, PathBuf) {
    let (page, replay) = write_page_and_replay(dir);
    let profile = write_profile(dir, mode);
    let out = dir.join(out);
    let detector = format!("replay:{}", replay.display());
    let cache = cache_root(dir);
    let mut args: Vec<&OsStr> = vec![
        OsStr::new("clean"),
        page.as_os_str(),
        OsStr::new("--detector"),
        OsStr::new(&detector),
        OsStr::new("--profile-path"),
        profile.as_os_str(),
        OsStr::new("--cache-dir"),
        cache.as_os_str(),
        OsStr::new("--output-dir"),
        out.as_os_str(),
    ];
    args.extend(extra.iter().map(OsStr::new));
    (panel_ocr(dir, &args), out)
}

fn write_corrupt_router_file(dir: &Path) {
    std::fs::create_dir_all(models_dir(dir)).unwrap();
    std::fs::write(models_dir(dir).join(ROUTER_FILE), [0_u8; 16]).unwrap();
}

// ------------------------------------------------------------------ startup refusals (binary)

#[test]
// R17 (proposal "model missing while the key is on = a clear error ... no silent fallback"; Fable
// ruling 4 "run-fatal exit 1 before any page"): key on + router file absent = exit 1, nothing
// exported, and the message names the key, the registry entry, the managed file and the exact
// command that fetches a required model (amended 2026-12-14: not the optional one). Red on a silent fallback (exit 0, page cleaned without
// routing), on a lazy refusal that first exports (or exits 2 per image), or on a message that
// omits the remedy or the file.
fn clean_with_the_router_on_and_no_router_file_refuses_before_any_page_naming_the_required_download(
) {
    let dir = tempfile::tempdir().unwrap();
    let (output, out) = clean(dir.path(), "lenient", "out", &[]);
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{err}");
    for needle in [
        "text_detector.balloon_router",
        ROUTER_NAME,
        ROUTER_FILE,
        REQUIRED_DOWNLOAD,
    ] {
        assert!(err.contains(needle), "{needle:?} missing from: {err}");
    }
    assert!(!err.contains(OPTIONAL_FLAG), "{err}");
    assert_eq!(
        files_under(&out),
        0,
        "nothing may be exported before the refusal"
    );
}

#[test]
// R17: key on + a router file whose digest is wrong = exit 1 naming the pinned digest, before any
// page. Red if the digest is not checked (the 16 bytes are not an ONNX file: an onnx build would
// fail differently at session construction, a no-onnx build would refuse for the feature without
// the digest).
fn clean_with_the_router_on_and_a_wrong_router_file_refuses_naming_the_pinned_digest() {
    let dir = tempfile::tempdir().unwrap();
    write_corrupt_router_file(dir.path());
    let (output, out) = clean(dir.path(), "lenient", "out", &[]);
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(err.contains(ROUTER_SHA256), "{err}");
    assert!(err.contains(REQUIRED_DOWNLOAD), "{err}");
    assert!(!err.contains(OPTIONAL_FLAG), "{err}");
    assert_eq!(files_under(&out), 0);
}

#[test]
// R18 ("key off = no model read"): with the key off the same corrupt router file is never opened,
// hashed or loaded -- the run succeeds and exports. Paired with the test above (same file, key on,
// refused), this pins that it is the KEY that decides whether the file is read. Red if the router
// model is resolved or verified regardless of the key.
fn clean_with_the_router_off_never_reads_the_router_file() {
    let dir = tempfile::tempdir().unwrap();
    write_corrupt_router_file(dir.path());
    let (output, out) = clean(dir.path(), "off", "out", &[]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        out.join("page01_clean.png").exists(),
        "the page is exported"
    );
    assert!(!stdout(&output).contains("router\t"), "{}", stdout(&output));
}

#[test]
// Fable ruling 1 + 4: the router runs on a `--skip-text-detection` resume (it filters the cached
// `#raw.json` blocks at the head of preprocessing), so that run needs the model and is refused at
// startup like a fresh one. Red if the build is skipped on `--skip-text-detection` (the engineer
// draft's rejected placement): the run would then reach the pipeline's own "no router injected"
// RunFatal, or silently not route.
fn clean_with_the_router_on_and_skip_text_detection_still_requires_the_router_file() {
    let dir = tempfile::tempdir().unwrap();
    let (output, out) = clean(dir.path(), "lenient", "out", &["--skip-text-detection"]);
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert!(err.contains(REQUIRED_DOWNLOAD), "{err}");
    assert!(!err.contains(OPTIONAL_FLAG), "{err}");
    assert!(err.contains(ROUTER_FILE), "{err}");
    assert_eq!(files_under(&out), 0);
}

/// Seed a kept cache with the key off, then resume it with the key on, `flag`, and no router file.
fn resume_with_lenient_and_no_router_file(flag: &str) {
    let dir = tempfile::tempdir().unwrap();
    let (seed, _) = clean(dir.path(), "off", "out1", &["--keep-cache"]);
    assert_eq!(
        seed.status.code(),
        Some(0),
        "seeding pass: {}",
        stderr(&seed)
    );
    assert!(
        !models_dir(dir.path()).join(ROUTER_FILE).exists(),
        "premise: no router file anywhere"
    );

    // Added in the T6 fix round (review F7b): control -- the same resume with the key off
    // (`--keep-cache`, so the lenient resume below still finds the cache) prints no such WARN. Red
    // if the WARN is printed whenever preprocessing is skipped, regardless of the key.
    let (resumed_off, _) = clean(dir.path(), "off", "out3", &[flag, "--keep-cache"]);
    let err_off = stderr(&resumed_off);
    assert_eq!(resumed_off.status.code(), Some(0), "{flag}: {err_off}");
    assert!(
        !err_off.contains("balloon_router is lenient"),
        "{flag}: {err_off}"
    );

    let (resumed, out) = clean(dir.path(), "lenient", "out2", &[flag]);
    let err = stderr(&resumed);
    assert_eq!(
        resumed.status.code(),
        Some(0),
        "{flag}: a run that cannot reach the routing step must not be blocked by the router model: {err}"
    );
    assert!(!err.contains(ROUTER_FILE), "{flag}: {err}");
    assert!(
        out.join("page01_clean.png").exists(),
        "{flag}: the resumed run still exports"
    );
    // Added in the T6 fix round (review F7b, Orchestrator ruling "WARN only"; §16.59 pending
    // ratification): the opt-in must not be silently inert on such a resume -- exactly ONE WARN
    // naming the key. Hard-coded text (BRIEF_fix item 2), not read back from the crate. Red if the
    // WARN is missing or printed more than once.
    assert_eq!(
        err.matches(PREPROCESS_SKIPPED_WARNING).count(),
        1,
        "{flag}: {err}"
    );
}

/// The F7b WARN, verbatim from BRIEF_fix item 2 (T6 fix round).
const PREPROCESS_SKIPPED_WARNING: &str = "balloon_router is lenient but this run skips \
preprocess; blocks in the cache are used as they are (routing is not applied)";

#[test]
// Fable ruling 4 (skip condition `!skips.normalized().preprocess`; §16.19 item 1's ground "must
// not be blocked by a model it will never read") and ruling 9.4's added test: `--skip-preprocess`
// resumes at the mask step, after routing, so `lenient` with no router file is NOT refused. Red if
// the model is built whenever the key is on.
fn clean_with_the_router_on_and_skip_preprocess_needs_no_router_file() {
    resume_with_lenient_and_no_router_file("--skip-preprocess");
}

#[test]
// Same ground for `--skip-mask`, which normalises to skipping preprocessing too
// (`SkipFlags::normalized`). Red if the skip condition reads the raw `preprocess` flag instead of
// the normalised one.
fn clean_with_the_router_on_and_skip_mask_needs_no_router_file() {
    resume_with_lenient_and_no_router_file("--skip-mask");
}

#[test]
// Fable ruling 6 / maintainer Q4: `ocr` does not route; with the key on it logs ONE WARN that the
// key is ignored by `ocr` and never looks at the router file (a corrupt one is present: its digest
// never appears). The run itself may fail for an unrelated reason in this hermetic setup (no OCR
// models; no `onnx` in the default tier) -- what is asserted is the WARN and that the failure is
// not the router's. Red if `ocr` builds or verifies the router, or if the WARN is missing or
// printed more than once.
fn ocr_txt_with_the_router_on_warns_once_and_never_reads_the_router_file() {
    let dir = tempfile::tempdir().unwrap();
    write_corrupt_router_file(dir.path());
    let (page, _) = write_page_and_replay(dir.path());
    let profile = write_profile(dir.path(), "lenient");
    let cache = cache_root(dir.path());
    let output = panel_ocr(
        dir.path(),
        &[
            OsStr::new("ocr"),
            page.as_os_str(),
            OsStr::new("--detector"),
            OsStr::new("mock"),
            OsStr::new("--profile-path"),
            profile.as_os_str(),
            OsStr::new("--cache-dir"),
            cache.as_os_str(),
            OsStr::new("--format"),
            OsStr::new("txt"),
        ],
    );
    let err = stderr(&output);
    assert_eq!(
        err.matches(pc_cli::router::OCR_IGNORES_ROUTER_WARNING)
            .count(),
        1,
        "{err}"
    );
    assert!(!err.contains(ROUTER_SHA256), "{err}");
    assert!(!err.contains("balloon router model"), "{err}");
}

#[test]
// Control for the test above: with the key off `ocr` prints no router WARN. Red if the WARN is
// printed regardless of the key.
fn ocr_with_the_router_off_prints_no_router_warning() {
    let dir = tempfile::tempdir().unwrap();
    let (page, _) = write_page_and_replay(dir.path());
    let profile = write_profile(dir.path(), "off");
    let cache = cache_root(dir.path());
    let output = panel_ocr(
        dir.path(),
        &[
            OsStr::new("ocr"),
            page.as_os_str(),
            OsStr::new("--detector"),
            OsStr::new("mock"),
            OsStr::new("--profile-path"),
            profile.as_os_str(),
            OsStr::new("--cache-dir"),
            cache.as_os_str(),
        ],
    );
    let err = stderr(&output);
    assert!(
        !err.contains(pc_cli::router::OCR_IGNORES_ROUTER_WARNING),
        "{err}"
    );
}

// ------------------------------------------------------------------- build_balloon_router (lib)

/// A cache root whose models directory holds the toy graph under `name`.
fn cache_with_toy_graph(dir: &Path, name: &str) -> PathBuf {
    let toy = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../pc-detect/tests/data/br6")
        .join(TOY_GRAPH);
    std::fs::create_dir_all(models_dir(dir)).unwrap();
    std::fs::copy(&toy, models_dir(dir).join(name)).unwrap();
    cache_root(dir)
}

const TOY_FILE: RouterModelFile = RouterModelFile {
    name: "toy-router",
    file_name: "toy-router.onnx",
    sha256: TOY_SHA256,
};

#[test]
// The production constant reads the registry entry `models download --include-optional` fetches
// (no second copy of the name, file or digest that could drift). Literals, not read back.
fn the_production_router_file_is_the_registry_entry() {
    assert_eq!(
        pc_cli::router::BALLOON_ROUTER_MODEL,
        RouterModelFile {
            name: ROUTER_NAME,
            file_name: ROUTER_FILE,
            sha256: ROUTER_SHA256,
        }
    );
}

#[test]
// R18 / Fable ruling 4 check order ("key off -> nothing resolved"): with the key off nothing is
// built and the cache is not touched -- not even the device is resolved (a `cuda` request does not
// refuse) and the models directory is not created. Red if the builder resolves anything first.
fn with_the_key_off_nothing_is_built_and_the_cache_is_not_touched() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_root(dir.path());
    let built = build_balloon_router(
        BalloonRouterMode::Off,
        false,
        &cache,
        Device::Cuda,
        &pc_cli::router::BALLOON_ROUTER_MODEL,
    )
    .expect("key off never refuses");
    assert!(built.is_none());
    assert!(!cache.exists(), "the cache root must not be created");
}

#[test]
// Fable ruling 4: lenient with preprocessing skipped builds nothing (no file is looked at: the
// production file is absent here, which would otherwise be refused). Red if the skip condition is
// ignored.
fn with_preprocessing_skipped_nothing_is_built() {
    let dir = tempfile::tempdir().unwrap();
    let built = build_balloon_router(
        BalloonRouterMode::Lenient,
        true,
        &cache_root(dir.path()),
        Device::Cpu,
        &pc_cli::router::BALLOON_ROUTER_MODEL,
    )
    .expect("a run that cannot route needs no model");
    assert!(built.is_none());
}

#[test]
// R17 at the library seam: an absent file is a run-fatal `StageError::Model` naming the file path
// and the required download (amended 2026-12-14: was the optional one). Red if the absence is
// reported as another error class or without the remedy.
fn an_absent_router_file_is_a_model_error_naming_the_path_and_the_required_download() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_root(dir.path());
    let error = match build_balloon_router(
        BalloonRouterMode::Lenient,
        false,
        &cache,
        Device::Cpu,
        &pc_cli::router::BALLOON_ROUTER_MODEL,
    ) {
        Err(error) => error,
        Ok(_) => panic!("an absent file must be refused"),
    };
    let StageError::Model(message) = error else {
        panic!("expected a run-fatal Model error, got {error:?}");
    };
    let path = models_dir(dir.path()).join(ROUTER_FILE);
    assert!(message.contains(&path.display().to_string()), "{message}");
    assert!(message.contains(REQUIRED_DOWNLOAD), "{message}");
    assert!(!message.contains(OPTIONAL_FLAG), "{message}");
}

#[test]
// R8 success path (onnx tier): an injected file with its correct digest builds a router that is
// the session for THAT file -- the toy graph answers any page with exactly two detections
// (text_free, text_bubble; producer-checked). Default tier: the same correct file is refused
// with the no-`onnx` message, verbatim, after presence and digest passed (ruling 4's order) --
// never a panic. Red if the build ignores the injected file, skips the digest, or (default tier)
// panics or returns another message.
fn a_correct_injected_router_file_builds_the_session_or_names_the_missing_onnx_feature() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_with_toy_graph(dir.path(), TOY_FILE.file_name);
    let built = build_balloon_router(
        BalloonRouterMode::Lenient,
        false,
        &cache,
        Device::Cpu,
        &TOY_FILE,
    );
    #[cfg(feature = "onnx")]
    {
        let router = built
            .expect("the toy graph has the pinned signature")
            .expect("lenient builds a router");
        let page = image::RgbImage::from_pixel(30, 20, image::Rgb([51, 102, 153]));
        let detections = router.detect_balloons(&page).unwrap();
        assert_eq!(detections.len(), 2, "{detections:?}");
    }
    #[cfg(not(feature = "onnx"))]
    {
        match built {
            Err(StageError::Model(message)) => {
                assert_eq!(message, pc_cli::router::ROUTER_ONNX_UNAVAILABLE);
                assert!(
                    message.contains("compiled without the `onnx` feature"),
                    "{message}"
                );
            }
            Err(other) => panic!("expected a Model error, got {other:?}"),
            Ok(_) => panic!("a build without `onnx` cannot construct the session"),
        }
    }
}

#[cfg(feature = "onnx")]
#[test]
// Added in the T6 fix round (review MC3; §16.59 pending ratification): the router `run_clean`
// builds must actually be INJECTED into the pipeline. A full lenient `clean` (replay detector,
// toy graph `router_ok.onnx` under its producer-pinned digest through the hidden
// `run_clean_with_router_file` seam) completes with exit 0 and exports the page: `router_ok`
// answers tb = tf = 1.0, a tie, so the block is kept and the page is cleaned. Red if the built
// router is not handed to the pipeline (`ctx.with_router` removed): with the key on, the pipeline
// refuses run-fatally at preprocess for want of a router, so `run_clean_with_router_file` errs and
// nothing is exported. In process (not the binary), so the user's real app config is read if one
// exists; the profile and cache root are passed explicitly and decide everything routed here.
fn a_lenient_clean_with_an_injected_toy_router_file_completes_and_exports_the_page() {
    use clap::Parser;
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_with_toy_graph(dir.path(), TOY_FILE.file_name);
    let (page, replay) = write_page_and_replay(dir.path());
    let profile = write_profile(dir.path(), "lenient");
    let out = dir.path().join("out");
    let detector = format!("replay:{}", replay.display());
    let cli = pc_cli::args::Cli::try_parse_from([
        OsStr::new("panel-ocr"),
        OsStr::new("clean"),
        page.as_os_str(),
        OsStr::new("--detector"),
        OsStr::new(&detector),
        OsStr::new("--profile-path"),
        profile.as_os_str(),
        OsStr::new("--cache-dir"),
        cache.as_os_str(),
        OsStr::new("--output-dir"),
        out.as_os_str(),
    ])
    .expect("valid clean arguments");
    let pc_cli::args::Command::Clean(args) = cli.command else {
        panic!("parsed a `clean` command line into another subcommand");
    };
    let code = pc_cli::run_clean_with_router_file(args, &TOY_FILE)
        .expect("a lenient clean with a valid injected router file runs");
    assert_eq!(code, 0);
    assert!(
        out.join("page01_clean.png").exists(),
        "the routed page is exported"
    );
}

#[test]
// R17 at the library seam: the same toy bytes under a digest that is not theirs are refused with
// `expected <pinned>` -- before the no-`onnx` refusal in the default tier and before ONNX Runtime
// in the onnx tier. Red if the digest is not checked or is checked after the feature refusal.
fn an_injected_router_file_with_another_digest_is_refused_naming_the_expected_digest() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_with_toy_graph(dir.path(), TOY_FILE.file_name);
    let wrong = RouterModelFile {
        sha256: ROUTER_SHA256,
        ..TOY_FILE
    };
    let error = match build_balloon_router(
        BalloonRouterMode::Lenient,
        false,
        &cache,
        Device::Cpu,
        &wrong,
    ) {
        Err(error) => error,
        Ok(_) => panic!("a digest mismatch must be refused"),
    };
    let StageError::Model(message) = error else {
        panic!("expected a run-fatal Model error, got {error:?}");
    };
    assert!(
        message.contains(&format!("expected {ROUTER_SHA256}")),
        "{message}"
    );
    assert!(
        message.contains(&format!("actual {TOY_SHA256}")),
        "{message}"
    );
}

// ------------------------------------------------------------------- analytics rows (pure)

fn completed(analytics: pc_pipeline::ImageAnalytics) -> pc_pipeline::ImageOutcome {
    pc_pipeline::ImageOutcome::Completed {
        original: PathBuf::from("p.png"),
        files_written: vec![],
        analytics: Box::new(analytics),
    }
}

#[test]
// R6 / Fable ruling 7.1 (reported, original-image coordinates, with `tb`/`tf`): a routed page
// prints, right after its `detect` row, one `router` row (blocks in, blocks skipped) and one
// `skipped_not_balloon` row per dropped block with its rect and both coverages to 3 decimals.
// Literal lines. Red on a missing row, a swapped field, a lost score, or rows for a kept block.
fn analytics_lines_print_a_router_row_and_one_skipped_not_balloon_row_per_dropped_block() {
    let analytics = pc_pipeline::ImageAnalytics {
        detect: Some(pc_core::DetectAnalytic {
            path: PathBuf::from("p.png"),
            blocks_detected: 4,
            blocks_kept: 3,
        }),
        router: Some(pc_core::RouterAnalytic {
            path: PathBuf::from("p.png"),
            blocks_in: 3,
            skipped_not_balloon: vec![
                pc_core::SkippedNotBalloon {
                    rect: Rect::new(674, 1397, 740, 1438),
                    tb: 0.0,
                    tf: 1.0,
                },
                pc_core::SkippedNotBalloon {
                    rect: Rect::new(10, 20, 30, 40),
                    tb: 0.25,
                    tf: 2.0 / 3.0,
                },
            ],
        }),
        ..Default::default()
    };
    let summary = pc_pipeline::BatchSummary::new(vec![completed(analytics)]);
    assert_eq!(
        pc_cli::analytics_lines(&summary),
        vec![
            "detect\tp.png\t4\t3".to_string(),
            "router\tp.png\t3\t2".to_string(),
            "skipped_not_balloon\tp.png\t674\t1397\t740\t1438\t0.000\t1.000".to_string(),
            "skipped_not_balloon\tp.png\t10\t20\t30\t40\t0.250\t0.667".to_string(),
        ]
    );
}

#[test]
// R10 / R1 (key off = output unchanged): a page the router did not run on prints no router row;
// the pre-existing rows are unchanged. A page where the router ran and dropped nothing prints the
// `router` row with 0 and no `skipped_not_balloon` row. Red if a router row is printed for
// `None`, or if a zero-drop page loses its row.
fn analytics_lines_print_no_router_row_when_the_router_did_not_run() {
    let unrouted = pc_pipeline::ImageAnalytics {
        detect: Some(pc_core::DetectAnalytic {
            path: PathBuf::from("p.png"),
            blocks_detected: 2,
            blocks_kept: 2,
        }),
        ..Default::default()
    };
    let kept_all = pc_pipeline::ImageAnalytics {
        router: Some(pc_core::RouterAnalytic {
            path: PathBuf::from("q.png"),
            blocks_in: 2,
            skipped_not_balloon: vec![],
        }),
        ..Default::default()
    };
    let summary = pc_pipeline::BatchSummary::new(vec![completed(unrouted), completed(kept_all)]);
    assert_eq!(
        pc_cli::analytics_lines(&summary),
        vec![
            "detect\tp.png\t2\t2".to_string(),
            "router\tq.png\t2\t0".to_string(),
        ]
    );
}

// --------------------------------------------------------------- opt-in, real model (binary)

/// The committed recorded page and its replay fixture (`tests/fixtures/recorded/detector/`).
#[cfg(feature = "onnx")]
fn recorded_detector_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/recorded/detector")
}

#[cfg(feature = "onnx")]
#[test]
#[ignore = "needs the real router model at $ROUTER_MODEL"]
// R6 / R17 end to end through the binary with the real 168 MB model placed (symlinked) under its
// managed name in a temporary cache: `clean` on the committed recorded page E01P01 with the key
// on routes the bottom block (674,1397,740,1438) out and reports it (original coordinates = base
// coordinates on this page, 1200x1660 at scale 1.0); `--hide-analytics` hides both router rows.
// Expected rect: the independent onnxruntime 1.32.0 reference (plan_architect RT3-18, br7). A
// diagnostic page (Fable 7.4: the drop rests on a 0.303 / 0.305 score against 0.3).
fn real_router_reports_the_recorded_pages_text_free_block_and_hide_analytics_hides_it() {
    let model = PathBuf::from(std::env::var_os("ROUTER_MODEL").expect("set ROUTER_MODEL"));
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(models_dir(dir.path())).unwrap();
    std::os::unix::fs::symlink(&model, models_dir(dir.path()).join(ROUTER_FILE)).unwrap();
    let stem = "ja_Pepper-and-Carrot_by-David-Revoy_E01P01";
    let page = dir.path().join(format!("{stem}.jpg"));
    std::fs::copy(recorded_detector_dir().join(format!("{stem}.jpg")), &page).unwrap();
    let profile = write_profile(dir.path(), "lenient");
    let detector = format!("replay:{}", recorded_detector_dir().display());
    let cache = cache_root(dir.path());
    let run = |out: &str, extra: &[&str]| {
        let out = dir.path().join(out);
        let mut args: Vec<&OsStr> = vec![
            OsStr::new("clean"),
            page.as_os_str(),
            OsStr::new("--detector"),
            OsStr::new(&detector),
            OsStr::new("--profile-path"),
            profile.as_os_str(),
            OsStr::new("--cache-dir"),
            cache.as_os_str(),
            OsStr::new("--output-dir"),
            out.as_os_str(),
        ];
        args.extend(extra.iter().map(OsStr::new));
        panel_ocr(dir.path(), &args)
    };

    let shown = run("out1", &[]);
    assert_eq!(shown.status.code(), Some(0), "{}", stderr(&shown));
    let lines = stdout(&shown);
    let skipped: Vec<&str> = lines
        .lines()
        .filter(|line| line.starts_with("skipped_not_balloon\t"))
        .collect();
    assert_eq!(skipped.len(), 1, "{lines}");
    assert!(
        skipped[0].contains("\t674\t1397\t740\t1438\t"),
        "{}",
        skipped[0]
    );
    assert_eq!(
        lines.lines().filter(|l| l.starts_with("router\t")).count(),
        1,
        "{lines}"
    );

    let hidden = run("out2", &["--hide-analytics"]);
    assert_eq!(hidden.status.code(), Some(0), "{}", stderr(&hidden));
    let lines = stdout(&hidden);
    assert!(!lines.contains("router\t"), "{lines}");
    assert!(!lines.contains("skipped_not_balloon\t"), "{lines}");
}
