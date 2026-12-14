//! Task SD-3 (shared detect; ratification pending) -- `panel-ocr ocr --format csv` writes the
//! 7-column CSV `filename,startx,starty,endx,endy,text,kind`, one row per detected box.
//!
//! Requirements, each test names its own:
//!   * C1 (maintainer: the CSV lists EVERY detected box with ONE extra field `kind` = `balloon` |
//!     `free_text`, "kind chính là kết quả router"): `ocr --format csv` prints rows from the
//!     report sink through `write_report_csv`, never `pc_cli::ocr_report` (ruling addendum,
//!     binding consequence 1).
//!   * C2 (E-R): `--format csv` REQUIRES the router, built after the OCR factory and the detector
//!     provider and before any page; absent / corrupt / unusable -> exit 1, nothing written,
//!     naming `panel-ocr models download` where the file is the problem (amended 2026-12-14).
//!   * C3 (E-R): `--format txt` never builds or reads the router; its output is unchanged.
//!   * C4 (E-H): a csv run with no row anywhere writes the HEADER ONLY.
//!   * C5 (brief "Order"): rows are written in INPUT-FILE order, whatever the thread count.
//!   * C6 (cookbook rule 12, re-aiming §12.6): for pages where every read succeeds, the 7-column
//!     CSV minus its last field is byte-identical to the OLD path's `pc_cli::ocr_report(summary,
//!     Csv)` AND to the committed upstream fixture `good_detected_text.csv`.
//!   * C7 (maintainer: "vẫn ko cần chạy lại detect"): `ocr` and `clean` share the detect AND
//!     router stores in both orders; the second command logs only hits.
//!   * C8 (brief: the OCR-ignores-router WARN must stay true): `txt` keeps its WARN, `csv` says
//!     what it really does with a lenient key.
//!
//! Tiers: the pure and `run_batch`-level tests and every refusal run in BOTH tiers. Every test
//! that builds a router session (the toy graph `router_ok.onnx` from `pc-detect`'s
//! `tests/data/br6/`, under its producer-pinned digest, through the hidden
//! `run_ocr_with_factory_and_router_file` seam) needs ONNX Runtime and is `onnx`-tier only.
//! The toy graph labels every block `balloon` (tb = tf = 1.0, a tie, kept); a `free_text` row
//! end to end is obtained by SEEDING the router store with a mock router's detections under the
//! toy identity, so the CLI's router-store hit serves them (the toy session is then not run for
//! that page; a second test shows it IS run on a miss).
//!
//! In-process runs read the user's app config if one exists (as `br5_router_cli.rs` and
//! `sd2_store_wiring_inprocess.rs` do); the profile and cache root are passed explicitly and
//! decide everything asserted here. Logs: one process-wide subscriber for this binary; each
//! test keeps only the lines naming its own temporary directory.
//!
//! FROZEN once committed.
//!
//! **Amended 2026-12-14 (maintainer decision "Router thành required."; brief
//! `router-required-autodownload_v01` step 3):** the router model is `Requirement::Required`, so
//! C2's remedy is the plain `panel-ocr models download`, never `--include-optional`.
//! `OPTIONAL_DOWNLOAD` becomes `REQUIRED_DOWNLOAD` with a negative pin on the flag beside its one
//! use, `ocr_csv_with_no_router_file_is_refused_before_any_page_naming_the_optional_download` is
//! renamed `..._naming_the_required_download`, and the help test's needle and name change the same
//! way. No other test in this file changed.

use image::{GrayImage, Luma, Rgb, RgbImage};
use pc_core::{BlockKind, PageReport, Rect, ReportRow, StageError};
use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex, OnceLock};

const HEADER: &str = "filename,startx,starty,endx,endy,text,kind\n";
const ROUTER_FILE: &str = "comic-text-and-bubble-detector.onnx";
const REQUIRED_DOWNLOAD: &str = "panel-ocr models download";
#[cfg(feature = "onnx")]
const TOY_FILE: pc_cli::router::RouterModelFile = pc_cli::router::RouterModelFile {
    name: "router-ok-toy",
    file_name: "router_ok.onnx",
    sha256: "0238dcdc46f60f238a0b0c24923f9a20a28d0bc8f1519bbe1a9e7505b05e31e3",
};

// ------------------------------------------------------------------------- shared helpers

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
#[cfg_attr(not(feature = "onnx"), allow(dead_code))]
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
#[cfg_attr(not(feature = "onnx"), allow(dead_code))]
fn lines_about(dir: &Path) -> Vec<String> {
    let needle = dir.display().to_string();
    String::from_utf8_lossy(&log().0.lock().unwrap())
        .lines()
        .filter(|l| l.contains(&needle))
        .map(str::to_owned)
        .collect()
}

#[cfg_attr(not(feature = "onnx"), allow(dead_code))]
fn count_in(lines: &[String], needle: &str) -> usize {
    lines.iter().filter(|l| l.contains(needle)).count()
}

/// A white `size` page (PNG) and its replay fixture: `blocks` (class 1, Japanese), the replay
/// mask white under each block so the coverage filter keeps it.
fn write_page_and_replay(
    dir: &Path,
    replay: &Path,
    name: &str,
    size: (u32, u32),
    blocks: &[Rect],
) -> PathBuf {
    let mut image = RgbImage::from_pixel(size.0, size.1, Rgb([255, 255, 255]));
    let mut mask = GrayImage::new(size.0, size.1);
    for block in blocks {
        for y in block.y1..block.y2 {
            for x in block.x1..block.x2 {
                image.put_pixel(x as u32, y as u32, Rgb([20, 20, 20]));
                mask.put_pixel(x as u32, y as u32, Luma([255]));
            }
        }
    }
    let page = dir.join(name);
    image.save(&page).unwrap();
    let stem = Path::new(name).file_stem().unwrap().to_string_lossy();
    pc_detect::write_replay_fixture(
        replay,
        &stem,
        &mask,
        &blocks
            .iter()
            .map(|&rect| pc_detect::RawBlock {
                rect,
                class_index: 1,
                confidence: 0.9,
            })
            .collect::<Vec<_>>(),
    );
    page
}

/// OCR and inpainting off for `clean` (`ocr` turns OCR on itself), plus `extra`.
fn write_profile(dir: &Path, name: &str, extra: &str) -> PathBuf {
    let path = dir.join(name);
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

type FactoryResult = Result<Box<dyn pc_ocr::OcrEngineFactory>, StageError>;

/// A factory builder that hands out a mock engine answering `script` in call order, then
/// `fallback`.
fn mock_factory(
    script: &'static [&'static str],
    fallback: &'static str,
) -> impl Fn(&Path, pc_core::device::Device, pc_config::OcrEngine) -> FactoryResult {
    move |_, _, _| {
        Ok(Box::new(pc_ocr::MockOcrFactory::new(
            pc_ocr::MockOcrEngine::new()
                .with_script(script.iter().copied())
                .with_response(fallback),
        )))
    }
}

