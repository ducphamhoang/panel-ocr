//! Task SD-2 (shared detect, Fable ruling D1-D4 + grafts G1/G2, 2026-12-13; ratification
//! pending) -- the store across `ocr` and `clean`, and the router store in `clean`.
//!
//! `ocr` needs an OCR engine factory at startup in every build (no engine runs without real
//! models), so it is driven IN PROCESS through the hidden `pc_cli::run_ocr_with_factory` seam with
//! `pc_ocr::MockOcrFactory`; `run_ocr` is exactly that seam with the production factory builder.
//! `clean` is the real binary where it can be (default tier), and the hidden
//! `run_clean_with_router_file` seam where the toy router graph needs its own digest (onnx tier).
//!
//! Logs: one process-wide subscriber (the rayon workers log on their own threads, hazard 4),
//! installed once for this binary; every test keeps only the lines naming its own temporary
//! directory (the detect line names the input, the router line its entry under the cache root),
//! so tests running in parallel do not see each other's lines. The in-process runs read the
//! user's app config if one exists (as `br5_router_cli.rs`'s in-process test does); the profile
//! and cache root are passed explicitly and decide everything asserted here.
//!
//! FROZEN once committed.

use image::{GrayImage, Luma, Rgb, RgbImage};
use pc_core::Rect;
use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex, OnceLock};

const HIT: &str = "detect store: hit ";
const MISS: &str = "detect store: miss ";

#[derive(Clone, Default)]
struct CapturedLog(Arc<Mutex<Vec<u8>>>);

impl Write for CapturedLog {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for CapturedLog {
    type Writer = CapturedLog;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// The process-wide log, installed on first use.
fn log() -> &'static CapturedLog {
    static LOG: OnceLock<CapturedLog> = OnceLock::new();
    LOG.get_or_init(|| {
        let log = CapturedLog::default();
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::INFO)
            .with_ansi(false)
            .with_writer(log.clone())
            .try_init()
            .expect("this test binary installs the only global subscriber");
        log
    })
}

/// Every captured line naming `dir`, from the start of the process.
fn lines_about(dir: &Path) -> Vec<String> {
    let needle = dir.display().to_string();
    String::from_utf8_lossy(&log().0.lock().unwrap())
        .lines()
        .filter(|l| l.contains(&needle))
        .map(str::to_owned)
        .collect()
}

fn count_in(lines: &[String], prefix: &str) -> usize {
    lines.iter().filter(|l| l.contains(prefix)).count()
}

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

