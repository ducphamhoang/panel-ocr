//! CLI-owned model-path resolution and download presentation (spec §6 and §8.3).

use crate::args::DetectorSpec;
use crate::paths::Shell;
use anyhow::Result;
use pc_core::StageError;
use std::path::{Path, PathBuf};

/// The current registry API carries the digest but not the published byte length.
/// Keep the size check local to the CLI until the registry exposes that metadata.
pub fn expected_size(spec: &pc_models::ModelSpec) -> Option<u64> {
    match spec.file_name {
        "comictextdetector.pt.onnx" => Some(94_669_756),
        "encoder_model.onnx" => Some(343_454_249),
        "decoder_model.onnx" => Some(117_480_262),
        // spec §16.38 item 1(a), re-verified for that entry against Hugging Face's
        // `X-Linked-Size` header on the pinned revision URL.
        "lama-manga.onnx" => Some(207_482_644),
        // spec §16.57 item 10: measured on the two Latin OCR files; §16.58 item 5 records the
        // same sizes from Hugging Face's response headers at the pinned commit.
        "PP-OCRv3_mobile_det.onnx" => Some(2_467_348),
        "latin_PP-OCRv5_mobile_rec.onnx" => Some(8_069_654),
        // spec §16.59 (pending ratification), maintainer decision 1: the balloon router's
        // `detector.onnx` at the pinned upstream commit (Hugging Face `x-linked-size`).
        "comic-text-and-bubble-detector.onnx" => Some(168_481_531),
        _ => None,
    }
}

/// One `models verify` output row. Pure, so the shape of every status line is assertable
/// without running the subcommand (spec §13.1, §16.38 item 19(d)).
pub fn verify_row(name: &str, verification: &pc_models::Verification) -> String {
    let path = verification.path.display();
    let label = verification.status.label();
    match &verification.status {
        pc_models::VerifyStatus::SizeMismatch { actual, expected } => {
            format!("{name}\t{label}\t{path}\tactual={actual}\texpected={expected}")
        }
        pc_models::VerifyStatus::HashMismatch { actual, expected } => {
            format!("{name}\t{label}\t{path}\tactual={actual}\texpected={expected}")
        }
        pc_models::VerifyStatus::Error(message) => {
            format!("{name}\t{label}\t{path}\t{message}")
        }
        pc_models::VerifyStatus::Ok
        | pc_models::VerifyStatus::Missing
        | pc_models::VerifyStatus::NotInstalled => format!("{name}\t{label}\t{path}"),
    }
}

