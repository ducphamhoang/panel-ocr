//! Task LO-7 (the registry task) -- what the two Latin OCR registry entries change in `pc-cli`
//! (spec §16.57 items 4 and 10; §16.38 item 19(b)-(d); §16.58 item 4, the interim seam this task
//! removes). Most tests run the real binary (`CARGO_BIN_EXE_panel-ocr`), because what this task
//! must change is what `models download`, `models verify` and `models path` PRINT, which a test of
//! `pc_models::selected` cannot see (cookbook rule 12).
//!
//! No test here touches the network. `models verify` and `models path` never fetch. The two
//! `models download` tests make `<cache>/models` a regular FILE, so the first selected model's
//! installation fails creating that directory; that this happens before any transfer is attempted
//! is by construction (`pc_models::install` creates the directory before it calls the fetcher),
//! and what the tests assert is only that the failure is not a transport error. The
//! "SKIPPED (optional)" lines are printed before the first installation (`run_models`), so they
//! are observable on that failing run. Both tiers run every test except the one marked `onnx`.
//!
//! Expected values are literals: registry names fixed by §16.57 item 10, file names and digests
//! of the upload bundle (§16.57 item 4), byte counts measured on the files (§16.57 item 10), the
//! skip-notice and verify-row formats as `x1_args.rs` pins them, and the sha256 of 8,069,654 zero
//! bytes from `sha256sum`/`openssl`/Python (`evidence/literals.txt`). None is read back from the
//! code under test.
//!
//! FROZEN once committed (CLAUDE.md step 2).
//!
//! **Amended per §16.59 (pending ratification; cookbook rule 8 exit 2), task T1:** the
//! `balloon-text-router` entry is a third `Requirement::Optional` registry member, so three tests
//! change value: `models_path_lists_both_latin_files_at_their_managed_paths` and
//! `models_verify_with_the_flag_reports_both_absent_latin_files_as_not_installed` keep their names
//! (still true) and their expected name sets gain `ROUTER_NAME`;
//! `a_plain_models_download_names_the_two_latin_files_it_skips` is renamed
//! `a_plain_models_download_names_the_three_optional_files_it_skips` (its old name became false)
//! and expects three notices. No other test in this file changed.
//!
//! **Amended 2026-12-14 (maintainer decision "Router thành required."; brief
//! `router-required-autodownload_v01`):** the router entry is `Requirement::Required`, so two tests
//! change value: `a_plain_models_verify_reports_no_latin_row` keeps its name (still true) and its
//! expected row set gains `ROUTER_NAME`; `a_plain_models_download_names_the_three_optional_files_it_skips`
//! gets its original name `a_plain_models_download_names_the_two_latin_files_it_skips` back and
//! expects the two Latin notices only. No other test in this file changed.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const DETECTOR_NAME: &str = "latin-ocr-detector";
const RECOGNIZER_NAME: &str = "latin-ocr-recognizer";
/// Amended per §16.59 (pending ratification): the third Optional registry entry.
const ROUTER_NAME: &str = "balloon-text-router";
const DETECTOR_FILE: &str = "PP-OCRv3_mobile_det.onnx";
const RECOGNIZER_FILE: &str = "latin_PP-OCRv5_mobile_rec.onnx";
const DETECTOR_SHA256: &str = "803077781e618a57491d288d7c19454aeb2025b04f4f51dfa78a8811d6b33512";
const RECOGNIZER_SHA256: &str = "81296a50560c324fc698ec3885551124fbaada5bff2f967b4a0993b01a163c5c";
/// §16.57 item 10: "2,467,348 and 8,069,654, measured on the files".
const DETECTOR_SIZE: u64 = 2_467_348;
const RECOGNIZER_SIZE: u64 = 8_069_654;
/// sha256 of `RECOGNIZER_SIZE` zero bytes (`head -c 8069654 /dev/zero | sha256sum`).
const ZEROS_RECOGNIZER_SIZE_SHA256: &str =
    "5eb0c232301e49e06b905d6f34efd9c7ea46d00e1bd94bd6a9f1ee8d646f7380";

const REQUIRED_NAMES: [&str; 4] = [
    "comic-text-detector",
    "manga-ocr-encoder",
    "manga-ocr-decoder",
    "lama-manga-inpainter",
];