/// A 64 x 64 page (unresized at the default target heights) and its replay fixture: one block
/// over the dark square, a 64 x 64 mask white under it (hazard 2: the mask has the base's size).
fn write_page_and_replay(dir: &Path) -> (PathBuf, PathBuf) {
    let mut image = RgbImage::from_pixel(64, 64, Rgb([255, 255, 255]));
    for y in 16..32 {
        for x in 16..32 {
            image.put_pixel(x, y, Rgb([20, 20, 20]));
        }
    }
    let page = dir.join("page01.png");
    image.save(&page).unwrap();
    let replay = dir.join("replay");
    let mut mask = GrayImage::new(64, 64);
    for y in 16..32 {
        for x in 16..32 {
            mask.put_pixel(x, y, Luma([255]));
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

/// OCR and inpainting off for `clean`; `ocr` turns OCR on itself (`apply_report_overrides`).
fn write_profile(dir: &Path, extra: &str) -> PathBuf {
    let path = dir.join("profile.toml");
    std::fs::write(
        &path,
        format!(
            "[preprocessor]\nocr_enabled = false\n\n[inpainter]\ninpainting_enabled = false\n\n\
             {extra}"
        ),
    )
    .unwrap();
    path
}

/// `panel-ocr -v clean <page> --detector replay:<r> --profile-path <p> --cache-dir <c>
/// --output-dir <dir>/<out> [extra]`.
fn clean_binary(
    dir: &Path,
    page: &Path,
    replay: &Path,
    cache: &Path,
    out: &str,
    extra: &[&str],
) -> Output {
    let detector = format!("replay:{}", replay.display());
    let profile = write_profile(dir, "");
    let out = dir.join(out);
    let mut args: Vec<&OsStr> = vec![
        OsStr::new("-v"),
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
    panel_ocr(dir, &args)
}

/// `ocr <page> --detector replay:<r> --profile-path <p> --cache-dir <cache> --output <report>`
/// in process, with a mock OCR engine that reads every box as `SD2`. Returns the exit code and
/// the report's bytes.
fn ocr_in_process(
    dir: &Path,
    page: &Path,
    replay: &Path,
    cache: &Path,
    report: &str,
) -> (i32, Vec<u8>) {
    let profile = write_profile(dir, "");
    let detector = format!("replay:{}", replay.display());
    let code = ocr_run(page, &detector, &profile, cache, &dir.join(report))
        .expect("an ocr run with a mock engine");
    (
        code,
        std::fs::read(dir.join(report)).expect("the report was written"),
    )
}

/// `ocr <page> --detector <detector> --profile-path <profile> --cache-dir <cache> --output
/// <report> --format txt` in process with the mock OCR engine; a fatal error comes back as its
/// text.
///
/// `--format txt` since task SD-3 (Orchestrator decision under the maintainer's standing
/// permission for assertions forced by a new requirement): E-R makes the default `--format csv`
/// require the balloon router, which no default-tier build can construct. These tests are about
/// the DETECT store, which `txt` still wraps exactly as `csv` does; the csv + detect/router store
/// interaction is covered in the onnx tier by `sd3_ocr_kind_cli.rs`
/// (`ocr_then_clean_the_clean_hits_the_detect_and_router_stores`,
/// `clean_then_ocr_the_ocr_hits_both_stores_and_writes_what_a_fresh_ocr_writes`).
fn ocr_run(
    page: &Path,
    detector: &str,
    profile: &Path,
    cache: &Path,
    report: &Path,
) -> Result<i32, String> {
    use clap::Parser;
    let cli = pc_cli::args::Cli::try_parse_from([
        OsStr::new("panel-ocr"),
        OsStr::new("ocr"),
        page.as_os_str(),
        OsStr::new("--detector"),
        OsStr::new(detector),
        OsStr::new("--profile-path"),
        profile.as_os_str(),
        OsStr::new("--cache-dir"),
        cache.as_os_str(),
        OsStr::new("--output"),
        report.as_os_str(),
        OsStr::new("--format"),
        OsStr::new("txt"),
    ])
    .expect("valid ocr arguments");
    let pc_cli::args::Command::Ocr(args) = cli.command else {
        panic!("parsed an `ocr` command line into another subcommand");
    };
    let build = |_: &Path,
                 _: pc_core::device::Device,
                 _: pc_config::OcrEngine|
     -> Result<Box<dyn pc_ocr::OcrEngineFactory>, pc_core::StageError> {
        Ok(Box::new(pc_ocr::MockOcrFactory::new(
            pc_ocr::MockOcrEngine::new().with_response("SD2"),
        )))
    };
    pc_cli::run_ocr_with_factory(args, &build).map_err(|e| format!("{e:#}"))
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

#[test]
// R2 (case c), order `ocr` then `clean`. `ocr` (in process) misses once and publishes; `clean`
// (the binary) then logs exactly one `detect store: hit ` and no miss, and exports the same
// `page01_clean.png` / `page01_mask.png` as a store-less `--no-cache` clean. Red if `ocr` is not
// wrapped (`clean` misses), if the two commands key differently (e.g. the key reads a setting
// `ocr`'s report overrides change), or if a hit serves other data than a fresh detection.
fn ocr_then_clean_the_clean_hits_and_exports_what_a_store_less_clean_exports() {
    let dir = tempfile::tempdir().unwrap();
    let _ = log();
    let (page, replay) = write_page_and_replay(dir.path());
    let cache = dir.path().join("cache");

    let (code, report) = ocr_in_process(dir.path(), &page, &replay, &cache, "report.txt");
    assert_eq!(code, 0);
    assert!(
        String::from_utf8_lossy(&report).contains("SD2"),
        "premise: the ocr run read the block: {}",
        String::from_utf8_lossy(&report)
    );
    let ocr_lines = lines_about(dir.path());
    assert_eq!(
        (count_in(&ocr_lines, MISS), count_in(&ocr_lines, HIT)),
        (1, 0),
        "{ocr_lines:#?}"
    );

    let second = clean_binary(dir.path(), &page, &replay, &cache, "out", &[]);
    let reference = clean_binary(dir.path(), &page, &replay, &cache, "ref", &["--no-cache"]);
    assert_eq!(second.status.code(), Some(0), "{}", stderr(&second));
    assert_eq!(reference.status.code(), Some(0), "{}", stderr(&reference));
    assert_eq!(
        (
            stderr(&second).matches(HIT).count(),
            stderr(&second).matches(MISS).count()
        ),
        (1, 0),
        "{}",
        stderr(&second)
    );
    for file in ["page01_clean.png", "page01_mask.png"] {
        assert_eq!(
            read(&dir.path().join("out").join(file)),
            read(&dir.path().join("ref").join(file)),
            "{file}"
        );
    }
}

#[test]
// R2 (case c), order `clean` then `ocr`. `clean` (the binary) misses; `ocr` (in process) then
// logs exactly one `detect store: hit ` and no miss, and writes the same report as an `ocr` over
// an EMPTY store (which must miss, so it detected for real). Red if `ocr` is not wrapped (it
// misses), or the hit serves other data than a fresh detection.
fn clean_then_ocr_the_ocr_hits_and_reports_what_a_detecting_ocr_reports() {
    let dir = tempfile::tempdir().unwrap();
    let _ = log();
    let (page, replay) = write_page_and_replay(dir.path());
    let cache = dir.path().join("cache");
    let fresh_cache = dir.path().join("fresh-cache");

    let first = clean_binary(dir.path(), &page, &replay, &cache, "out", &[]);
    assert_eq!(first.status.code(), Some(0), "{}", stderr(&first));
    assert_eq!(
        stderr(&first).matches(MISS).count(),
        1,
        "{}",
        stderr(&first)
    );

    let (code, report) = ocr_in_process(dir.path(), &page, &replay, &cache, "hit.txt");
    assert_eq!(code, 0);
    let hit_lines = lines_about(dir.path());
    assert_eq!(
        (count_in(&hit_lines, HIT), count_in(&hit_lines, MISS)),
        (1, 0),
        "{hit_lines:#?}"
    );

    let (code, reference) = ocr_in_process(dir.path(), &page, &replay, &fresh_cache, "ref.txt");
    assert_eq!(code, 0);
    let all_lines = lines_about(dir.path());
    assert_eq!(
        (count_in(&all_lines, HIT), count_in(&all_lines, MISS)),
        (1, 1),
        "the reference ocr must have detected afresh: {all_lines:#?}"
    );
    assert!(
        String::from_utf8_lossy(&report).contains("SD2"),
        "anti-vacuity: the hit run read the stored block: {}",
        String::from_utf8_lossy(&report)
    );
    assert_eq!(report, reference);
}

/// R4 (case i), onnx tier: a lenient `clean` with the replay detector and the toy router graph
/// (`router_ok.onnx` under its producer-pinned digest, the `br5_router_cli.rs` seam) run twice
/// on one cache root: run 1 logs one `router store: miss ` and no hit, run 2 one
/// `router store: hit ` and no miss, and both export the same page. Red if `clean` does not wrap
/// the router, or keys it by something that changes between identical runs.
#[cfg(feature = "onnx")]
#[test]
fn a_second_lenient_clean_hits_the_router_store() {
    use clap::Parser;
    const TOY_FILE: pc_cli::router::RouterModelFile = pc_cli::router::RouterModelFile {
        name: "router-ok-toy",
        file_name: "router_ok.onnx",
        sha256: "0238dcdc46f60f238a0b0c24923f9a20a28d0bc8f1519bbe1a9e7505b05e31e3",
    };
    const ROUTER_HIT: &str = "router store: hit ";
    const ROUTER_MISS: &str = "router store: miss ";

    let dir = tempfile::tempdir().unwrap();
    let _ = log();
    let cache = dir.path().join("cache");
    let models = pc_cli::paths::models_dir(&cache);
    std::fs::create_dir_all(&models).unwrap();
    let toy = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../pc-detect/tests/data/br6")
        .join(TOY_FILE.file_name);
    std::fs::copy(&toy, models.join(TOY_FILE.file_name)).unwrap();
    let (page, replay) = write_page_and_replay(dir.path());
    let profile = write_profile(
        dir.path(),
        "[text_detector]\nballoon_router = \"lenient\"\n",
    );
    let detector = format!("replay:{}", replay.display());

    let run = |out: &str| {
        let out = dir.path().join(out);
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
        let code = pc_cli::run_clean_with_router_file(args, &TOY_FILE).expect("a lenient clean");
        assert_eq!(code, 0);
        read(&out.join("page01_clean.png"))
    };

    let first = run("out1");
    let after_first = lines_about(dir.path());
    assert_eq!(
        (
            count_in(&after_first, ROUTER_MISS),
            count_in(&after_first, ROUTER_HIT)
        ),
        (1, 0),
        "{after_first:#?}"
    );
    let second = run("out2");
    let after_second = lines_about(dir.path());
    assert_eq!(
        (
            count_in(&after_second, ROUTER_MISS),
            count_in(&after_second, ROUTER_HIT)
        ),
        (1, 1),
        "run 2 must add exactly one hit and no miss: {after_second:#?}"
    );
    assert_eq!(first, second);
}

/// Review F2, the `ocr` call site: the profile's `[text_detector] model_path` reaches `ocr`'s
/// identity. The profile names a toy file; an entry is seeded under THAT file's sha256 (typed-out
/// literal, `printf 'sd2 toy detector model\n' | sha256sum`), not the managed digest.
/// `ocr --detector onnx` then succeeds with one hit and no miss; over an EMPTY store the same
/// command fails (the toy file cannot be loaded), so the hit is what made it pass. Red if `ocr`
/// drops the profile override on the way to the identity (managed digest, miss, toy loaded).
#[cfg(feature = "onnx")]
#[test]
fn a_profile_model_path_is_the_ocr_identity() {
    use pc_pipeline::detect_store::{
        DetectKeyConfig, DetectStore, ModelIdentity, StoreBackedProvider,
    };
    use pc_pipeline::{DetectorProvider, SharedDetector};
    const TOY_MODEL_SHA256: &str =
        "88b27fe324cecee77c2c15b2860a7403bec32fe73fee01b25a4815ea4b7731d4";

    let dir = tempfile::tempdir().unwrap();
    let _ = log();
    let (page, _) = write_page_and_replay(dir.path());
    let toy = dir.path().join("toy.onnx");
    std::fs::write(&toy, b"sd2 toy detector model\n").unwrap();
    let profile = write_profile(
        dir.path(),
        &format!(
            "[text_detector]\nmodel_path = {:?}\n",
            toy.display().to_string()
        ),
    );
    let mut loaded =
        pc_cli::setup::load_profile(None, Some(&profile), &pc_config::Config::default()).unwrap();
    pc_cli::ocr::apply_report_overrides(&mut loaded);
    assert_eq!(
        loaded.text_detector.model_path(),
        Some(toy.as_path()),
        "premise"
    );
    let cache = dir.path().join("cache");
    let inner = SharedDetector::new(Arc::new(pc_detect::MockDetector::new()));
    StoreBackedProvider::new(
        &inner,
        DetectStore::new(pc_cli::paths::detect_store_dir(&cache)),
        ModelIdentity {
            model_sha256: TOY_MODEL_SHA256.to_string(),
            device: "cpu".to_string(),
        },
        DetectKeyConfig::from_profile(&loaded),
    )
    .detector_for(&page)
    .unwrap()
    .detect(&image::open(&page).unwrap().to_rgb8())
    .unwrap();
    // The seeding above logs its own miss into the same process-wide log; count after it.
    let seeded = lines_about(dir.path()).len();

    let code = ocr_run(&page, "onnx", &profile, &cache, &dir.path().join("hit.txt"));
    assert_eq!(code, Ok(0));
    let lines = lines_about(dir.path())[seeded..].to_vec();
    assert_eq!(
        (count_in(&lines, HIT), count_in(&lines, MISS)),
        (1, 0),
        "{lines:#?}"
    );

    let empty = dir.path().join("empty-cache");
    let miss = ocr_run(
        &page,
        "onnx",
        &profile,
        &empty,
        &dir.path().join("miss.txt"),
    );
    assert!(
        miss.is_err(),
        "premise: a miss loads the toy file and fails: {miss:?}"
    );
    let lines = lines_about(dir.path())[seeded..].to_vec();
    assert_eq!(
        (count_in(&lines, HIT), count_in(&lines, MISS)),
        (1, 1),
        "{lines:#?}"
    );
}

/// Review F1, the router: a two-page lenient `clean --no-cache` (Disk mode, since there are two
/// pages) with the toy router routes both pages but never touches the store: no `router store:`
/// or `detect store:` line names its directory and no `detect-store/` exists afterwards. Red if
/// the router (or detector) wrap decision ignores the `--no-cache` flag.
#[cfg(feature = "onnx")]
#[test]
fn a_multi_page_no_cache_lenient_clean_never_touches_the_store() {
    use clap::Parser;
    const TOY_FILE: pc_cli::router::RouterModelFile = pc_cli::router::RouterModelFile {
        name: "router-ok-toy",
        file_name: "router_ok.onnx",
        sha256: "0238dcdc46f60f238a0b0c24923f9a20a28d0bc8f1519bbe1a9e7505b05e31e3",
    };

    let dir = tempfile::tempdir().unwrap();
    let _ = log();
    let cache = dir.path().join("cache");
    let models = pc_cli::paths::models_dir(&cache);
    std::fs::create_dir_all(&models).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../pc-detect/tests/data/br6")
            .join(TOY_FILE.file_name),
        models.join(TOY_FILE.file_name),
    )
    .unwrap();
    let (page, replay) = write_page_and_replay(dir.path());
    let page2 = dir.path().join("page02.png");
    std::fs::copy(&page, &page2).unwrap();
    for file in ["_detector_mask.png", "_detector_blocks.json"] {
        std::fs::copy(
            replay.join(format!("page01{file}")),
            replay.join(format!("page02{file}")),
        )
        .unwrap();
    }
    let profile = write_profile(
        dir.path(),
        "[text_detector]\nballoon_router = \"lenient\"\n",
    );
    let detector = format!("replay:{}", replay.display());
    let out = dir.path().join("out");
    let cli = pc_cli::args::Cli::try_parse_from([
        OsStr::new("panel-ocr"),
        OsStr::new("clean"),
        page.as_os_str(),
        page2.as_os_str(),
        OsStr::new("--detector"),
        OsStr::new(&detector),
        OsStr::new("--profile-path"),
        profile.as_os_str(),
        OsStr::new("--cache-dir"),
        cache.as_os_str(),
        OsStr::new("--output-dir"),
        out.as_os_str(),
        OsStr::new("--no-cache"),
    ])
    .expect("valid clean arguments");
    let pc_cli::args::Command::Clean(args) = cli.command else {
        panic!("parsed a `clean` command line into another subcommand");
    };

    let code = pc_cli::run_clean_with_router_file(args, &TOY_FILE).expect("a lenient clean");

    assert_eq!(code, 0);
    for name in ["page01_clean.png", "page02_clean.png"] {
        assert!(out.join(name).is_file(), "premise: {name} exported");
    }
    let lines = lines_about(dir.path());
    assert_eq!(count_in(&lines, "router store:"), 0, "{lines:#?}");
    assert_eq!(count_in(&lines, "detect store:"), 0, "{lines:#?}");
    assert!(!pc_cli::paths::detect_store_dir(&cache).exists());
}