/// The line `models download` prints for an optional model it deliberately did not fetch
/// (spec §16.38 item 19(c) — a skip is announced, never silent).
pub fn skipped_optional_notice(spec: &pc_models::ModelSpec) -> String {
    format!(
        "{}\tSKIPPED (optional)\trun `panel-ocr models download --include-optional` to fetch it",
        spec.name
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expected_size_matches_the_recorded_detector_signature_and_ocr_pins() {
        // A third, previously unbound literal copy of these byte counts (found during the
        // P7/P8 post-implementation review) — nothing compared them to the recorded
        // signature (detector) or the pc-testkit pins (OCR), so a typo here would only
        // surface as a spurious "size mismatch" on an otherwise-correct file, since the
        // sha256 check that follows in `resolve_managed_model`/`resolve_detector_model`
        // would still catch a genuinely wrong artifact.
        let detector_signature = pc_testkit::model_signature::comic_text_detector_signature();
        assert_eq!(
            expected_size(&pc_models::COMIC_TEXT_DETECTOR),
            Some(detector_signature.size_bytes)
        );

        assert_eq!(
            expected_size(&pc_models::MANGA_OCR_ENCODER),
            Some(pc_testkit::ocr_model_signature::MANGA_OCR_ENCODER.size_bytes)
        );
        assert_eq!(
            expected_size(&pc_models::MANGA_OCR_DECODER),
            Some(pc_testkit::ocr_model_signature::MANGA_OCR_DECODER.size_bytes)
        );
    }
}

/// Resolve the managed model cache using the app-level cache precedence.
pub fn resolve_managed_models_dir(cli_override: Option<&Path>) -> Result<PathBuf> {
    let config = crate::setup::load_app_config()?;
    let cache_dir = crate::paths::resolve_cache_root(cli_override, &config);
    Ok(crate::paths::models_dir(&cache_dir))
}

/// Resolve the model only for an ONNX detector.
///
/// Explicit paths are existence-checked but deliberately not digest-checked. The managed
/// path is resolved from the cache and verified, but never acquired here: provisioning belongs
/// to the explicit `models download` subcommand and, since 2026-12-14, to the startup check
/// `clean` / `ocr` run first ([`ensure_required_models_at_startup`]), never to this resolver.
pub fn resolve_detector_model(
    detector: &DetectorSpec,
    cli_override: Option<&Path>,
    profile_override: Option<&Path>,
    cache_root: &Path,
) -> Result<Option<PathBuf>, StageError> {
    if !matches!(detector, DetectorSpec::Onnx) {
        return Ok(None);
    }

    #[cfg(not(feature = "onnx"))]
    {
        let _ = (cli_override, profile_override, cache_root);
        Ok(None)
    }

    #[cfg(feature = "onnx")]
    {
        let models_dir = crate::paths::models_dir(cache_root);
        if let Some(override_path) = cli_override.or(profile_override) {
            let source = if cli_override.is_some() {
                "--model-path"
            } else {
                "profile [text_detector].model_path"
            };
            let resolution = pc_models::resolve(
                &pc_models::COMIC_TEXT_DETECTOR,
                &models_dir,
                Some(override_path),
            )
            .map_err(|error| match error {
                pc_models::ModelError::OverrideMissing { path } => StageError::Model(format!(
                    "model path `{}` supplied by {source} does not exist",
                    path.display()
                )),
                other => other.into(),
            })?;
            return Ok(Some(resolution.path().to_path_buf()));
        }

        let resolution = pc_models::resolve(&pc_models::COMIC_TEXT_DETECTOR, &models_dir, None)?;
        match resolution {
            pc_models::Resolution::Missing(path) => Err(StageError::Model(format!(
                "managed model is missing at `{}`; run `{}`",
                path.display(),
                models_download_command(Some(cache_root))
            ))),
            pc_models::Resolution::Cached(path) => {
                match pc_models::verify_sha256(&path, pc_models::COMIC_TEXT_DETECTOR.sha256) {
                    Ok(()) => Ok(Some(path)),
                    Err(pc_models::ModelError::HashMismatch {
                        path,
                        expected,
                        actual,
                    }) => Err(StageError::Model(format!(
                        "managed model sha256 mismatch for `{}`: expected {expected}, actual {actual}; run `{}`",
                        path.display(),
                        models_download_command(Some(cache_root))
                    ))),
                    Err(error) => Err(error.into()),
                }
            }
            pc_models::Resolution::Override(_) => {
                unreachable!("managed model resolution never supplies an override")
            }
        }
    }
}

/// The `--cache-dir <quoted>` suffix a recovery command needs, or `None` when the bare
/// command is already followable (no resolved root, or the default one).
///
/// Shared by [`models_download_command`] and [`models_download_optional_command`] so the
/// two cannot drift on quoting — which is what the hostile-path test in `x1_args.rs`
/// exists to police for the first of them.
fn cache_dir_suffix(resolved_cache_root: Option<&Path>) -> Option<String> {
    let cache_root = resolved_cache_root?;
    let config = crate::setup::load_app_config().unwrap_or_default();
    let default_cache_root = crate::paths::resolve_cache_root(None, &config);
    (cache_root != default_cache_root)
        .then(|| format!(" --cache-dir {}", Shell::HOST.quote(cache_root)))
}

#[doc(hidden)]
/// Build the recovery command for the managed model cache.
///
/// The optional path is the resolved cache root used by the failing operation, not
/// merely a CLI override. `None` preserves the bare command for callers without a
/// resolved root.
///
/// No longer `#[cfg(feature = "onnx")]` (2026-12-14): the balloon router's refusals in
/// `crate::router`, compiled in every build, name it since the router became
/// `Requirement::Required`.
pub fn models_download_command(resolved_cache_root: Option<&Path>) -> String {
    format!(
        "panel-ocr models download{}",
        cache_dir_suffix(resolved_cache_root).unwrap_or_default()
    )
}

#[doc(hidden)]
/// Build the recovery command for an **optional** managed model.
///
/// **Its production callers are the Latin OCR branch, `crate::ocr::build_latin_factory`
/// (`onnx` builds only), whose missing-file refusal names it as §16.57 item 4 requires; its
/// sha256-mismatch refusal names it too (LO-6 PLAN D5, a plan choice, not item 4).** The balloon
/// router's startup seam (`crate::router`) named it while the router was `Optional` (§16.59,
/// pending ratification); since the router became `Requirement::Required` (2026-12-14) it names
/// [`models_download_command`] instead, as the inpainter did on its promotion. The two
/// Latin files are the registry's `Optional` entries (`pc_models::LATIN_OCR_DETECTOR`,
/// `pc_models::LATIN_OCR_RECOGNIZER`, §16.57 items 4 and 10), so this command fetches them.
/// §16.38 item 19(g) landed it for the LaMa weights, and §16.46 item 11(b) promoted those to
/// `Requirement::Required` — the inpainter refusal names the plain `models download` instead.
/// `x1_args.rs` pins its output.
///
/// A separate function rather than a parameter on [`models_download_command`], because
/// that one's exact output is pinned by frozen tests and by `ModelError::Unavailable`'s
/// message, and because a required model's refusal must never suggest a flag that fetches
/// models (the two Latin files, about 10.5 MB; once the 207 MB LaMa weights) the user did not
/// ask for.
///
/// Deliberately **not** `#[cfg(feature = "onnx")]` (nor, since 2026-12-14, is its sibling),
/// although its one caller (the Latin branch) exists only in `onnx` builds: gating it would put
/// its tests in the tier cookbook rule 6 records as the one that is easy to leave unexecuted.
pub fn models_download_optional_command(resolved_cache_root: Option<&Path>) -> String {
    format!(
        "panel-ocr models download --include-optional{}",
        cache_dir_suffix(resolved_cache_root).unwrap_or_default()
    )
}

/// The environment variable that turns the startup model check off (brief
/// `router-required-autodownload_v01`; an addition of the implementation, kept and made public
/// interface by the Orchestrator in fix round 1). It skips the check only when its value is `1` or
/// `true`, compared ASCII case-insensitively ([`skip_model_check_requested`]); any other value --
/// `0`, `false`, empty, anything else -- leaves the check on. When it skips, an ONNX `clean` /
/// `ocr` does not run [`ensure_required_models_at_startup`] at all -- no verification, no download
/// -- and every model is resolved as it was before the check existed: lazily, where a run actually
/// reads it, refusing with `panel-ocr models download` when it is absent. That keeps the runs that
/// read no model usable without a network (a `--skip-text-detection` resume, a page the detect
/// store already holds), and it is how the test suites, which must never reach the network,
/// exercise those runs.
pub const SKIP_MODEL_CHECK_ENV: &str = "PANEL_OCR_SKIP_MODEL_CHECK";

/// Verify every model in `specs` and fetch only those that are absent or fail verification
/// (brief `router-required-autodownload_v01` step 2; maintainer: "mỗi lần mở app, app kiểm tra
/// model, nếu chưa có thì tải").
///
/// 1. Each spec is checked with [`pc_models::verify`] (size when `expected_size` pins one, then
///    sha256); network-free.
/// 2. Nothing pending: returns `Ok(vec![])` having written nothing to `notice` and called
///    `fetcher` zero times; a valid file is never opened for writing.
/// 3. Otherwise one line is written to `notice` naming the pending models and their total size,
///    then each is fetched in `specs` order through [`pc_models::ensure_available`] with `fetcher`
///    and `progress`, without asking. (Since 2026-12-15 the startup check of `clean` / `ocr` asks
///    first, through [`ensure_models_with_consent`]; this unattended form is no longer on that
///    path.)
/// 4. The first failure stops the check (as `models download` does) and is returned as a
///    run-fatal [`StageError::Model`] naming the model, the reason and `recovery_command`. Nothing
///    wrong is published: `pc_models::install` verifies the digest before its atomic rename.
///
/// Returns the names fetched, in order.
pub fn ensure_models<'a>(
    specs: &[&'a pc_models::ModelSpec],
    models_dir: &Path,
    expected_size: &dyn Fn(&pc_models::ModelSpec) -> Option<u64>,
    fetcher: &dyn pc_models::ModelFetcher,
    progress: &mut dyn pc_models::ProgressSink,
    notice: &mut dyn std::io::Write,
    recovery_command: &str,
) -> Result<Vec<&'a str>, StageError> {
    let pending = pending_specs(specs, models_dir, expected_size);
    if pending.is_empty() {
        return Ok(Vec::new());
    }

    let total: u64 = pending.iter().filter_map(|spec| expected_size(spec)).sum();
    let names: Vec<&str> = pending.iter().map(|spec| spec.name).collect();
    // A notice that cannot be written (closed stderr) is not a reason to refuse the run.
    let _ = writeln!(
        notice,
        "panel-ocr: downloading {} required model(s) that are missing or fail verification, \
         {total} bytes in total (~{} MB), into `{}`: {}",
        pending.len(),
        (total + 500_000) / 1_000_000,
        models_dir.display(),
        names.join(", ")
    );

    fetch_pending(pending, models_dir, fetcher, progress, recovery_command)
}