/// `ocr <pages> --detector <detector> --profile-path <profile> --cache-dir <cache> --output
/// <report> [extra]`, parsed by the real clap surface.
fn ocr_args(
    pages: &[&Path],
    detector: &str,
    profile: &Path,
    cache: &Path,
    report: &Path,
    extra: &[&str],
) -> pc_cli::OcrArgs {
    use clap::Parser;
    let mut argv: Vec<&OsStr> = vec![OsStr::new("panel-ocr"), OsStr::new("ocr")];
    argv.extend(pages.iter().map(|p| p.as_os_str()));
    argv.extend([
        OsStr::new("--detector"),
        OsStr::new(detector),
        OsStr::new("--profile-path"),
        profile.as_os_str(),
        OsStr::new("--cache-dir"),
        cache.as_os_str(),
        OsStr::new("--output"),
        report.as_os_str(),
    ]);
    argv.extend(extra.iter().map(OsStr::new));
    let cli = pc_cli::args::Cli::try_parse_from(argv).expect("valid ocr arguments");
    let pc_cli::args::Command::Ocr(args) = cli.command else {
        panic!("parsed an `ocr` command line into another subcommand");
    };
    args
}

fn replay_spec(replay: &Path) -> String {
    format!("replay:{}", replay.display())
}

fn row(rect: Rect, text: &str, kind: BlockKind) -> ReportRow {
    ReportRow {
        rect,
        text: text.to_string(),
        kind,
    }
}

/// The 7-column CSV with the LAST field of every record removed. Written against the format,
/// not the writer: `kind` is the last field, never quoted, and only ever `balloon` or
/// `free_text`, so every record ends `,balloon\n` or `,free_text\n` and that suffix is
/// dropped. Panics on a record ending in anything else (a missing kind column is an error).
fn drop_kind_column(csv: &str) -> String {
    let mut out = String::new();
    let mut rest = csv;
    let mut first = true;
    while !rest.is_empty() {
        if first {
            let line = rest.split_inclusive('\n').next().unwrap();
            assert_eq!(line, HEADER, "the header carries `kind` last");
            out.push_str("filename,startx,starty,endx,endy,text\n");
            rest = &rest[line.len()..];
            first = false;
            continue;
        }
        let end = [",balloon\n", ",free_text\n"]
            .iter()
            .filter_map(|suffix| rest.find(suffix).map(|at| (at, suffix.len())))
            .min()
            .unwrap_or_else(|| panic!("a record without a kind column: {rest:?}"));
        out.push_str(&rest[..end.0]);
        out.push('\n');
        rest = &rest[end.0 + end.1..];
    }
    out
}

/// A minimal RFC 4180 reader (independent of the writer under test): quoted fields may hold
/// `,`, `""` and `\n`. Returns every record's fields.
fn parse_csv(csv: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    let mut chars = csv.chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        match (quoted, c) {
            (true, '"') if chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            (true, '"') => quoted = false,
            (true, c) => field.push(c),
            (false, '"') if field.is_empty() => quoted = true,
            (false, ',') => record.push(std::mem::take(&mut field)),
            (false, '\n') => {
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
            }
            (false, c) => field.push(c),
        }
    }
    assert!(field.is_empty() && record.is_empty(), "unterminated record");
    records
}

fn read_fixture_trimmed(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
        .trim_end_matches('\n')
        .to_string()
}

// -------------------------------------------------------- C4 / C5: the CSV renderer (pure)

fn page_report(path: &str, rows: Vec<ReportRow>) -> PageReport {
    PageReport {
        original: PathBuf::from(path),
        rows,
    }
}

#[test]
// C5. Pages recorded in the order a, b, c (the sink's order is the threads' order) for the
// inputs c, a, b are written c, a, b; rows within a page keep their order. Literal CSV. Red if
// the renderer keeps the recording order or sorts by file name.
fn the_csv_rows_follow_the_input_order_not_the_recording_order() {
    let inputs = [
        PathBuf::from("/in/c.png"),
        PathBuf::from("/in/a.png"),
        PathBuf::from("/in/b.png"),
    ];
    let recorded = vec![
        page_report(
            "/in/a.png",
            vec![row(Rect::new(1, 2, 3, 4), "a1", BlockKind::Balloon)],
        ),
        page_report(
            "/in/b.png",
            vec![row(Rect::new(5, 6, 7, 8), "b1", BlockKind::FreeText)],
        ),
        page_report(
            "/in/c.png",
            vec![
                row(Rect::new(9, 10, 11, 12), "c1", BlockKind::FreeText),
                row(Rect::new(13, 14, 15, 16), "c2", BlockKind::Balloon),
            ],
        ),
    ];

    let csv = pc_cli::ocr_csv_report(&inputs, recorded);

    assert_eq!(
        csv,
        "filename,startx,starty,endx,endy,text,kind\n\
         c.png,9,10,11,12,c1,free_text\n\
         c.png,13,14,15,16,c2,balloon\n\
         a.png,1,2,3,4,a1,balloon\n\
         b.png,5,6,7,8,b1,free_text\n"
    );
}

#[test]
// C4 (E-H). No page recorded at all (every page failed), and pages recorded with no row: both
// render the header line alone, never `""`. Red if an empty run writes an empty file (the old
// `write_csv` / `write_report_csv` rule for an empty page list).
fn a_csv_run_with_no_row_writes_the_header_alone() {
    let inputs = [PathBuf::from("/in/a.png"), PathBuf::from("/in/b.png")];
    assert_eq!(pc_cli::ocr_csv_report(&inputs, Vec::new()), HEADER);
    assert_eq!(
        pc_cli::ocr_csv_report(
            &inputs,
            vec![
                page_report("/in/b.png", Vec::new()),
                page_report("/in/a.png", Vec::new())
            ]
        ),
        HEADER
    );
}

// ----------------------------------------- C6: the old path, the new path and the fixture

/// `run_ocr`'s option set: the real `apply_report_overrides`, `performing_ocr`, one thread;
/// mask mode and inpainting pinned as `x1_ocr_report_rows.rs` does (neither is reached).
fn ocr_options(cache_dir: &Path) -> pc_pipeline::PipelineOptions {
    let mut profile = pc_config::Profile::default();
    profile.text_detector.mask_refine_mode = pc_config::MaskRefineMode::Simple;
    profile.inpainter.inpainting_enabled = false;
    pc_cli::ocr::apply_report_overrides(&mut profile);
    pc_pipeline::PipelineOptions {
        threads: 1,
        profile,
        cache_dir: cache_dir.to_path_buf(),
        performing_ocr: true,
        ..pc_pipeline::PipelineOptions::default()
    }
}

