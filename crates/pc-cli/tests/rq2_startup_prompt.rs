//! Startup download prompt (brief `models_startup-prompt_impl_v01`, 2026-12-15), the library half.
//! Maintainer decision, verbatim: "lời nhắc [y/N] trên terminal cho đúng trường hợp cần tải model
//! required nhé" (a `[y/N]` prompt on the terminal, for exactly the case where a required model
//! has to be downloaded). That decision is the source of this behaviour and of the prompt; the
//! wording `Download now? [y/N] ` is this port's, not the form §16.18 item 2 specified. Context:
//! §16.18 item 2 asked for "an interactive, TTY-gated prompt" and "It must never become an implicit
//! download"; item 3 says "Artifact provisioning is only ever an explicit dedicated command, or an
//! interactive TTY-gated prompt — never a side effect of a processing command". Both items are
//! QUALIFIED by §16.61 items 2 and 3(d) (see the QUALIFIED markers there), so they are context
//! here, not the ratified rule these tests enforce.
//!
//! Requirements, each test names its own:
//!   * P1 (brief behaviour 1): nothing pending -- no prompt, no output, no fetch; `confirm` is
//!     never called, whether or not the run is interactive.
//!   * P2 (behaviour 2): pending + interactive: the announcement (names, count, total bytes, ~MB)
//!     and then the prompt `Download now? [y/N] ` go to `notice`; `confirm` is asked exactly once,
//!     with the pending set; a yes fetches through the existing path (only the missing model).
//!   * P3 (behaviour 2 + 4): a no is a run-fatal `StageError::Model` naming the models, the total
//!     bytes and the recovery command; zero fetch calls; nothing written to the models directory.
//!   * P4 (behaviour 3 + 4): pending + NOT interactive: no prompt, `confirm` never called, zero
//!     fetch calls; the error additionally says nothing was downloaded because this is not an
//!     interactive terminal.
//!   * P5 (behaviour 2): the answer parser: `y` / `yes`, ASCII case-insensitive, trimmed, accept;
//!     anything else, the empty line and EOF decline.
//!   * P6: the production selection (real registry, empty cache) offers exactly the five
//!     `Required` models, 931,568,442 bytes, to `confirm`; with a detector override, the other
//!     four, 836,898,686 bytes.
//!   * P7 (fix round 1, review F1): the interactivity gate is a pure function of the two handles
//!     and `CI`; a set `CI` other than `0` / `false` makes a run non-interactive.
//!
//! No test here touches the network: the transport is `MemoryFetcher` (shared by path with the
//! `pc-models` suites). Every expected string and number is a literal fixed here, never read back
//! from the crate. A real terminal cannot be driven from a Rust integration test in this
//! environment; the `IsTerminal` wiring in `ensure_required_models_at_startup` is covered by the
//! binary half (`rq2_startup_prompt_cli.rs`, non-interactive side only) and by a manual
//! `script -qec` run.
//!
//! FROZEN once committed.

#[path = "../../pc-models/tests/common/mod.rs"]
mod common;

use common::{MemoryFetcher, RecordingProgress, FAKE_SPEC, PAYLOAD};
use pc_cli::models::PendingDownload;
use pc_core::StageError;
use pc_models::{ModelSpec, Requirement};
use std::path::Path;

/// `printf 'alpha model bytes\n' | sha256sum`.
const ALPHA: &[u8] = b"alpha model bytes\n";
const ALPHA_SHA256: &str = "d1ce3d1564ace18e04c1a29d31abeb3acc4c584e99b485ac561f4f9c342aca23";
const ALPHA_SPEC: ModelSpec = ModelSpec {
    name: "alpha-model",
    file_name: "alpha.onnx",
    url: "https://example.invalid/alpha.onnx",
    sha256: ALPHA_SHA256,
    requirement: Requirement::Required,
};
const RECOVERY: &str = "panel-ocr models download --cache-dir /somewhere";
const PROMPT: &str = "Download now? [y/N] ";
const NOT_A_TERMINAL: &str = "not an interactive terminal";

/// The two fake specs' byte lengths, as the production size table would pin them.
fn fake_size(spec: &ModelSpec) -> Option<u64> {
    match spec.file_name {
        "alpha.onnx" => Some(18),
        "fake-detector.onnx" => Some(28),
        _ => None,
    }
}

/// What one call observed: the result, the notice text, and every `PendingDownload` `confirm` saw.
struct Observed {
    result: Result<Vec<&'static str>, StageError>,
    notice: String,
    asked: Vec<PendingDownload>,
}