/// The models a startup check would download, as offered to the `confirm` callback of
/// [`ensure_models_with_consent`]: their names in check order, the sum of their pinned sizes, and
/// the directory they would go into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingDownload {
    pub names: Vec<String>,
    pub total_bytes: u64,
    pub models_dir: PathBuf,
}

impl PendingDownload {
    /// `"<n> required model(s) are missing or fail verification (<names>), <total> bytes in total
    /// (~<mb> MB)"`, shared by the announcement and both refusals so they cannot drift.
    fn summary(&self) -> String {
        format!(
            "{} required model(s) are missing or fail verification ({}), {} bytes in total \
             (~{} MB)",
            self.names.len(),
            self.names.join(", "),
            self.total_bytes,
            (self.total_bytes + 500_000) / 1_000_000
        )
    }
}

/// The question the startup check asks on an interactive terminal (maintainer 2026-12-15: "lời
/// nhắc [y/N] trên terminal cho đúng trường hợp cần tải model required nhé"). The wording is this
/// port's; §16.18 item 2 asked for a TTY-gated `[y/N]` prompt of another form, and items 2 and 3
/// are QUALIFIED by §16.61 items 2 and 3(d). Written after the announcement, without a line
/// ending.
pub const DOWNLOAD_PROMPT: &str = "Download now? [y/N] ";