/// The old CSV (no sink, no router: `OcrAnalytic.removed` through `pc_cli::ocr_report`) and the
/// new one (router + sink, rendered by `pc_cli::ocr_csv_report`) for the same page and the same
/// scripted engine answers. Both runs read every box once, in reading order.
fn old_and_new_csv(
    dir: &Path,
    page: &Path,
    blocks: &[Rect],
    texts: &'static [&'static str],
    router: &pc_detect::router::MockBalloonRouter,
) -> (String, String) {
    use pc_detect::{MockDetector, RawBlock};
    use pc_ocr::{MockOcrEngine, MockOcrFactory};
    use pc_pipeline::{CollectingReportSink, PipelineCtx, SharedDetector};
    let provider = SharedDetector::new(Arc::new(
        MockDetector::new()
            .with_blocks(
                blocks
                    .iter()
                    .map(|&rect| RawBlock {
                        rect,
                        class_index: 1,
                        confidence: 0.9,
                    })
                    .collect(),
            )
            .with_block_fill(255),
    ));
    let pages = [page.to_path_buf()];

    let old_factory = MockOcrFactory::new(MockOcrEngine::new().with_script(texts.iter().copied()));
    let old_ctx = PipelineCtx::new(&provider).with_ocr(&old_factory);
    let old_summary = pc_pipeline::run_batch(&pages, &ocr_options(&dir.join("old")), &old_ctx);
    assert_eq!(old_summary.completed(), 1, "{:?}", old_summary.outcomes);
    let old = pc_cli::ocr_report(&old_summary, pc_export::ReportFormat::Csv);

    let new_factory = MockOcrFactory::new(MockOcrEngine::new().with_script(texts.iter().copied()));
    let sink = CollectingReportSink::new();
    let new_ctx = PipelineCtx::new(&provider)
        .with_ocr(&new_factory)
        .with_router(router)
        .with_report_sink(&sink);
    let new_summary = pc_pipeline::run_batch(&pages, &ocr_options(&dir.join("new")), &new_ctx);
    assert_eq!(new_summary.completed(), 1, "{:?}", new_summary.outcomes);
    let new = pc_cli::ocr_csv_report(&pages, sink.pages());
    (old, new)
}

fn covering(
    class: pc_detect::router::BalloonClass,
    r: Rect,
) -> pc_detect::router::BalloonDetection {
    pc_detect::router::BalloonDetection {
        class,
        x1: r.x1 as f32,
        y1: r.y1 as f32,
        x2: r.x2 as f32,
        y2: r.y2 as f32,
        score: 0.9,
    }
}

/// `img1.jpg`, 640 x 480, the page of upstream's `good_detected_text.csv`. Its two blocks are
/// chosen so the tight tier (`pad(2)` then `right_pad(3)`, spec §9.3 step 5) lands EXACTLY on
/// the fixture's rects: (102,102,295,198) -> (100,100,297,200) -> (100,100,300,200) and
/// (536,277,587,412) -> (534,275,589,414) -> (534,275,592,414). 480 <= 4000: not resized.
/// Reading order (right-to-left, `-0.4 x1 + y1`): 60.0 before 61.4.
const IMG1_BLOCKS: [Rect; 2] = [
    Rect {
        x1: 102,
        y1: 102,
        x2: 295,
        y2: 198,
    },
    Rect {
        x1: 536,
        y1: 277,
        x2: 587,
        y2: 412,
    },
];

fn write_img1(dir: &Path) -> PathBuf {
    let page = dir.join("img1.jpg");
    RgbImage::from_pixel(640, 480, Rgb([255, 255, 255]))
        .save(&page)
        .unwrap();
    page
}

#[test]
// C6 (default tier, `run_batch` level). Upstream's two boxes and texts: the new CSV is the
// literal below (kinds from the mock router: first box balloon, second free_text); with its
// last field dropped it is byte-identical to the OLD path's `pc_cli::ocr_report(.., Csv)` for
// the same page, and to the committed upstream fixture (trailing newline aside, as
// `e4_ocr_report.rs` reads it). Red if the new path changes a rect, a text, the file-name
// column, the header, the order, or the terminator -- or if the old path changed.
fn the_csv_minus_kind_is_the_old_ocr_report_and_the_upstream_fixture() {
    use pc_detect::router::{BalloonClass, MockBalloonRouter};
    let dir = tempfile::tempdir().unwrap();
    let page = write_img1(dir.path());
    let router = MockBalloonRouter::new(vec![
        covering(BalloonClass::TextBubble, IMG1_BLOCKS[0]),
        covering(BalloonClass::TextFree, IMG1_BLOCKS[1]),
    ]);

    let (old, new) = old_and_new_csv(
        dir.path(),
        &page,
        &IMG1_BLOCKS,
        &["some text perhaps", "or nothing at all"],
        &router,
    );

    assert_eq!(
        new,
        "filename,startx,starty,endx,endy,text,kind\n\
         img1.jpg,100,100,300,200,some text perhaps,balloon\n\
         img1.jpg,534,275,592,414,or nothing at all,free_text\n"
    );
    assert_eq!(drop_kind_column(&new), old);
    let fixture = read_fixture_trimmed(&pc_testkit::paths::ocr_output("good_detected_text.csv"));
    assert_eq!(drop_kind_column(&new).trim_end_matches('\n'), fixture);
}

#[test]
// C6, quoting (RFC 4180 minimal, §16.11 item 12): texts holding `"`, `,` and a newline survive a
// round trip through an independent reader as exactly the engine's strings, with the kind as a
// separate last field; and the projection still equals the old path byte for byte. Red if the
// new writer quotes differently from the old one, or the kind lands inside a quoted text.
fn texts_with_quotes_commas_and_newlines_round_trip_and_project_onto_the_old_csv() {
    use pc_detect::router::{BalloonClass, MockBalloonRouter};
    const TEXTS: &[&str] = &["say \"a,b\"", "two\nlines, too"];
    let dir = tempfile::tempdir().unwrap();
    let page = write_img1(dir.path());
    let router = MockBalloonRouter::new(vec![
        covering(BalloonClass::TextFree, IMG1_BLOCKS[0]),
        covering(BalloonClass::TextBubble, IMG1_BLOCKS[1]),
    ]);

    let (old, new) = old_and_new_csv(dir.path(), &page, &IMG1_BLOCKS, TEXTS, &router);

    let records = parse_csv(&new);
    assert_eq!(records.len(), 3, "{new:?}");
    assert_eq!(
        records[1],
        [
            "img1.jpg",
            "100",
            "100",
            "300",
            "200",
            TEXTS[0],
            "free_text"
        ]
    );
    assert_eq!(
        records[2],
        ["img1.jpg", "534", "275", "592", "414", TEXTS[1], "balloon"]
    );
    assert_eq!(drop_kind_column(&new), old);
}

