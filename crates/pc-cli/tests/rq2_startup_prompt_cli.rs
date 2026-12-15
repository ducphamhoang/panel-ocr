//! Startup download prompt (brief `models_startup-prompt_impl_v01`, 2026-12-15), the binary half
//! (cookbook rule 12: the risk is the wiring in `run_clean` / `run_ocr` and the production
//! `IsTerminal` gate, so these run the real `panel-ocr`). Maintainer, verbatim: "lời nhắc [y/N]
//! trên terminal cho đúng trường hợp cần tải model required nhé" -- the source of this behaviour
//! and of the prompt; the wording `Download now? [y/N]` is this port's, not §16.18 item 2's.
//! §16.18 item 3 says provisioning is "never a side effect of a processing command" unless through
//! "an interactive TTY-gated prompt"; both §16.18 items 2 and 3 are QUALIFIED by §16.61 items 2
//! and 3(d) (see the QUALIFIED markers there), so they are cited here as context, not as the
//! ratified rule this file enforces.
//!
//! Requirements, each test names its own:
//!   * C1 (brief behaviour 3 + 4): an ONNX `clean` / `ocr` with a missing required model, run off
//!     a terminal (stdin and stderr are pipes here), exits 1 with the refusal -- the five model
//!     names, 931,568,442 bytes, "not an interactive terminal", `panel-ocr models download` -- and
//!     opens NO network connection: every proxy variable points at a local listener that counts
//!     accepted connections, and the count must be 0 (§16.18 item 3: "no test-reachable code path
//!     may perform network I/O", QUALIFIED by §16.61 item 3(d)). It shows no `[y/N]` prompt and
//!     writes nothing.
//!   * C2 (behaviour 3): a `yes` piped on stdin is never read: with no terminal the run is
//!     non-interactive, so stdin is not read; same refusal, zero connections.
//!
//! Every spawn removes `CI` (GitHub Actions sets `CI=true`; since fix round 1, review F1, a set
//! `CI` also makes a run non-interactive), so these results do not depend on where they run.
//!
//! The listener accepts and immediately drops every connection, so a regression that does
//! connect fails fast (the transport sees a closed connection) instead of hanging the test.
//!
//! A real terminal cannot be driven from a Rust integration test here (no pty crate in the
//! workspace; `Command` gives pipes or null), so the interactive yes/no branch is covered by the
//! library half (`rq2_startup_prompt.rs`) and by a manual `script -qec` run.
//!
//! FROZEN once committed.

#![cfg(feature = "onnx")]

use image::{Rgb, RgbImage};
use std::ffi::OsStr;
use std::io::Write;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const REQUIRED_NAMES: [&str; 5] = [
    "comic-text-detector",
    "manga-ocr-encoder",
    "manga-ocr-decoder",
    "lama-manga-inpainter",
    "balloon-text-router",
];

/// A local TCP listener that counts (then drops) every connection made to it.
struct ProxyTrap {
    url: String,
    accepted: Arc<AtomicUsize>,
}

impl ProxyTrap {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let accepted = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&accepted);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                counter.fetch_add(1, Ordering::SeqCst);
                drop(stream);
            }
        });
        Self { url, accepted }
    }

    fn connections(&self) -> usize {
        // A connection the child made has completed its handshake before the child exited; give
        // the accept thread a moment to count it.
        std::thread::sleep(std::time::Duration::from_millis(200));
        self.accepted.load(Ordering::SeqCst)
    }
}

fn write_page(dir: &Path) -> PathBuf {
    let image = RgbImage::from_pixel(64, 64, Rgb([255, 255, 255]));
    let path = dir.join("page01.png");
    image.save(&path).unwrap();
    path
}

/// The default profile with OCR off (as `rq1_startup_models_cli.rs`).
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

/// Run `panel-ocr <sub> <page> --profile-path <no-ocr> --cache-dir <dir>/cache <extra...>` with
/// every proxy variable at `trap`, the skip switch removed, and `stdin_bytes` piped on stdin.
fn run_trapped(dir: &Path, sub: &str, extra: &[&OsStr], trap: &ProxyTrap, stdin: &[u8]) -> Output {
    let page = write_page(dir);
    let profile = write_no_ocr_profile(dir);
    let cache = dir.join("cache");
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
        command.env(key, &trap.url);
    }
    command
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .env_remove("PANEL_OCR_SKIP_MODEL_CHECK")
        .env_remove("RUST_LOG")
        .env_remove("CI")
        .args([OsStr::new(sub), page.as_os_str()])
        .args([OsStr::new("--profile-path"), profile.as_os_str()])
        .args([OsStr::new("--cache-dir"), cache.as_os_str()])
        .args(extra)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("spawn panel-ocr");
    {
        let mut pipe = child.stdin.take().unwrap();
        // The child may exit without reading; a broken pipe here is not a failure.
        let _ = pipe.write_all(stdin);
    }
    child.wait_with_output().expect("run panel-ocr")
}