/// Whether one answer line to [`DOWNLOAD_PROMPT`] is a yes: `y` or `yes`, ASCII case-insensitive,
/// after trimming whitespace (including the line ending). `None` is end of input. Everything else
/// -- EOF, the empty line, `n`, `no`, `yeah` -- is a no, so the default is never a download.
pub fn confirmation_accepts(line: Option<&str>) -> bool {
    line.map(str::trim).is_some_and(|answer| {
        answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes")
    })
}

/// The startup check's consent-gated variant of [`ensure_models`] (brief
/// `models_startup-prompt_impl_v01`, 2026-12-15; in the spirit of §16.18 items 2 and 3 --
/// provisioning from a processing command only through an interactive, TTY-gated prompt -- which
/// are QUALIFIED by §16.61 items 2 and 3(d)).
///
/// 1. Each spec is verified as in [`ensure_models`] (network-free).
/// 2. Nothing pending: `Ok(vec![])`; nothing written to `notice`, `confirm` and `fetcher` never
///    called.
/// 3. Pending and `interactive`: the announcement (count, names, total bytes, ~MB, directory) and
///    then [`DOWNLOAD_PROMPT`] go to `notice`; `confirm` is called once with the
///    [`PendingDownload`]. A yes fetches every pending model through
///    [`pc_models::ensure_available`] exactly as [`ensure_models`] does (same errors). A no is a
///    run-fatal [`StageError::Model`] saying the download was declined.
/// 4. Pending and not `interactive`: no prompt, `confirm` and `fetcher` never called; a run-fatal
///    [`StageError::Model`] saying nothing was downloaded because this is not an interactive
///    terminal.
///
/// Both refusals name the pending models, the total bytes and `recovery_command`. Nothing is
/// written to `models_dir` unless the answer was yes.
#[allow(clippy::too_many_arguments)]
pub fn ensure_models_with_consent<'a>(
    specs: &[&'a pc_models::ModelSpec],
    models_dir: &Path,
    expected_size: &dyn Fn(&pc_models::ModelSpec) -> Option<u64>,
    interactive: bool,
    confirm: &mut dyn FnMut(&PendingDownload) -> bool,
    fetcher: &dyn pc_models::ModelFetcher,
    progress: &mut dyn pc_models::ProgressSink,
    notice: &mut dyn std::io::Write,
    recovery_command: &str,
) -> Result<Vec<&'a str>, StageError> {
    let pending = pending_specs(specs, models_dir, expected_size);
    if pending.is_empty() {
        return Ok(Vec::new());
    }
    let download = PendingDownload {
        names: pending.iter().map(|spec| spec.name.to_string()).collect(),
        // A spec with no pinned size adds 0 here, so the announced total is then a lower bound
        // (every `Required` model has a pinned size in `expected_size`).
        total_bytes: pending.iter().filter_map(|spec| expected_size(spec)).sum(),
        models_dir: models_dir.to_path_buf(),
    };

    if !interactive {
        return Err(StageError::Model(format!(
            "{}; nothing was downloaded because this is not an interactive terminal (run from a \
             terminal, panel-ocr asks before downloading them); run `{recovery_command}` to \
             download them",
            download.summary()
        )));
    }

    // A notice that cannot be written (closed stderr) is not a reason to refuse the run; the
    // answer still decides.
    let _ = write!(
        notice,
        "panel-ocr: {}, to be downloaded into `{}`.\n{DOWNLOAD_PROMPT}",
        download.summary(),
        models_dir.display()
    );
    let _ = notice.flush();
    if !confirm(&download) {
        return Err(StageError::Model(format!(
            "{}; the download was declined and nothing was downloaded; run `{recovery_command}` \
             to download them",
            download.summary()
        )));
    }

    fetch_pending(pending, models_dir, fetcher, progress, recovery_command)
}