// ------------------------------------------------- C2 / C3: startup order and refusals

fn simple_page(dir: &Path) -> (PathBuf, PathBuf) {
    let replay = dir.join("replay");
    let page = write_page_and_replay(
        dir,
        &replay,
        "page01.png",
        (200, 200),
        &[Rect::new(20, 20, 80, 60)],
    );
    (page, replay)
}

fn write_corrupt_router_file(cache: &Path) {
    let models = pc_cli::paths::models_dir(cache);
    std::fs::create_dir_all(&models).unwrap();
    std::fs::write(models.join(ROUTER_FILE), [0_u8; 16]).unwrap();
}

#[test]
// C2. `--format csv` (the default) with no router file: exit 1 (`Err`) naming the router file and
// the required download (amended 2026-12-14), nothing written -- no report, and no page reached (the detect store,
// published by the first detected page, was never created). The profile's key is OFF, so the
// message must not blame `balloon_router = "lenient"`. Red if csv runs without a router
// (kind-less or guessed rows), refuses lazily per page, or names the wrong cause.
fn ocr_csv_with_no_router_file_is_refused_before_any_page_naming_the_required_download() {
    let dir = tempfile::tempdir().unwrap();
    let (page, replay) = simple_page(dir.path());
    let profile = write_profile(dir.path(), "p.toml", "");
    let cache = dir.path().join("cache");
    let report = dir.path().join("report.csv");
    let args = ocr_args(
        &[&page],
        &replay_spec(&replay),
        &profile,
        &cache,
        &report,
        &[],
    );

    let error = pc_cli::run_ocr_with_factory(args, &mock_factory(&[], "t"))
        .map(|code| format!("unexpected success, exit {code}"))
        .unwrap_or_else(|e| format!("{e:#}"));

    assert!(error.contains(REQUIRED_DOWNLOAD), "{error}");
    assert!(!error.contains("--include-optional"), "{error}");
    assert!(error.contains(ROUTER_FILE), "{error}");
    assert!(!error.contains("the profile sets"), "{error}");
    assert!(!report.exists(), "no report may be written");
    assert!(
        !pc_cli::paths::detect_store_dir(&cache).exists(),
        "no page may be detected before the refusal"
    );
}

#[test]
// C2, order: an OCR factory refusal comes BEFORE the router refusal (the factory is built first,
// as `lo6_latin_cli.rs` and `g1_c_device_refusal.rs` rely on). Red if the router is built before
// the factory.
fn an_ocr_factory_refusal_comes_before_the_router_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let (page, replay) = simple_page(dir.path());
    let profile = write_profile(dir.path(), "p.toml", "");
    let cache = dir.path().join("cache");
    let args = ocr_args(
        &[&page],
        &replay_spec(&replay),
        &profile,
        &cache,
        &dir.path().join("r.csv"),
        &[],
    );
    let refuse = |_: &Path, _: pc_core::device::Device, _: pc_config::OcrEngine| -> FactoryResult {
        Err(StageError::Model("sd3 factory refused".into()))
    };

    let error = pc_cli::run_ocr_with_factory(args, &refuse)
        .map(|code| format!("unexpected success, exit {code}"))
        .unwrap_or_else(|e| format!("{e:#}"));

    assert!(error.contains("sd3 factory refused"), "{error}");
    assert!(!error.contains("balloon router"), "{error}");
}

#[cfg(not(feature = "onnx"))]
#[test]
// C2, order (default tier): a detector-provider refusal (`--detector onnx` in a build without
// `onnx`) also comes BEFORE the router refusal. Red if the router is built before the provider.
fn a_detector_provider_refusal_comes_before_the_router_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let (page, _) = simple_page(dir.path());
    let profile = write_profile(dir.path(), "p.toml", "");
    let cache = dir.path().join("cache");
    let args = ocr_args(
        &[&page],
        "onnx",
        &profile,
        &cache,
        &dir.path().join("r.csv"),
        &[],
    );

    let error = pc_cli::run_ocr_with_factory(args, &mock_factory(&[], "t"))
        .map(|code| format!("unexpected success, exit {code}"))
        .unwrap_or_else(|e| format!("{e:#}"));

    assert!(
        error.contains(pc_cli::detector::ONNX_UNAVAILABLE),
        "{error}"
    );
    assert!(!error.contains("balloon router"), "{error}");
}

#[cfg(not(feature = "onnx"))]
#[test]
// C2 (default tier): a router file that passes presence and digest still cannot be used in a
// build without `onnx`: exit 1 naming the missing feature and `--format txt` as the way to run
// without a router -- and NOT the lenient key's remedy (`balloon_router = "off"`), which does not
// help `ocr`. Red if the build is attempted anyway, or the message tells the user to turn a key
// off that is not the cause.
fn ocr_csv_with_a_valid_router_file_in_a_build_without_onnx_names_the_missing_feature() {
    const TOY: pc_cli::router::RouterModelFile = pc_cli::router::RouterModelFile {
        name: "router-ok-toy",
        file_name: "router_ok.onnx",
        sha256: "0238dcdc46f60f238a0b0c24923f9a20a28d0bc8f1519bbe1a9e7505b05e31e3",
    };
    let dir = tempfile::tempdir().unwrap();
    let (page, replay) = simple_page(dir.path());
    let profile = write_profile(dir.path(), "p.toml", "");
    let cache = dir.path().join("cache");
    copy_toy_router(&cache, TOY.file_name);
    let report = dir.path().join("r.csv");
    let args = ocr_args(
        &[&page],
        &replay_spec(&replay),
        &profile,
        &cache,
        &report,
        &[],
    );

    let error = pc_cli::run_ocr_with_factory_and_router_file(args, &mock_factory(&[], "t"), &TOY)
        .map(|code| format!("unexpected success, exit {code}"))
        .unwrap_or_else(|e| format!("{e:#}"));

    assert!(
        error.contains("compiled without the `onnx` feature"),
        "{error}"
    );
    assert!(error.contains("--format txt"), "{error}");
    assert!(!error.contains("balloon_router = \"off\""), "{error}");
    assert!(!report.exists());
}

fn copy_toy_router(cache: &Path, as_name: &str) {
    let models = pc_cli::paths::models_dir(cache);
    std::fs::create_dir_all(&models).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../pc-detect/tests/data/br6/router_ok.onnx"),
        models.join(as_name),
    )
    .unwrap();
}

