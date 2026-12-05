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
// §16.38 item 19(b)/(d) for the router: `models verify --include-optional` reports it, and an
// absent router reads `NOT INSTALLED (optional)` at its managed path under the LOCAL file name.
// Red if `verify` does not see the entry, if it is `Required` (`MISSING`), or if the managed
// path uses another file name.
fn models_verify_with_the_flag_reports_an_absent_router_as_not_installed() {
    let dir = tempfile::tempdir().unwrap();
    let output = models(dir.path(), &["verify", "--include-optional"]);
    let lines = stdout_lines(&output);
    let row = format!(
        "{ROUTER_NAME}\tNOT INSTALLED (optional)\t{}",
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
// The user-visible `--help` of `--include-optional` (`args.rs` doc comments) said the flag
// fetches/reports "the two Latin OCR model files"; with a third optional model that is
// incomplete. Both helps must now name the balloon router model and its key. Red if either help
// still lists only the Latin files.
fn the_include_optional_help_names_the_balloon_router_model() {
    let dir = tempfile::tempdir().unwrap();
    for sub in ["download", "verify"] {
        let output = panel_ocr(
            dir.path(),
            &[OsStr::new("models"), OsStr::new(sub), OsStr::new("--help")],
        );
        // Whitespace-normalised: clap may wrap the help text at any space.
        let help = String::from_utf8_lossy(&output.stdout)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert!(help.contains("--include-optional"), "{sub}: {help}");
        assert!(help.contains("balloon router"), "{sub}: {help}");
        assert!(help.contains("balloon_router"), "{sub}: {help}");
    }
}