/// The specs among `specs` that are absent or fail [`pc_models::verify`], in order.
fn pending_specs<'a>(
    specs: &[&'a pc_models::ModelSpec],
    models_dir: &Path,
    expected_size: &dyn Fn(&pc_models::ModelSpec) -> Option<u64>,
) -> Vec<&'a pc_models::ModelSpec> {
    specs
        .iter()
        .copied()
        .filter(|spec| {
            pc_models::verify(spec, models_dir, expected_size(spec)).status
                != pc_models::VerifyStatus::Ok
        })
        .collect()
}

/// Fetch `pending` in order through [`pc_models::ensure_available`]; the first failure stops and
/// is a run-fatal [`StageError::Model`] naming `recovery_command`. Shared by [`ensure_models`] and
/// [`ensure_models_with_consent`] so the two fetch paths cannot drift.
fn fetch_pending<'a>(
    pending: Vec<&'a pc_models::ModelSpec>,
    models_dir: &Path,
    fetcher: &dyn pc_models::ModelFetcher,
    progress: &mut dyn pc_models::ProgressSink,
    recovery_command: &str,
) -> Result<Vec<&'a str>, StageError> {
    let mut fetched = Vec::with_capacity(pending.len());
    for spec in pending {
        pc_models::ensure_available(spec, models_dir, None, fetcher, progress).map_err(
            |error| {
                StageError::Model(match error {
                    pc_models::ModelError::Unavailable {
                        name,
                        url,
                        dest,
                        reason,
                    } => format!(
                        "required model `{name}` could not be downloaded from {url} to `{}`: \
                     {reason}; run `{recovery_command}`",
                        dest.display()
                    ),
                    other => format!(
                        "required model `{}` could not be installed: {other}; run \
                     `{recovery_command}`",
                        spec.name
                    ),
                })
            },
        )?;
        fetched.push(spec.name);
    }
    Ok(fetched)
}

/// The registry's `Required` models a startup check covers: `pc_models::selected(false)`, minus the
/// managed detector when `detector_overridden` (fix round 1, review D5).
fn startup_specs(detector_overridden: bool) -> Vec<&'static pc_models::ModelSpec> {
    pc_models::selected(false)
        .into_iter()
        .filter(|spec| !(detector_overridden && spec.name == pc_models::COMIC_TEXT_DETECTOR.name))
        .collect()
}

/// [`ensure_models_with_consent`] over the startup set ([`ensure_startup_models`]'s selection: the
/// `Required` models, the managed detector left out when `detector_overridden`), in the managed
/// models directory of `cache_root`, with [`expected_size`] and [`models_download_command`].
/// This is what [`ensure_required_models_at_startup`] runs.
#[allow(clippy::too_many_arguments)]
pub fn ensure_startup_models_with_consent(
    cache_root: &Path,
    detector_overridden: bool,
    interactive: bool,
    confirm: &mut dyn FnMut(&PendingDownload) -> bool,
    fetcher: &dyn pc_models::ModelFetcher,
    progress: &mut dyn pc_models::ProgressSink,
    notice: &mut dyn std::io::Write,
) -> Result<Vec<&'static str>, StageError> {
    ensure_models_with_consent(
        &startup_specs(detector_overridden),
        &crate::paths::models_dir(cache_root),
        &expected_size,
        interactive,
        confirm,
        fetcher,
        progress,
        notice,
        &models_download_command(Some(cache_root)),
    )
}