#[test]
// C3. `--format txt` with a CORRUPT router file present succeeds (the file is never opened or
// hashed), writes the §12.6 TXT for the page byte for byte as before SD-3 ("{file}: \n" then one
// line per box; hand-written), and the router store is never touched. Red if txt builds or
// reads the router, if a report sink is injected on a txt run (the OCR pass would be skipped and
// the TXT would come out empty), or if the TXT format changes.
fn ocr_txt_never_reads_the_router_file_and_writes_the_same_txt_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let (page, replay) = simple_page(dir.path());
    let profile = write_profile(
        dir.path(),
        "p.toml",
        "[text_detector]\nballoon_router = \"lenient\"\n",
    );
    let cache = dir.path().join("cache");
    write_corrupt_router_file(&cache);
    let report = dir.path().join("report.txt");
    let args = ocr_args(
        &[&page],
        &replay_spec(&replay),
        &profile,
        &cache,
        &report,
        &["--format", "txt"],
    );

    let code = pc_cli::run_ocr_with_factory(args, &mock_factory(&[], "SD3"));

    assert_eq!(code.map_err(|e| format!("{e:#}")), Ok(0));
    assert_eq!(
        std::fs::read_to_string(&report).unwrap(),
        "page01.png: \nSD3\n"
    );
    assert!(
        !pc_cli::paths::detect_store_dir(&cache)
            .join("router")
            .exists(),
        "the router store must not be touched by a txt run"
    );
}

// ------------------------------------------------------------- C8: the lenient-key notices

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

/// stderr of `panel-ocr ocr <page> --detector mock --profile-path <mode> --cache-dir <c>
/// --format <format>` (hermetic). The run itself fails later for want of OCR models; the
/// notice is printed before that.
fn ocr_stderr(mode: &str, format: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    let (page, _) = simple_page(dir.path());
    let profile = write_profile(
        dir.path(),
        "p.toml",
        &format!("[text_detector]\nballoon_router = \"{mode}\"\n"),
    );
    let cache = dir.path().join("cache");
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
            OsStr::new(format),
        ],
    );
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
// C8, the two texts, typed out (reviewed wording, not read back): txt says the key is ignored
// and the router is not used; csv says the key does not filter `ocr` and that the router only
// fills the `kind` column. Red if either text is changed without this test changing, or if the
// csv notice claims the router is not used.
fn the_two_lenient_key_notices_say_what_each_format_does() {
    assert_eq!(
        pc_cli::router::OCR_IGNORES_ROUTER_WARNING,
        "`[text_detector] balloon_router = \"lenient\"` is ignored by `ocr --format txt`: no \
         block is routed out and the balloon router is not used, so every detected block is read"
    );
    assert_eq!(
        pc_cli::router::OCR_CSV_ROUTER_NOTICE,
        "`[text_detector] balloon_router = \"lenient\"` does not filter `ocr`: every detected \
         block is read and listed, and the balloon router only fills the CSV's `kind` column \
         (`free_text` marks a block `clean` would leave untouched)"
    );
}

#[test]
// C8 / C3 (the frozen `br5` WARN, for txt): with the key lenient, `--format txt` prints the
// txt notice once and the csv notice never; `--format csv` the reverse. Red if csv still says
// the router is not used, or either notice is printed for the wrong format or twice.
fn a_lenient_key_prints_exactly_the_notice_of_the_chosen_format() {
    let txt = ocr_stderr("lenient", "txt");
    assert_eq!(
        txt.matches(pc_cli::router::OCR_IGNORES_ROUTER_WARNING)
            .count(),
        1,
        "{txt}"
    );
    assert!(
        !txt.contains(pc_cli::router::OCR_CSV_ROUTER_NOTICE),
        "{txt}"
    );
    let csv = ocr_stderr("lenient", "csv");
    assert_eq!(
        csv.matches(pc_cli::router::OCR_CSV_ROUTER_NOTICE).count(),
        1,
        "{csv}"
    );
    assert!(
        !csv.contains(pc_cli::router::OCR_IGNORES_ROUTER_WARNING),
        "{csv}"
    );
}

#[test]
// C8 control: with the key off neither notice is printed, in either format. Red if a notice is
// printed regardless of the key.
fn with_the_key_off_neither_notice_is_printed() {
    for format in ["csv", "txt"] {
        let err = ocr_stderr("off", format);
        assert!(
            !err.contains(pc_cli::router::OCR_IGNORES_ROUTER_WARNING),
            "{format}: {err}"
        );
        assert!(
            !err.contains(pc_cli::router::OCR_CSV_ROUTER_NOTICE),
            "{format}: {err}"
        );
    }
}

// ------------------------------------------------- end to end with a router (onnx tier)

/// UPPER and LOWER: the `x1_ocr_report_rows.rs` boxes, tight (18,18,85,62) and (18,98,85,142).
#[cfg(feature = "onnx")]
const UPPER: Rect = Rect {
    x1: 20,
    y1: 20,
    x2: 80,
    y2: 60,
};
#[cfg(feature = "onnx")]
const LOWER: Rect = Rect {
    x1: 20,
    y1: 100,
    x2: 80,
    y2: 140,
};

/// Run `ocr` in process with the toy router file; returns the report text.
#[cfg(feature = "onnx")]
fn ocr_csv_toy(
    pages: &[&Path],
    replay: &Path,
    profile: &Path,
    cache: &Path,
    report: &Path,
    script: &'static [&'static str],
    fallback: &'static str,
) -> String {
    let args = ocr_args(pages, &replay_spec(replay), profile, cache, report, &[]);
    let code = pc_cli::run_ocr_with_factory_and_router_file(
        args,
        &mock_factory(script, fallback),
        &TOY_FILE,
    )
    .map_err(|e| format!("{e:#}"));
    assert_eq!(code, Ok(0));
    std::fs::read_to_string(report).expect("the report was written")
}

/// Publish `detections` into `cache`'s router store under the toy router's identity for the
/// base image of `page` (a 200 x 200 PNG is its own base at the default targets).
#[cfg(feature = "onnx")]
fn seed_router_store(
    cache: &Path,
    page: &Path,
    detections: Vec<pc_detect::router::BalloonDetection>,
) {
    use pc_detect::router::BalloonRouter;
    let mock = pc_detect::router::MockBalloonRouter::new(detections);
    let stored = pc_pipeline::detect_store::StoreBackedRouter::new(
        &mock,
        pc_pipeline::detect_store::DetectStore::new(pc_cli::paths::detect_store_dir(cache)),
        pc_cli::detect_store::router_identity(&TOY_FILE, pc_core::device::Device::Cpu),
    );
    stored
        .detect_balloons(&image::open(page).unwrap().to_rgb8())
        .unwrap();
    assert_eq!(
        mock.calls(),
        1,
        "premise: the seed was computed, not served"
    );
}