fn run(models: &Path, fetcher: &MemoryFetcher, interactive: bool, answer: bool) -> Observed {
    let mut progress = RecordingProgress::default();
    let mut notice = Vec::new();
    let mut asked = Vec::new();
    let specs: [&'static ModelSpec; 2] = [&ALPHA_SPEC, &FAKE_SPEC];
    let mut confirm = |pending: &PendingDownload| {
        asked.push(pending.clone());
        answer
    };
    let result = pc_cli::models::ensure_models_with_consent(
        &specs,
        models,
        &fake_size,
        interactive,
        &mut confirm,
        fetcher,
        &mut progress,
        &mut notice,
        RECOVERY,
    );
    Observed {
        result,
        notice: String::from_utf8(notice).unwrap(),
        asked,
    }
}

fn model_message(result: Result<Vec<&'static str>, StageError>) -> String {
    match result {
        Err(StageError::Model(message)) => message,
        other => panic!("expected a run-fatal StageError::Model, got {other:?}"),
    }
}

#[test]
// P1. Both models valid, for interactive AND non-interactive: Ok(empty), `confirm` never called,
// zero fetch calls, nothing on `notice` (in particular no prompt). Red if the prompt is shown or
// `confirm` asked when nothing is pending, or if a non-interactive run with everything present is
// refused.
fn nothing_pending_never_asks_never_fetches_and_prints_nothing_interactive_or_not() {
    for interactive in [true, false] {
        let (_root, models) = common::models_dir();
        std::fs::write(models.join("alpha.onnx"), ALPHA).unwrap();
        std::fs::write(models.join("fake-detector.onnx"), PAYLOAD).unwrap();
        let fetcher = MemoryFetcher::offline("the network must not be used");

        let observed = run(&models, &fetcher, interactive, true);

        assert_eq!(
            observed.result.unwrap(),
            Vec::<&str>::new(),
            "{interactive}"
        );
        assert_eq!(observed.asked.len(), 0, "{interactive}");
        assert_eq!(fetcher.calls(), 0, "{interactive}");
        assert_eq!(observed.notice, "", "{interactive}");
    }
}

#[test]
// P2. Interactive, `alpha` present, `fake-detector` missing, the user says yes: `confirm` is
// asked exactly once with exactly the missing model and its 28 bytes; the announcement (count,
// name, "28 bytes in total") and then the prompt are on `notice`, the prompt last before any
// fetch; exactly one fetch, of the missing model's URL; the file is installed; the present one
// is untouched. Red if a yes does not fetch, if the present model is fetched too, if the prompt is
// missing, or if `confirm` is offered the wrong set.
fn an_interactive_yes_fetches_only_the_missing_model_after_announcing_and_prompting() {
    let (_root, models) = common::models_dir();
    std::fs::write(models.join("alpha.onnx"), ALPHA).unwrap();
    let fetcher = MemoryFetcher::new(PAYLOAD);

    let observed = run(&models, &fetcher, true, true);

    assert_eq!(observed.result.unwrap(), vec!["fake-detector"]);
    assert_eq!(observed.asked.len(), 1);
    assert_eq!(observed.asked[0].names, vec!["fake-detector".to_string()]);
    assert_eq!(observed.asked[0].total_bytes, 28);
    assert_eq!(
        fetcher.urls(),
        vec!["https://example.invalid/fake-detector.onnx".to_string()]
    );
    assert_eq!(
        std::fs::read(models.join("fake-detector.onnx")).unwrap(),
        PAYLOAD
    );
    assert_eq!(std::fs::read(models.join("alpha.onnx")).unwrap(), ALPHA);
    let notice = &observed.notice;
    assert!(notice.contains("1 required model(s)"), "{notice}");
    assert!(notice.contains("fake-detector"), "{notice}");
    assert!(notice.contains("28 bytes in total"), "{notice}");
    assert!(!notice.contains("alpha-model"), "{notice}");
    assert!(
        notice.ends_with(PROMPT),
        "the prompt is the last thing written: {notice:?}"
    );
    assert!(
        notice.find("28 bytes in total").unwrap() < notice.find(PROMPT).unwrap(),
        "announcement before prompt: {notice:?}"
    );
}

#[test]
// P3. Interactive, the user says no: zero fetch calls, `confirm` asked once, the prompt was shown,
// and the result is a run-fatal `StageError::Model` naming the missing model, its total bytes, the
// recovery command, and that the download was declined; it must not claim the terminal is
// non-interactive. Nothing new in the models directory. Red if a no still fetches, if the decline
// is swallowed (Ok), or if the message lacks the recovery command.
fn an_interactive_no_fetches_nothing_and_is_a_model_error_naming_the_recovery_command() {
    let (_root, models) = common::models_dir();
    std::fs::write(models.join("alpha.onnx"), ALPHA).unwrap();
    let fetcher = MemoryFetcher::new(PAYLOAD);

    let observed = run(&models, &fetcher, true, false);

    assert_eq!(fetcher.calls(), 0);
    assert_eq!(observed.asked.len(), 1);
    assert!(observed.notice.ends_with(PROMPT), "{:?}", observed.notice);
    let message = model_message(observed.result);
    assert!(message.contains("fake-detector"), "{message}");
    assert!(message.contains("1 required model(s)"), "{message}");
    assert!(message.contains("28 bytes in total"), "{message}");
    assert!(message.contains("declined"), "{message}");
    assert!(message.contains(&format!("run `{RECOVERY}`")), "{message}");
    assert!(!message.contains(NOT_A_TERMINAL), "{message}");
    assert_eq!(common::entries(&models), vec!["alpha.onnx".to_string()]);
}

#[test]
// P4. NOT interactive, one model missing, and a `confirm` that WOULD say yes: it is never called,
// zero fetch calls, no prompt on `notice`; the error names the model, the total, the recovery
// command, that nothing was downloaded, and that this is not an interactive terminal. Nothing new
// in the models directory. Red if a non-interactive run is treated as a yes (it would fetch), if it
// prompts anyway, or if the message omits the reason.
fn a_non_interactive_run_never_asks_never_fetches_and_says_it_is_not_a_terminal() {
    let (_root, models) = common::models_dir();
    std::fs::write(models.join("alpha.onnx"), ALPHA).unwrap();
    let fetcher = MemoryFetcher::new(PAYLOAD);

    let observed = run(&models, &fetcher, false, true);

    assert_eq!(observed.asked.len(), 0);
    assert_eq!(fetcher.calls(), 0);
    assert!(!observed.notice.contains("[y/N]"), "{:?}", observed.notice);
    let message = model_message(observed.result);
    assert!(message.contains("fake-detector"), "{message}");
    assert!(message.contains("1 required model(s)"), "{message}");
    assert!(message.contains("28 bytes in total"), "{message}");
    assert!(message.contains("nothing was downloaded"), "{message}");
    assert!(message.contains(NOT_A_TERMINAL), "{message}");
    assert!(message.contains(&format!("run `{RECOVERY}`")), "{message}");
    assert_eq!(common::entries(&models), vec!["alpha.onnx".to_string()]);
}

#[test]
// P5, accepting answers: `y` and `yes` in any ASCII case, surrounded by whitespace or followed by
// a line ending. Red if the parser is case-sensitive, does not trim, or accepts only one form.
fn the_answer_parser_accepts_y_and_yes_in_any_case_trimmed() {
    for line in [
        "y", "Y", "yes", "YES", "Yes", " y ", "y \n", "yes\r\n", "\tY\n",
    ] {
        assert!(
            pc_cli::models::confirmation_accepts(Some(line)),
            "{line:?} must accept"
        );
    }
}

#[test]
// P5, declining answers: EOF (`None`), the empty line, `n`, `no`, and near-misses that are not
// `y` / `yes` (`yeah`, `ye`, `yy`, `y y`, `ok`, `1`, `true`). Red if the parser accepts anything that is
// not exactly `y` / `yes` after trimming (e.g. a prefix match, or "anything but n").
fn the_answer_parser_declines_eof_empty_no_and_near_misses() {
    assert!(
        !pc_cli::models::confirmation_accepts(None),
        "EOF must decline"
    );
    for line in [
        "", "\n", "  \n", "n", "N", "no", "NO", "yeah", "ye", "yy", "y y", "ok", "1", "true",
    ] {
        assert!(
            !pc_cli::models::confirmation_accepts(Some(line)),
            "{line:?} must decline"
        );
    }
}

#[test]
// P6 through the production selection and the REAL registry, empty cache, interactive, the user
// says no: `confirm` is offered exactly the five `Required` names (as a set -- a swap is caught)
// and 931,568,442 bytes (94,669,756 + 343,454,249 + 117,480,262 + 207,482,644 + 168,481,531, by
// hand); zero fetch calls; the error names the plain `panel-ocr models download`. Red if an
// `Optional` model is offered, the router is missing, or a decline still fetches.
fn the_production_selection_offers_exactly_the_five_required_models_and_fetches_nothing_on_no() {
    let cache = tempfile::tempdir().unwrap();
    let fetcher = MemoryFetcher::offline("the network must not be used");
    let mut progress = RecordingProgress::default();
    let mut notice = Vec::new();
    let mut asked: Vec<PendingDownload> = Vec::new();
    let mut confirm = |pending: &PendingDownload| {
        asked.push(pending.clone());
        false
    };

    let result = pc_cli::models::ensure_startup_models_with_consent(
        cache.path(),
        false,
        true,
        &mut confirm,
        &fetcher,
        &mut progress,
        &mut notice,
    );

    assert_eq!(fetcher.calls(), 0);
    assert_eq!(asked.len(), 1);
    let mut names = asked[0].names.clone();
    names.sort();
    assert_eq!(
        names,
        vec![
            "balloon-text-router",
            "comic-text-detector",
            "lama-manga-inpainter",
            "manga-ocr-decoder",
            "manga-ocr-encoder",
        ]
    );
    assert_eq!(asked[0].total_bytes, 931_568_442);
    let notice = String::from_utf8(notice).unwrap();
    assert!(notice.contains("5 required model(s)"), "{notice}");
    assert!(notice.contains("931568442 bytes in total"), "{notice}");
    assert!(notice.contains("~932 MB"), "{notice}");
    let message = model_message(result);
    assert!(message.contains("panel-ocr models download"), "{message}");
    assert!(!message.contains("--include-optional"), "{message}");
}

#[test]
// P6 with a detector override (D5 carried over): the managed detector is not offered; the other
// four are, 836,898,686 bytes (931,568,442 - 94,669,756, by hand). Not interactive, so `confirm`
// is never called and the information is checked in the refusal. Red if the override is ignored
// (the detector and the 931,568,442 total come back) or the non-interactive path asks.
fn with_a_detector_override_the_non_interactive_refusal_names_the_other_four_models() {
    let cache = tempfile::tempdir().unwrap();
    let fetcher = MemoryFetcher::offline("the network must not be used");
    let mut progress = RecordingProgress::default();
    let mut notice = Vec::new();
    let mut calls = 0usize;
    let mut confirm = |_: &PendingDownload| {
        calls += 1;
        true
    };

    let result = pc_cli::models::ensure_startup_models_with_consent(
        cache.path(),
        true,
        false,
        &mut confirm,
        &fetcher,
        &mut progress,
        &mut notice,
    );

    assert_eq!(calls, 0);
    assert_eq!(fetcher.calls(), 0);
    let message = model_message(result);
    for name in [
        "manga-ocr-encoder",
        "manga-ocr-decoder",
        "lama-manga-inpainter",
        "balloon-text-router",
    ] {
        assert!(message.contains(name), "{name} missing from: {message}");
    }
    assert!(!message.contains("comic-text-detector"), "{message}");
    assert!(message.contains("4 required model(s)"), "{message}");
    assert!(message.contains("836898686 bytes in total"), "{message}");
    assert!(message.contains(NOT_A_TERMINAL), "{message}");
}

#[test]
// P7 (fix round 1, review F1: a pty with nobody typing -- `docker run -t`, `ssh -t` -- must not
// hang a CI job): the interactivity decision as a pure function of the two handles and the `CI`
// variable. Both handles terminals and `CI` unset, empty, `0` or `false` (ASCII case-insensitive,
// trimmed) => interactive. Either handle not a terminal => never interactive, whatever `CI` says.
// Red if the gate ignores `CI`, ignores either handle, or treats `CI=0` / `CI=false` as CI.
fn the_prompt_is_interactive_only_with_both_terminals_and_no_ci_variable() {
    use pc_cli::models::prompt_is_interactive;
    let not_ci: [Option<&str>; 7] = [
        None,
        Some(""),
        Some("0"),
        Some("false"),
        Some("FALSE"),
        Some(" 0 "),
        Some(" False\n"),
    ];
    let ci: [Option<&str>; 5] = [
        Some("true"),
        Some("1"),
        Some("yes"),
        Some("x"),
        Some("TRUE"),
    ];
    for value in not_ci {
        assert!(
            prompt_is_interactive(true, true, value),
            "CI={value:?}, both ttys: interactive"
        );
    }
    for value in ci {
        assert!(
            !prompt_is_interactive(true, true, value),
            "CI={value:?} must disable the prompt"
        );
    }
    for value in not_ci.into_iter().chain(ci) {
        assert!(
            !prompt_is_interactive(false, true, value),
            "stdin not a tty, CI={value:?}"
        );
        assert!(
            !prompt_is_interactive(true, false, value),
            "stderr not a tty, CI={value:?}"
        );
        assert!(
            !prompt_is_interactive(false, false, value),
            "no tty, CI={value:?}"
        );
    }
}