/// The environment variable that marks a CI job (`CI=true` on GitHub Actions, GitLab CI and
/// others); see [`prompt_is_interactive`].
pub const CI_ENV: &str = "CI";

/// Whether the startup check may ask: stdin AND stderr are both terminals (the prompt goes to
/// stderr, the answer comes from stdin) AND `ci` -- the value of [`CI_ENV`] -- does not mark a CI
/// job. `ci` marks one when it is set, non-empty after trimming, and not `0` / `false` (ASCII
/// case-insensitive). The `CI` half exists because a pseudo-terminal with nobody typing
/// (`docker run -t` without `-i`, `ssh -t`, `script`) passes both terminal checks and would
/// otherwise block on the answer until the job times out (fix round 1, review F1).
pub fn prompt_is_interactive(stdin_tty: bool, stderr_tty: bool, ci: Option<&str>) -> bool {
    let in_ci = ci.map(str::trim).is_some_and(|value| {
        !value.is_empty() && value != "0" && !value.eq_ignore_ascii_case("false")
    });
    stdin_tty && stderr_tty && !in_ci
}

/// [`prompt_is_interactive`] over this process's real stdin, stderr and [`CI_ENV`].
pub fn startup_prompt_is_interactive() -> bool {
    use std::io::IsTerminal;
    // A non-UTF-8 value is still a set, non-empty `CI`: lossy conversion keeps it marking CI.
    let ci = std::env::var_os(CI_ENV).map(|value| value.to_string_lossy().into_owned());
    prompt_is_interactive(
        std::io::stdin().is_terminal(),
        std::io::stderr().is_terminal(),
        ci.as_deref(),
    )
}

/// The production `confirm` of [`ensure_required_models_at_startup`]: reads one line from stdin
/// and judges it with [`confirmation_accepts`]. End of input or a read error is a no.
fn read_confirmation_from_stdin(_: &PendingDownload) -> bool {
    use std::io::BufRead;
    let mut line = String::new();
    match std::io::stdin().lock().read_line(&mut line) {
        Ok(0) | Err(_) => {
            // Ctrl-D leaves the cursor after the prompt; end the line before the refusal.
            eprintln!();
            false
        }
        Ok(_) => confirmation_accepts(Some(&line)),
    }
}

/// [`ensure_models`] over the registry's `Required` models (`pc_models::selected(false)`, the set
/// a plain `models download` fetches), in the managed models directory of `cache_root`, with
/// [`expected_size`] and [`models_download_command`] as the recovery command. Exactly
/// [`ensure_startup_models`] with no detector override.
///
/// Since 2026-12-15 no processing command calls this or [`ensure_startup_models`]: both fetch
/// without asking, and the startup check runs [`ensure_startup_models_with_consent`] instead.
pub fn ensure_required_models(
    cache_root: &Path,
    fetcher: &dyn pc_models::ModelFetcher,
    progress: &mut dyn pc_models::ProgressSink,
    notice: &mut dyn std::io::Write,
) -> Result<Vec<&'static str>, StageError> {
    ensure_startup_models(cache_root, false, fetcher, progress, notice)
}

/// [`ensure_required_models`] with the startup selection (the unattended form; the startup check
/// itself runs [`ensure_startup_models_with_consent`] since 2026-12-15): when
/// `detector_overridden` (the run reads its detector from `--model-path` or the profile's
/// `[text_detector] model_path`), the
/// managed `pc_models::COMIC_TEXT_DETECTOR` is left out of the checked set -- the run never reads
/// it, so it is neither required nor downloaded (fix round 1, review D5). The other `Required`
/// models are checked as usual.
pub fn ensure_startup_models(
    cache_root: &Path,
    detector_overridden: bool,
    fetcher: &dyn pc_models::ModelFetcher,
    progress: &mut dyn pc_models::ProgressSink,
    notice: &mut dyn std::io::Write,
) -> Result<Vec<&'static str>, StageError> {
    ensure_models(
        &startup_specs(detector_overridden),
        &crate::paths::models_dir(cache_root),
        &expected_size,
        fetcher,
        progress,
        notice,
        &models_download_command(Some(cache_root)),
    )
}