#[cfg(feature = "onnx")]
#[test]
// C1 end to end. The router store holds, for this page under the toy identity, UPPER in a
// `text_bubble` and LOWER in a `text_free` detection; `ocr` (csv, the default) serves them
// (one `router store: hit `, no miss) and writes the literal CSV: hand-derived rects, the
// scripted texts in reading order, `balloon` then `free_text`. Red if csv prints the old
// 6-column report, drops the free-text box, loses the kind, or does not wrap the router in the
// store.
fn ocr_csv_lists_every_box_with_its_kind_end_to_end() {
    use pc_detect::router::BalloonClass;
    let dir = tempfile::tempdir().unwrap();
    let _ = log();
    let replay = dir.path().join("replay");
    let page = write_page_and_replay(
        dir.path(),
        &replay,
        "page01.png",
        (200, 200),
        &[UPPER, LOWER],
    );
    let profile = write_profile(dir.path(), "p.toml", "");
    let cache = dir.path().join("cache");
    copy_toy_router(&cache, TOY_FILE.file_name);
    seed_router_store(
        &cache,
        &page,
        vec![
            covering(BalloonClass::TextBubble, UPPER),
            covering(BalloonClass::TextFree, LOWER),
        ],
    );
    let seeded = lines_about(dir.path()).len();

    let csv = ocr_csv_toy(
        &[&page],
        &replay,
        &profile,
        &cache,
        &dir.path().join("report.csv"),
        &["ハロー", "ワールド"],
        "",
    );

    assert_eq!(
        csv,
        "filename,startx,starty,endx,endy,text,kind\n\
         page01.png,18,18,85,62,ハロー,balloon\n\
         page01.png,18,98,85,142,ワールド,free_text\n"
    );
    let lines = lines_about(dir.path())[seeded..].to_vec();
    assert_eq!(
        (
            count_in(&lines, "router store: hit "),
            count_in(&lines, "router store: miss ")
        ),
        (1, 0),
        "{lines:#?}"
    );
}

#[cfg(feature = "onnx")]
#[test]
// C1/C2 with an EMPTY store: the toy session itself runs (one `router store: miss `) and labels
// both boxes `balloon` (its two detections cover the page with tb = tf = 1.0, a tie, kept: the
// producer-checked property `br5_router_cli.rs` also relies on). Red if the built router is not
// injected (the pipeline refuses run-fatally) or the kind column is not the router's.
fn ocr_csv_runs_the_router_on_a_store_miss() {
    let dir = tempfile::tempdir().unwrap();
    let _ = log();
    let replay = dir.path().join("replay");
    let page = write_page_and_replay(
        dir.path(),
        &replay,
        "page01.png",
        (200, 200),
        &[UPPER, LOWER],
    );
    let profile = write_profile(dir.path(), "p.toml", "");
    let cache = dir.path().join("cache");
    copy_toy_router(&cache, TOY_FILE.file_name);

    let csv = ocr_csv_toy(
        &[&page],
        &replay,
        &profile,
        &cache,
        &dir.path().join("report.csv"),
        &[],
        "t",
    );

    assert_eq!(
        csv,
        "filename,startx,starty,endx,endy,text,kind\n\
         page01.png,18,18,85,62,t,balloon\n\
         page01.png,18,98,85,142,t,balloon\n"
    );
    let lines = lines_about(dir.path());
    assert_eq!(
        (
            count_in(&lines, "router store: miss "),
            count_in(&lines, "router store: hit ")
        ),
        (1, 0),
        "{lines:#?}"
    );
}

#[cfg(feature = "onnx")]
#[test]
// C4 (E-H) end to end: one page whose replay fixture holds no block -> the file holds the
// header line alone (exit 0). Red if an empty run writes `""` or the old 6-column header.
fn ocr_csv_with_no_box_anywhere_writes_the_header_alone() {
    let dir = tempfile::tempdir().unwrap();
    let replay = dir.path().join("replay");
    let page = write_page_and_replay(dir.path(), &replay, "page01.png", (200, 200), &[]);
    let profile = write_profile(dir.path(), "p.toml", "");
    let cache = dir.path().join("cache");
    copy_toy_router(&cache, TOY_FILE.file_name);

    let csv = ocr_csv_toy(
        &[&page],
        &replay,
        &profile,
        &cache,
        &dir.path().join("report.csv"),
        &[],
        "t",
    );

    assert_eq!(csv, HEADER);
}

#[cfg(feature = "onnx")]
#[test]
// C4 (E-H) end to end, the other empty case: the only page FAILS (its replay fixture is missing,
// a per-image error), so no page is recorded at all; the run exits 2 and the file still holds
// the header line alone. Red if a run with no recorded page writes `""` (what
// `write_report_csv(&[])` returns).
fn ocr_csv_where_every_page_failed_writes_the_header_alone() {
    let dir = tempfile::tempdir().unwrap();
    let replay = dir.path().join("replay");
    std::fs::create_dir_all(&replay).unwrap();
    let page = dir.path().join("page01.png");
    RgbImage::from_pixel(200, 200, Rgb([255, 255, 255]))
        .save(&page)
        .unwrap();
    let profile = write_profile(dir.path(), "p.toml", "");
    let cache = dir.path().join("cache");
    copy_toy_router(&cache, TOY_FILE.file_name);
    let report = dir.path().join("report.csv");
    let args = ocr_args(
        &[&page],
        &replay_spec(&replay),
        &profile,
        &cache,
        &report,
        &[],
    );

    let code =
        pc_cli::run_ocr_with_factory_and_router_file(args, &mock_factory(&[], "t"), &TOY_FILE)
            .map_err(|e| format!("{e:#}"));

    assert_eq!(
        code,
        Ok(pc_pipeline::EXIT_PARTIAL),
        "premise: the page failed"
    );
    assert_eq!(std::fs::read_to_string(&report).unwrap(), HEADER);
}

#[cfg(feature = "onnx")]
#[test]
// C5 end to end: three pages given as c, a, b (not file-name order), three threads, one block
// each at its own height (k = 0, 1, 2 -> block (20, 20+40k, 80, 60+40k), tight
// (18, 18+40k, 85, 62+40k)); the rows come out c, a, b. Five runs, so an unordered writer is
// very unlikely to pass by luck. Red if rows follow the threads or the names.
fn ocr_csv_rows_follow_the_input_order_on_several_threads() {
    let dir = tempfile::tempdir().unwrap();
    let replay = dir.path().join("replay");
    let mut pages = Vec::new();
    for (k, name) in ["c.png", "a.png", "b.png"].into_iter().enumerate() {
        let k = k as i32;
        pages.push(write_page_and_replay(
            dir.path(),
            &replay,
            name,
            (200, 200),
            &[Rect::new(20, 20 + 40 * k, 80, 60 + 40 * k)],
        ));
    }
    let profile = write_profile(dir.path(), "p.toml", "[general]\nmax_threads = 3\n");
    let cache = dir.path().join("cache");
    copy_toy_router(&cache, TOY_FILE.file_name);
    let refs: Vec<&Path> = pages.iter().map(PathBuf::as_path).collect();

    for run in 0..5 {
        let csv = ocr_csv_toy(
            &refs,
            &replay,
            &profile,
            &cache,
            &dir.path().join(format!("report{run}.csv")),
            &[],
            "t",
        );
        assert_eq!(
            csv,
            "filename,startx,starty,endx,endy,text,kind\n\
             c.png,18,18,85,62,t,balloon\n\
             a.png,18,58,85,102,t,balloon\n\
             b.png,18,98,85,142,t,balloon\n",
            "run {run}"
        );
    }
}