/// The binary with every config/cache discovery variable pointed into the test's own directory
/// (the same hermetic environment as `lo6_latin_cli.rs`) and `RUST_LOG` removed.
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

/// `panel-ocr models <args> --cache-dir <dir>/cache` in the hermetic environment.
fn models(dir: &Path, args: &[&str]) -> Output {
    let cache = dir.join("cache");
    let mut argv: Vec<&OsStr> = vec![OsStr::new("models")];
    argv.extend(args.iter().map(OsStr::new));
    argv.push(OsStr::new("--cache-dir"));
    argv.push(cache.as_os_str());
    panel_ocr(dir, &argv)
}

fn stdout_lines(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_owned)
        .collect()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The first tab-separated field of every row that has one (row lines of `verify` and `path`).
fn row_names(lines: &[String]) -> BTreeSet<String> {
    lines
        .iter()
        .filter_map(|line| line.split_once('\t').map(|(name, _)| name.to_owned()))
        .collect()
}

fn models_dir(dir: &Path) -> PathBuf {
    dir.join("cache").join("models")
}

fn put(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

// ------------------------------------------------------------------ expected_size

/// §16.57 item 10: "`crates/pc-cli/src/models.rs`'s `expected_size` gains the two byte counts
/// (2,467,348 and 8,069,654, measured on the files, with a test against those measured values)".
/// Red on a typo in either count, on the two swapped, or on a missing arm (`None`).
#[test]
fn expected_size_is_the_measured_byte_count_of_each_latin_file() {
    assert_eq!(
        pc_cli::models::expected_size(&pc_models::LATIN_OCR_DETECTOR),
        Some(DETECTOR_SIZE)
    );
    assert_eq!(
        pc_cli::models::expected_size(&pc_models::LATIN_OCR_RECOGNIZER),
        Some(RECOGNIZER_SIZE)
    );
}

// ------------------------------------------------------------------ models path

/// §16.57 item 10: "`models path` gains two rows"; §16.38 item 19(a)-(b): `models path` lists
/// EVERY registry entry. The rows are the six names (a set, not a count), and each Latin row is
/// `<name>\t<managed path>\t<missing|present>` for its own file, so a hand-placed file shows as
/// present -- the harm §16.58 item 4 recorded for the interim seam ("`models path` does not list
/// it") is gone. Red if `path` iterates a required-only list, if a Latin entry resolves another
/// file, or if the two names are swapped.
#[test]
fn models_path_lists_both_latin_files_at_their_managed_paths() {
    let dir = tempfile::tempdir().unwrap();
    let models_path = models_dir(dir.path());
    put(
        &models_path,
        RECOGNIZER_FILE,
        b"hand-placed, not checked by `path`",
    );
    let output = models(dir.path(), &["path"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let lines = stdout_lines(&output);
    let mut expected = set(&REQUIRED_NAMES);
    // amended per §16.59 (pending ratification): + ROUTER_NAME.
    expected.extend(set(&[DETECTOR_NAME, RECOGNIZER_NAME, ROUTER_NAME]));
    assert_eq!(row_names(&lines), expected, "{lines:#?}");
    let detector_row = format!(
        "{DETECTOR_NAME}\t{}\tmissing",
        models_path.join(DETECTOR_FILE).display()
    );
    let recognizer_row = format!(
        "{RECOGNIZER_NAME}\t{}\tpresent",
        models_path.join(RECOGNIZER_FILE).display()
    );
    assert!(
        lines.contains(&detector_row),
        "{detector_row:?} in {lines:#?}"
    );
    assert!(
        lines.contains(&recognizer_row),
        "{recognizer_row:?} in {lines:#?}"
    );
}

// ------------------------------------------------------------------ models verify

/// §16.38 item 19(b) and its RULING: a plain `models verify` scopes its rows like a plain
/// `download`, so its default output gains no row; the two Optional Latin entries are NOT
/// reported without the flag. The rows are exactly the required names: the four above plus the
/// router, `Required` since 2026-12-14 (amended that day). (Exit code 1: the
/// required models are absent in this empty cache, §16.38 item 19(d).)
#[test]
fn a_plain_models_verify_reports_no_latin_row() {
    let dir = tempfile::tempdir().unwrap();
    let output = models(dir.path(), &["verify"]);
    let lines = stdout_lines(&output);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    // amended 2026-12-14 (maintainer: "Router thành required."): + ROUTER_NAME.
    let mut expected = set(&REQUIRED_NAMES);
    expected.extend(set(&[ROUTER_NAME]));
    assert_eq!(row_names(&lines), expected, "{lines:#?}");
}

/// §16.38 item 19(b)/(d) for the two Optional entries: `models verify --include-optional` reports
/// both, and an absent one reads `NOT INSTALLED (optional)` at its managed path (a non-failing
/// status). The full row strings are literals in the format `x1_args.rs` pins for `verify_row`.
/// Red if `verify` does not see the entries, or if an entry is `Required` (`MISSING`).
#[test]
fn models_verify_with_the_flag_reports_both_absent_latin_files_as_not_installed() {
    let dir = tempfile::tempdir().unwrap();
    let models_path = models_dir(dir.path());
    let output = models(dir.path(), &["verify", "--include-optional"]);
    let lines = stdout_lines(&output);
    for (name, file) in [
        (DETECTOR_NAME, DETECTOR_FILE),
        (RECOGNIZER_NAME, RECOGNIZER_FILE),
    ] {
        let row = format!(
            "{name}\tNOT INSTALLED (optional)\t{}",
            models_path.join(file).display()
        );
        assert!(lines.contains(&row), "{row:?} in {lines:#?}");
    }
    let mut expected = set(&REQUIRED_NAMES);
    // amended per §16.59 (pending ratification): + ROUTER_NAME.
    expected.extend(set(&[DETECTOR_NAME, RECOGNIZER_NAME, ROUTER_NAME]));
    assert_eq!(row_names(&lines), expected, "{lines:#?}");
}

/// §16.38 item 19(d) (an `Optional` model "that is present and fails its digest or size check")
/// and §16.58 item 4's harm ("`models verify` cannot check a hand-placed Latin file"): with the
/// flag, `verify` now checks both hand-placed files. A 30-byte detector is a SIZE MISMATCH
/// against 2,467,348 (so `expected_size` reaches `verify`); a recogniser of exactly 8,069,654
/// zero bytes is a HASH MISMATCH against the registry digest, with the zero bytes' digest as
/// `actual`. Red if the detector's byte count is wrong or missing (its row would change), if the
/// recogniser's byte count is wrong (its row would become a SIZE MISMATCH), if `verify` checks no
/// size at all, or if a digest other than the registry's is checked. NOT red if only the
/// recogniser's `expected_size` arm is missing: the size check is then skipped and the zero
/// bytes still fail on their digest, the same row (mutant M10; only
/// `expected_size_is_the_measured_byte_count_of_each_latin_file` catches that).
/// The exit code 1 asserted below does NOT pin item 19(d)'s "is still a failure" for the Latin
/// rows: the required models are absent in this empty cache, which alone makes the exit 1, so an
/// implementation that ignored a failing Optional row in the exit code stays green (probe N10;
/// PLAN L8). The test pins the two ROWS, not the classification of their status.
#[test]
fn models_verify_with_the_flag_checks_hand_placed_latin_files_by_size_and_digest() {
    let dir = tempfile::tempdir().unwrap();
    let models_path = models_dir(dir.path());
    let det = put(
        &models_path,
        DETECTOR_FILE,
        b"this is not a Latin OCR model\n",
    );
    let rec = put(
        &models_path,
        RECOGNIZER_FILE,
        &vec![0_u8; RECOGNIZER_SIZE as usize],
    );
    let output = models(dir.path(), &["verify", "--include-optional"]);
    let lines = stdout_lines(&output);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let detector_row = format!(
        "{DETECTOR_NAME}\tSIZE MISMATCH\t{}\tactual=30\texpected={DETECTOR_SIZE}",
        det.display()
    );
    let recognizer_row = format!(
        "{RECOGNIZER_NAME}\tHASH MISMATCH\t{}\tactual={ZEROS_RECOGNIZER_SIZE_SHA256}\texpected={RECOGNIZER_SHA256}",
        rec.display()
    );
    assert!(
        lines.contains(&detector_row),
        "{detector_row:?} in {lines:#?}"
    );
    assert!(
        lines.contains(&recognizer_row),
        "{recognizer_row:?} in {lines:#?}"
    );
}

// ------------------------------------------------------------------ models download

/// The cache root whose `models` is a regular FILE: installing the first selected model fails
/// creating the directory (module comment).
fn cache_that_cannot_hold_models(dir: &Path) {
    let cache = dir.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(
        cache.join("models"),
        b"a file where the models directory would be",
    )
    .unwrap();
}

/// The premise of the two `download` tests: the run failed installing a model, and the failure
/// was not a transport error (`ModelError::Transport` renders as "failed to fetch model"). It
/// does not prove that no transfer was attempted, nor which model failed or why (the order of
/// `ALL` is not specified).
fn assert_failed_installing_a_model_not_on_a_transport_error(err: &str) {
    assert!(err.contains("failed to install model `"), "premise: {err}");
    assert!(!err.contains("failed to fetch model"), "premise: {err}");
}

/// §16.38 item 19(c) as §16.57 items 4 and 10 apply it: "A plain `models download` will then also
/// print two \"skipped (optional)\" lines". The lines are exactly the two notices, one per Latin
/// entry, each naming the model and `--include-optional` (format pinned by `x1_args.rs`). The
/// premise is asserted too: the run failed installing a model, not on a transport error, and the
/// notices are printed before the first installation, so these two lines are the whole of
/// stdout (compared as a sorted list, so a duplicated notice is caught). Red if either Latin
/// entry is `Required` (no notice), if a required model is announced as skipped, or if a skip is
/// silent.
// Amended per §16.59 (pending ratification): renamed from
// `a_plain_models_download_names_the_two_latin_files_it_skips`, whose name became false; the
// sorted lines gain the router's notice (three Optional entries, three notices). Amended again
// 2026-12-14 (maintainer: "Router thành required."): the router is Required, so its notice is gone
// and the original name and two-notice expectation are restored.
#[test]
fn a_plain_models_download_names_the_two_latin_files_it_skips() {
    let dir = tempfile::tempdir().unwrap();
    cache_that_cannot_hold_models(dir.path());
    let output = models(dir.path(), &["download"]);
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert_failed_installing_a_model_not_on_a_transport_error(&err);
    let mut lines = stdout_lines(&output);
    lines.sort();
    let notice = |name: &str| {
        format!(
            "{name}\tSKIPPED (optional)\trun `panel-ocr models download --include-optional` to fetch it"
        )
    };
    assert_eq!(lines, vec![notice(DETECTOR_NAME), notice(RECOGNIZER_NAME)]);
}

/// §16.38 item 19(b): with `--include-optional` the Latin entries are selected, so nothing is
/// announced as skipped; stdout is empty on the same failing run. Red if a selected entry is still
/// announced as skipped.
#[test]
fn models_download_with_the_flag_skips_nothing() {
    let dir = tempfile::tempdir().unwrap();
    cache_that_cannot_hold_models(dir.path());
    let output = models(dir.path(), &["download", "--include-optional"]);
    let err = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert_failed_installing_a_model_not_on_a_transport_error(&err);
    assert!(
        output.stdout.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

/// The user-visible `--help` of the flag (the doc comments of `args.rs`) said, before this task,
/// "No model is currently optional ... so this fetches nothing extra today" (`download`) and "No
/// model is currently optional (§16.46 item 11(b)/(c)), so this adds no row today" (`verify`).
/// §16.57 items 4 and 10 make both false: with the Latin entries, `--include-optional` fetches two
/// files and adds two rows. Phrase-based negative pins on those two stale statements, with a
/// positive control that each output is the help of a command that has the flag. Red if either
/// stale statement is still shown to the user.
#[test]
fn the_include_optional_help_no_longer_says_that_no_model_is_optional() {
    let dir = tempfile::tempdir().unwrap();
    for sub in ["download", "verify"] {
        let output = panel_ocr(
            dir.path(),
            &[OsStr::new("models"), OsStr::new(sub), OsStr::new("--help")],
        );
        let help = String::from_utf8_lossy(&output.stdout);
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert!(help.contains("--include-optional"), "{sub}: {help}");
        for stale in [
            "No model is currently optional",
            "nothing extra today",
            "no row today",
        ] {
            assert!(!help.contains(stale), "{sub}: {stale:?} in {help}");
        }
    }
}

// ------------------------------------------------------------------ the interim seam is gone

/// Every `.rs` file under `dir`, recursively, as (path relative to `root`, contents).
fn rust_sources(root: &Path, dir: &Path, out: &mut Vec<(PathBuf, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_sources(root, &path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            out.push((path.strip_prefix(root).unwrap().to_path_buf(), text));
        }
    }
}

/// §16.58 item 4 (D12): the interim seam held the two names and digests in pc-cli "until the
/// registry task"; this task replaces it by the registry entries. A SOURCE pin over EVERY `.rs`
/// file under `crates/pc-cli/src/`, walked recursively (so a seam moved into a submodule, e.g. a
/// new `src/ocr/latin_seam.rs`, is scanned too): no file contains either Latin digest, and no
/// file other than `src/models.rs` contains either file name as a quoted string literal. So the
/// Latin branch takes both from `pc_models` and pc-cli holds no second copy that could drift from
/// what `models download` fetches. `src/models.rs` is the one exception, because its
/// `expected_size` is keyed by file name for every model (§16.57 item 10 adds the two arms there;
/// PLAN D4); the exception is that whole file, so a quoted file name elsewhere in `models.rs` is
/// not caught. It does not pin HOW the Latin branch reads them (field reads of the `pc_models`
/// constants or `pc_models::resolve`). It is a pin on literal text: a digest or file name split
/// so that no file holds it whole (e.g. `concat!("PP-OCRv3_mobile_det", ".onnx")`) is not caught
/// (PLAN L7, probe N3). Red if a digest is anywhere in `src/`, or a quoted file name anywhere in
/// `src/` outside `models.rs`.
#[test]
fn pc_cli_src_holds_no_latin_digest_and_no_quoted_latin_file_name_outside_models_rs() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut sources = Vec::new();
    rust_sources(&src, &src, &mut sources);
    // Anti-vacuity: the walk read the file that held the seam and the one exempt file.
    let scanned: BTreeSet<&Path> = sources.iter().map(|(rel, _)| rel.as_path()).collect();
    for expected in ["ocr.rs", "models.rs"] {
        assert!(scanned.contains(Path::new(expected)), "{scanned:?}");
    }
    for (rel, text) in &sources {
        for digest in [DETECTOR_SHA256, RECOGNIZER_SHA256] {
            assert!(
                !text.contains(digest),
                "src/{} holds {digest}",
                rel.display()
            );
        }
        if rel.as_path() == Path::new("models.rs") {
            continue;
        }
        for file in [DETECTOR_FILE, RECOGNIZER_FILE] {
            let quoted = format!("\"{file}\"");
            assert!(
                !text.contains(&quoted),
                "src/{} holds {quoted}",
                rel.display()
            );
        }
    }
}

/// §16.58 item 4: "the message says so in an interim sentence that the registry task deletes".
/// With the entries registered, `models download --include-optional` (which the message names,
/// pinned by `lo6_latin_dispatch.rs`) fetches the two files, so the missing-file refusal no
/// longer tells the user it does not and no longer asks for a placement by hand. The message
/// still names both missing files (positive control, so this cannot pass on some other refusal).
#[cfg(feature = "onnx")]
#[test]
fn the_latin_missing_file_message_no_longer_says_the_command_cannot_fetch_the_files() {
    let cache = tempfile::tempdir().unwrap();
    let message = match pc_cli::ocr::build_factory_for_engine(
        cache.path(),
        pc_core::device::Device::Cpu,
        pc_config::OcrEngine::Latin,
    ) {
        Ok(_) => panic!("expected a run-fatal refusal, got a factory"),
        Err(pc_core::StageError::Model(message)) => message,
        Err(other) => panic!("expected StageError::Model, got {other:?}"),
    };
    let models_path = cache.path().join("models");
    for file in [DETECTOR_FILE, RECOGNIZER_FILE] {
        assert!(
            message.contains(&format!("`{}`", models_path.join(file).display())),
            "{message}"
        );
    }
    for stale in ["not in the download registry", "does not fetch", "by hand"] {
        assert!(!message.contains(stale), "{stale:?} in {message}");
    }
}