/// Whether a `clean` / `ocr` run starts with [`ensure_required_models_at_startup`]: only on the
/// ONNX path, i.e. `--detector onnx` (the default) in a build with the `onnx` feature, and only
/// when [`SKIP_MODEL_CHECK_ENV`] does not request a skip ([`skip_model_check_requested`]). `mock`
/// and `replay:` read no model; a build without `onnx` cannot run the ONNX path at all and refuses
/// with `detector::ONNX_UNAVAILABLE`, so downloading first would only waste ~932 MB.
pub fn startup_check_applies(detector: &DetectorSpec) -> bool {
    cfg!(feature = "onnx")
        && matches!(detector, DetectorSpec::Onnx)
        && !skip_model_check_requested(std::env::var_os(SKIP_MODEL_CHECK_ENV).as_deref())
}

/// Whether a value of [`SKIP_MODEL_CHECK_ENV`] asks to skip the startup check: only `1` or `true`,
/// ASCII case-insensitive. Unset, `0`, `false`, empty, non-UTF-8 or any other value: no.
pub fn skip_model_check_requested(value: Option<&std::ffi::OsStr>) -> bool {
    value
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|value| value == "1" || value.eq_ignore_ascii_case("true"))
}

/// The startup check as `run_clean` / `run_ocr` call it on an ONNX run.
///
/// First the device policy (`[general] device`, `pc_core::device::resolve`), refused exactly as
/// the detector's session seam refuses it (`StageError::Model(refusal.message())`): §16.36 item 6
/// orders the device refusal before any model resolution, and a run that cannot use its device
/// must not download ~932 MB first. Then, when a detector override is in effect
/// (`cli_override` = `--model-path`, `profile_override` = the profile's `[text_detector]
/// model_path`), the override is validated by [`resolve_detector_model`] -- the same check and the
/// same "model path `<p>` supplied by <source> does not exist" refusal the detector's session seam
/// gives -- so a typo is reported before any download (fix round 1, review D5). Then
/// [`ensure_startup_models_with_consent`] (leaving the managed detector out when overridden) with
/// [`startup_prompt_is_interactive`], the stdin answer reader, the production
/// [`pc_models::ReqwestFetcher`] (the transport `models download` uses), [`progress_sink`] and
/// stderr: since 2026-12-15 a missing model is downloaded only after a yes on an interactive
/// terminal; off a terminal, or on a no, the run is refused naming `models download`.
pub fn ensure_required_models_at_startup(
    cache_root: &Path,
    device: pc_core::device::Device,
    cli_override: Option<&Path>,
    profile_override: Option<&Path>,
) -> Result<(), StageError> {
    pc_core::device::resolve(device, pc_core::device::DeviceSupport::compiled())
        .map_err(|refusal| StageError::Model(refusal.message()))?;
    let detector_overridden = cli_override.is_some() || profile_override.is_some();
    if detector_overridden {
        resolve_detector_model(
            &DetectorSpec::Onnx,
            cli_override,
            profile_override,
            cache_root,
        )?;
    }
    let fetcher = pc_models::ReqwestFetcher::new();
    let mut progress = progress_sink();
    ensure_startup_models_with_consent(
        cache_root,
        detector_overridden,
        startup_prompt_is_interactive(),
        &mut read_confirmation_from_stdin,
        &fetcher,
        progress.as_mut(),
        &mut std::io::stderr(),
    )
    .map(|_| ())
}

pub fn progress_sink() -> Box<dyn pc_models::ProgressSink> {
    use std::io::{self, IsTerminal};

    if io::stderr().is_terminal() {
        Box::new(IndicatifProgress::default())
    } else {
        Box::new(pc_models::NoProgress)
    }
}

#[derive(Default)]
struct IndicatifProgress {
    bar: Option<indicatif::ProgressBar>,
}

impl pc_models::ProgressSink for IndicatifProgress {
    fn start(&mut self, total: Option<u64>) {
        let bar = total
            .map(indicatif::ProgressBar::new)
            .unwrap_or_else(indicatif::ProgressBar::new_spinner);
        bar.set_message("downloading ONNX model");
        self.bar = Some(bar);
    }

    fn advance(&mut self, bytes: u64) {
        if let Some(bar) = &self.bar {
            bar.inc(bytes);
        }
    }

    fn finish(&mut self) {
        if let Some(bar) = self.bar.take() {
            bar.finish_with_message("ONNX model ready");
        }
    }
}