#[cfg(feature = "onnx")]
#[test]
// C6 end to end (cookbook rule 12: the gate on the SHIPPED artifact). `ocr --format csv` over
// upstream's page writes a CSV whose projection (kind dropped) is the committed upstream fixture
// AND the old path's `pc_cli::ocr_report(.., Csv)` for an equivalent non-sink run with the same
// replay detector (`pc_cli::detector::build_provider`). Red if what `ocr` prints stops being
// §12.6's rows plus one column.
fn the_shipped_ocr_csv_minus_kind_is_the_upstream_fixture_and_the_old_report() {
    let dir = tempfile::tempdir().unwrap();
    let page = write_img1(dir.path());
    let replay = dir.path().join("replay");
    let mut mask = GrayImage::new(640, 480);
    for block in IMG1_BLOCKS {
        for y in block.y1..block.y2 {
            for x in block.x1..block.x2 {
                mask.put_pixel(x as u32, y as u32, Luma([255]));
            }
        }
    }
    pc_detect::write_replay_fixture(
        &replay,
        "img1",
        &mask,
        &IMG1_BLOCKS
            .iter()
            .map(|&rect| pc_detect::RawBlock {
                rect,
                class_index: 1,
                confidence: 0.9,
            })
            .collect::<Vec<_>>(),
    );
    let profile = write_profile(dir.path(), "p.toml", "");
    let cache = dir.path().join("cache");
    copy_toy_router(&cache, TOY_FILE.file_name);
    const TEXTS: &[&str] = &["some text perhaps", "or nothing at all"];

    let shipped = ocr_csv_toy(
        &[&page],
        &replay,
        &profile,
        &cache,
        &dir.path().join("report.csv"),
        TEXTS,
        "",
    );

    let provider = pc_cli::detector::build_provider(
        &pc_cli::DetectorSpec::Replay(replay.clone()),
        None,
        None,
        &dir.path().join("old-cache"),
        &pc_config::Profile::default().text_detector,
        pc_core::device::Device::Cpu,
    )
    .unwrap();
    let factory = pc_ocr::MockOcrFactory::new(
        pc_ocr::MockOcrEngine::new().with_script(TEXTS.iter().copied()),
    );
    let ctx = pc_pipeline::PipelineCtx::new(provider.as_ref()).with_ocr(&factory);
    let summary = pc_pipeline::run_batch(
        std::slice::from_ref(&page),
        &ocr_options(&dir.path().join("old-cache")),
        &ctx,
    );
    let old = pc_cli::ocr_report(&summary, pc_export::ReportFormat::Csv);

    assert_eq!(
        old.lines().count(),
        3,
        "premise: header + two rows: {old:?}"
    );
    assert_eq!(drop_kind_column(&shipped), old);
    assert_eq!(
        drop_kind_column(&shipped).trim_end_matches('\n'),
        read_fixture_trimmed(&pc_testkit::paths::ocr_output("good_detected_text.csv"))
    );
}

/// `clean <page> --detector replay:<r> --profile-path <p> --cache-dir <c> --output-dir <out>`
/// in process with the toy router file; returns the exit code.
#[cfg(feature = "onnx")]
fn clean_toy(page: &Path, replay: &Path, profile: &Path, cache: &Path, out: &Path) -> i32 {
    use clap::Parser;
    let detector = replay_spec(replay);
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
    pc_cli::run_clean_with_router_file(args, &TOY_FILE).expect("a lenient clean")
}

#[cfg(feature = "onnx")]
const LENIENT: &str = "[text_detector]\nballoon_router = \"lenient\"\n";

#[cfg(feature = "onnx")]
#[test]
// C7, `ocr` then `clean`: the `ocr` run misses both stores once; a lenient `clean` of the same
// page on the same cache root then logs exactly one `detect store: hit ` and one
// `router store: hit ` and no miss of either. Red if `ocr` does not publish into the router
// store, or keys the router differently from `clean`.
fn ocr_then_clean_the_clean_hits_the_detect_and_router_stores() {
    let dir = tempfile::tempdir().unwrap();
    let _ = log();
    let replay = dir.path().join("replay");
    let page = write_page_and_replay(dir.path(), &replay, "page01.png", (200, 200), &[UPPER]);
    let profile = write_profile(dir.path(), "p.toml", LENIENT);
    let cache = dir.path().join("cache");
    copy_toy_router(&cache, TOY_FILE.file_name);

    ocr_csv_toy(
        &[&page],
        &replay,
        &profile,
        &cache,
        &dir.path().join("report.csv"),
        &[],
        "t",
    );
    let after_ocr = lines_about(dir.path());
    assert_eq!(
        (
            count_in(&after_ocr, "detect store: miss "),
            count_in(&after_ocr, "router store: miss ")
        ),
        (1, 1),
        "premise: ocr detected and classified: {after_ocr:#?}"
    );

    assert_eq!(
        clean_toy(&page, &replay, &profile, &cache, &dir.path().join("out")),
        0
    );
    let clean = lines_about(dir.path())[after_ocr.len()..].to_vec();
    assert_eq!(
        [
            count_in(&clean, "detect store: hit "),
            count_in(&clean, "router store: hit "),
            count_in(&clean, "detect store: miss "),
            count_in(&clean, "router store: miss "),
        ],
        [1, 1, 0, 0],
        "{clean:#?}"
    );
}

