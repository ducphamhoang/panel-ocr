//! Task T1 (BR-4 / RT-2, the CLI half) -- what the `balloon-text-router` registry entry changes
//! in `pc-cli` (spec §16.59, PENDING ratification; §16.38 item 19(b)-(d)). The `models` tests run
//! the real binary (`CARGO_BIN_EXE_panel-ocr`), because what changes is what `models verify`,
//! `models path` and `--help` PRINT (cookbook rule 12). Hermetic environment as in
//! `lo7_latin_registry_cli.rs`; no network (`verify` and `path` never fetch).
//!
//! Expected values are literals: the registry name and local file name fixed by the T1 brief,
//! the byte count 168,481,531 (maintainer decision 1; Fable ruling section 8 item 2 observed
//! `x-linked-size: 168481531` on the pinned commit URL), and the row formats `x1_args.rs` pins.
//! None is read back from the code under test.
//!
//! FROZEN once committed.
//!
//! **Amended 2026-12-14 (maintainer decision "Router thành required."; brief
//! `router-required-autodownload_v01`):** the router entry is `Requirement::Required`, so
//! `models_verify_with_the_flag_reports_an_absent_router_as_not_installed` (its row read
//! `NOT INSTALLED (optional)`) became false; it is replaced by
//! `a_plain_models_verify_reports_an_absent_router_as_missing` (plain `verify`, row `MISSING`,
//! exit 1); and `the_include_optional_help_names_the_balloon_router_model` (the flag's help listed
//! the router as an optional model it fetches/reports) became false and is replaced by
//! `the_include_optional_help_no_longer_calls_the_router_optional`. No other test in this file
//! changed.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const ROUTER_NAME: &str = "balloon-text-router";
const ROUTER_FILE: &str = "comic-text-and-bubble-detector.onnx";
/// Decision 1: the file's size, 168,481,531 B.
const ROUTER_SIZE: u64 = 168_481_531;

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

fn models_dir(dir: &Path) -> PathBuf {
    dir.join("cache").join("models")
}

#[test]
// R16 (registry): `models verify` checks the router's size before its digest, so the size arm
// must be the measured byte count. Red on a typo or a missing arm (`None`).
fn expected_size_is_the_router_file_byte_count() {
    assert_eq!(
        pc_cli::models::expected_size(&pc_models::BALLOON_TEXT_ROUTER),
        Some(ROUTER_SIZE)
    );
}

#[test]
// §16.38 item 19(b)/(d) for the router, amended 2026-12-14 (the router is `Required`): a PLAIN
// `models verify` reports it, and an absent router reads `MISSING` at its managed path under the
// LOCAL file name, a failing status (exit 1). Red if a plain `verify` does not see the entry, if
// it is `Optional` (no row without the flag, or `NOT INSTALLED (optional)`), or if the managed
// path uses another file name. The exit code alone would not discriminate (the other required
// models are absent too); the row does.
fn a_plain_models_verify_reports_an_absent_router_as_missing() {
    let dir = tempfile::tempdir().unwrap();
    let output = models(dir.path(), &["verify"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    let lines = stdout_lines(&output);
    let row = format!(
        "{ROUTER_NAME}\tMISSING\t{}",
        models_dir(dir.path()).join(ROUTER_FILE).display()
    );
    assert!(
        lines.contains(&row),
        "{row:?} in {lines:#?}\n{}",
        stderr(&output)
    );
}

#[test]
// §16.38 item 19(d): a hand-placed router file is checked by size first, so a 30-byte file is a
// SIZE MISMATCH against 168,481,531 -- the `expected_size` arm reaches `verify`. Red if the arm
// is missing (the row would become a HASH MISMATCH) or holds another count.
fn models_verify_with_the_flag_checks_a_hand_placed_router_file_by_size() {
    let dir = tempfile::tempdir().unwrap();
    let models_path = models_dir(dir.path());
    std::fs::create_dir_all(&models_path).unwrap();
    let path = models_path.join(ROUTER_FILE);
    std::fs::write(&path, b"this is not the router model.\n").unwrap();
    let output = models(dir.path(), &["verify", "--include-optional"]);
    let lines = stdout_lines(&output);
    let row = format!(
        "{ROUTER_NAME}\tSIZE MISMATCH\t{}\tactual=30\texpected={ROUTER_SIZE}",
        path.display()
    );
    assert!(lines.contains(&row), "{row:?} in {lines:#?}");
}

#[test]
// §16.38 item 19(a): `models path` lists every registry entry, so it gains the router row at its
// managed path, `missing` in an empty cache. Red if the entry is not in `ALL` or resolves another
// file.
fn models_path_lists_the_router_at_its_managed_path() {
    let dir = tempfile::tempdir().unwrap();
    let output = models(dir.path(), &["path"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let lines = stdout_lines(&output);
    let row = format!(
        "{ROUTER_NAME}\t{}\tmissing",
        models_dir(dir.path()).join(ROUTER_FILE).display()
    );
    assert!(lines.contains(&row), "{row:?} in {lines:#?}");
}

#[test]
// Amended 2026-12-14 (the router is `Required`). The user-visible `--help` of
// `--include-optional` (`args.rs` doc comments) said the flag also fetches (`download`) / reports
// (`verify`) "the balloon router model ... used only with `balloon_router = \"lenient\"`". With the
// router required, a plain `download` fetches it and a plain `verify` reports it, so that clause
// is false. Phrase-based negative pin on the stale clause (whitespace-normalised: clap may wrap the
// help text at any space), with a positive control that each output is the help of a command that
// has the flag, and that `download`'s own description now lists the router among the required
// models. Red if either help still calls the router optional, or `download` stops naming it.
fn the_include_optional_help_no_longer_calls_the_router_optional() {
    let dir = tempfile::tempdir().unwrap();
    for sub in ["download", "verify"] {
        let output = panel_ocr(
            dir.path(),
            &[OsStr::new("models"), OsStr::new(sub), OsStr::new("--help")],
        );
        let help = String::from_utf8_lossy(&output.stdout)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert!(help.contains("--include-optional"), "{sub}: {help}");
        assert!(
            !help.contains("used only with `balloon_router"),
            "{sub}: {help}"
        );
        if sub == "download" {
            assert!(help.contains("balloon router 168 MB"), "{sub}: {help}");
        }
    }
}