/// C1 / C2's shared assertions.
fn assert_refused_off_a_terminal_without_network(dir: &Path, output: &Output, trap: &ProxyTrap) {
    let err = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(output.status.code(), Some(1), "{err}");
    assert_eq!(
        trap.connections(),
        0,
        "no network connection allowed: {err}"
    );
    assert!(err.contains("5 required model(s)"), "{err}");
    for name in REQUIRED_NAMES {
        assert!(err.contains(name), "{name} missing from: {err}");
    }
    assert!(err.contains("931568442 bytes in total"), "{err}");
    assert!(err.contains("not an interactive terminal"), "{err}");
    assert!(err.contains("nothing was downloaded"), "{err}");
    assert!(err.contains("panel-ocr models download"), "{err}");
    assert!(!err.contains("--include-optional"), "{err}");
    assert!(!err.contains("[y/N]"), "no prompt off a terminal: {err}");
    assert!(!models_dir(dir).exists(), "nothing written: {err}");
}

#[test]
// C1 for `clean`: red if a non-interactive run downloads (the trap counts a connection), prompts,
// or is not refused run-fatally with the reason and the recovery command. Nothing exported.
fn an_onnx_clean_off_a_terminal_refuses_the_missing_models_without_any_connection() {
    let dir = tempfile::tempdir().unwrap();
    let trap = ProxyTrap::new();
    let out = dir.path().join("out");
    let output = run_trapped(
        dir.path(),
        "clean",
        &[OsStr::new("--output-dir"), out.as_os_str()],
        &trap,
        b"",
    );
    assert_refused_off_a_terminal_without_network(dir.path(), &output, &trap);
    assert!(!out.exists(), "nothing may be exported");
}

#[test]
// C1 for `ocr` (default csv): same property through `run_ocr`. No report written.
fn an_onnx_ocr_off_a_terminal_refuses_the_missing_models_without_any_connection() {
    let dir = tempfile::tempdir().unwrap();
    let trap = ProxyTrap::new();
    let report = dir.path().join("report.csv");
    let output = run_trapped(
        dir.path(),
        "ocr",
        &[OsStr::new("--output"), report.as_os_str()],
        &trap,
        b"",
    );
    assert_refused_off_a_terminal_without_network(dir.path(), &output, &trap);
    assert!(!report.exists(), "no report may be written");
}

#[test]
// C2: `yes` piped into `clean` and `ocr` is not consent (stdin is not a terminal). Red if the
// production gate treats the run as interactive anyway and reads stdin (it would read the piped
// `yes`, fetch, and the trap would count a connection). Both stdin and stderr are pipes here, so
// this cannot tell a gate on stdin alone from one on stderr alone; it pins only "no terminal at
// all => no read, no fetch".
//
// KNOWN LIMITATION (fix round 1, review F4): no test here guards the stdin half of the gate. A
// gate on stderr alone (mutation M6) passes every test in this file and in `rq2_startup_prompt.rs`,
// because driving stderr as a terminal needs a pty and no pty dev-dependency was added (decided:
// not worth the manifest change). The stdin half was checked by hand instead: under
// `script -qec` (stderr a pty) with stdin a pipe, `panel-ocr clean` refused with "not an
// interactive terminal" and showed no prompt.
fn a_piped_yes_is_never_read_and_nothing_is_downloaded() {
    for (sub, flag) in [("clean", "--output-dir"), ("ocr", "--output")] {
        let dir = tempfile::tempdir().unwrap();
        let trap = ProxyTrap::new();
        let target = dir.path().join("target-out");
        let output = run_trapped(
            dir.path(),
            sub,
            &[OsStr::new(flag), target.as_os_str()],
            &trap,
            b"yes\ny\n",
        );
        assert_refused_off_a_terminal_without_network(dir.path(), &output, &trap);
        assert!(!target.exists(), "{sub}: nothing may be written");
    }
}