#[cfg(feature = "onnx")]
#[test]
// C7, `clean` then `ocr`: after a lenient `clean`, `ocr --format csv` logs exactly one
// `detect store: hit ` and one `router store: hit ` and no miss, and writes the same CSV as an
// `ocr` over an EMPTY store (which misses both, so it detected and classified for real). Red if
// `ocr` does not wrap the router, or a hit serves other data than a fresh run.
fn clean_then_ocr_the_ocr_hits_both_stores_and_writes_what_a_fresh_ocr_writes() {
    let dir = tempfile::tempdir().unwrap();
    let _ = log();
    let replay = dir.path().join("replay");
    let page = write_page_and_replay(
        dir.path(),
        &replay,
        "page01.png",
        (200, 200),
        &[UPPER, LOWER],
    );
    let profile = write_profile(dir.path(), "p.toml", LENIENT);
    let cache = dir.path().join("cache");
    let fresh = dir.path().join("fresh-cache");
    copy_toy_router(&cache, TOY_FILE.file_name);
    copy_toy_router(&fresh, TOY_FILE.file_name);

    assert_eq!(
        clean_toy(&page, &replay, &profile, &cache, &dir.path().join("out")),
        0
    );
    let after_clean = lines_about(dir.path()).len();

    let hit = ocr_csv_toy(
        &[&page],
        &replay,
        &profile,
        &cache,
        &dir.path().join("hit.csv"),
        &[],
        "t",
    );
    let ocr = lines_about(dir.path())[after_clean..].to_vec();
    assert_eq!(
        [
            count_in(&ocr, "detect store: hit "),
            count_in(&ocr, "router store: hit "),
            count_in(&ocr, "detect store: miss "),
            count_in(&ocr, "router store: miss "),
        ],
        [1, 1, 0, 0],
        "{ocr:#?}"
    );

    let before_fresh = lines_about(dir.path()).len();
    let reference = ocr_csv_toy(
        &[&page],
        &replay,
        &profile,
        &fresh,
        &dir.path().join("fresh.csv"),
        &[],
        "t",
    );
    let fresh_lines = lines_about(dir.path())[before_fresh..].to_vec();
    assert_eq!(
        (
            count_in(&fresh_lines, "detect store: miss "),
            count_in(&fresh_lines, "router store: miss ")
        ),
        (1, 1),
        "the reference must detect and classify afresh: {fresh_lines:#?}"
    );
    assert_eq!(hit.lines().count(), 3, "anti-vacuity: two rows: {hit:?}");
    assert_eq!(hit, reference);
}

// --------------------------------------------- C1: the stdout path (onnx tier, subprocess)

/// Environment variable through which [`ocr_csv_to_stdout_helper`] receives its working dir.
#[cfg(feature = "onnx")]
const STDOUT_HELPER_DIR: &str = "PANEL_OCR_SD3_STDOUT_HELPER_DIR";
#[cfg(feature = "onnx")]
const STDOUT_BEGIN: &str = "<<<sd3-stdout-begin>>>";

#[cfg(feature = "onnx")]
#[test]
#[ignore = "helper: spawned by `ocr_csv_without_output_writes_the_same_csv_to_stdout`"]
// Not a test on its own: runs `ocr` (csv, NO `--output`) in process so its stdout is the real
// process stdout of this child test binary. Does nothing unless the parent sets the variable.
fn ocr_csv_to_stdout_helper() {
    use clap::Parser;
    let Some(dir) = std::env::var_os(STDOUT_HELPER_DIR) else {
        return;
    };
    let dir = PathBuf::from(dir);
    let page = dir.join("page01.png");
    let detector = replay_spec(&dir.join("replay"));
    let profile = dir.join("p.toml");
    let cache = dir.join("cache-stdout");
    let cli = pc_cli::args::Cli::try_parse_from([
        OsStr::new("panel-ocr"),
        OsStr::new("ocr"),
        page.as_os_str(),
        OsStr::new("--detector"),
        OsStr::new(&detector),
        OsStr::new("--profile-path"),
        profile.as_os_str(),
        OsStr::new("--cache-dir"),
        cache.as_os_str(),
    ])
    .expect("valid ocr arguments");
    let pc_cli::args::Command::Ocr(args) = cli.command else {
        panic!("parsed an `ocr` command line into another subcommand");
    };
    print!("{STDOUT_BEGIN}");
    let code = pc_cli::run_ocr_with_factory_and_router_file(
        args,
        &mock_factory(&["ハロー", "ワールド"], ""),
        &TOY_FILE,
    )
    .map_err(|e| format!("{e:#}"));
    assert_eq!(code, Ok(0));
}

#[cfg(feature = "onnx")]
#[test]
// C1, the stdout path: `ocr --format csv` with no `--output` prints, as the first bytes of its
// output, exactly the CSV the same run writes with `--output FILE` (anti-vacuity: that file is
// the 3-line literal of two rows). Run as a child process (this test binary re-invoked on the
// ignored helper with `--nocapture`), because in process `print!` goes to the test harness's
// capture. Red if the csv path prints nothing, prints the old 6-column report, or prints a
// different CSV from the one it writes to a file.
fn ocr_csv_without_output_writes_the_same_csv_to_stdout() {
    let dir = tempfile::tempdir().unwrap();
    let replay = dir.path().join("replay");
    let page = write_page_and_replay(
        dir.path(),
        &replay,
        "page01.png",
        (200, 200),
        &[UPPER, LOWER],
    );
    let profile = write_profile(dir.path(), "p.toml", "");
    for cache in ["cache-file", "cache-stdout"] {
        copy_toy_router(&dir.path().join(cache), TOY_FILE.file_name);
    }
    let file_csv = ocr_csv_toy(
        &[&page],
        &replay,
        &profile,
        &dir.path().join("cache-file"),
        &dir.path().join("report.csv"),
        &["ハロー", "ワールド"],
        "",
    );
    assert_eq!(
        file_csv,
        "filename,startx,starty,endx,endy,text,kind\n\
         page01.png,18,18,85,62,ハロー,balloon\n\
         page01.png,18,98,85,142,ワールド,balloon\n",
        "premise: the --output run wrote two rows"
    );

    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "ocr_csv_to_stdout_helper",
            "--exact",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(STDOUT_HELPER_DIR, dir.path())
        .output()
        .expect("re-run this test binary");
    let stdout = String::from_utf8_lossy(&child.stdout).into_owned();
    assert!(
        child.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&child.stderr)
    );
    let (_, printed) = stdout
        .split_once(STDOUT_BEGIN)
        .unwrap_or_else(|| panic!("the helper did not run: {stdout}"));
    assert!(printed.starts_with(&file_csv), "{printed:?}");
}

#[test]
// The `ocr` help says what each format needs (task SD-3): csv has a `kind` column and needs the
// router download; txt needs no router. Whitespace-normalised (clap wraps at spaces). Red if the
// help still promises a plain CSV/TXT report with no router requirement. Amended 2026-12-14 (the
// router is Required): the needle is the plain download and the old `--include-optional` remedy
// is pinned absent; renamed from `..._needs_the_optional_router_and_txt_does_not`.
fn the_ocr_help_says_csv_has_kind_and_needs_the_router_and_txt_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let output = panel_ocr(dir.path(), &[OsStr::new("ocr"), OsStr::new("--help")]);
    assert!(output.status.success());
    let help = String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for needle in [
        "`kind` column",
        "panel-ocr models download",
        "`--format txt` does not",
        "filename,startx,starty,endx,endy,text,kind",
        "needs no router",
    ] {
        assert!(help.contains(needle), "{needle:?} missing from: {help}");
    }
    assert!(!help.contains("--include-optional"), "{help}");
}
