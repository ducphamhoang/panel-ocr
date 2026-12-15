//! `pc_cli` — the library half of the `panel-ocr` binary (spec §13.1, §16.12 item 1).
//!
//! Split out from `main.rs` so the `clap` surface, the detector-spec grammar, the
//! verbosity mapping and the config discovery are unit-testable without spawning a
//! process. §1 rule 3: no algorithm code lives here.
//!
//! `run_clean` / `run_ocr` / the three management subcommands are implemented here (task
//! X1); their signatures are frozen with the tests.

pub mod args;
pub mod detect_store;
pub mod detector;
pub mod inpainter;
pub mod logging;
pub mod models;
pub mod ocr;
pub mod paths;
pub mod residual_check;
pub mod router;
pub mod setup;
pub mod standalone_inpaint;

pub use args::{
    CacheCommand, CleanArgs, Cli, Command, DetectorSpec, InpaintArgs, ModelsCommand, OcrArgs,
    ProfileCommand, ReportFormatArg, ResidualCheckArgs, ResidualFormat,
};

use anyhow::{anyhow, bail, Context, Result};
use paths::{EnvSource, Platform};
use pc_pipeline::{Checkpointing, ImageOutcome, PipelineCtx, PipelineOptions, EXIT_FATAL, EXIT_OK};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

/// Resolve `$EDITOR` when set, else the platform's fallback, else `None`.
pub fn resolve_editor(platform: Platform, env: &dyn EnvSource) -> Option<std::ffi::OsString> {
    env.var("EDITOR").or_else(|| match platform {
        Platform::Windows => Some(std::ffi::OsString::from("notepad.exe")),
        Platform::Linux | Platform::MacOs => None,
    })
}

/// Dispatch a parsed command line and return the process exit code (§5.5).
///
/// Any `Err` bubbling out of a subcommand is a **fatal** condition: it is reported on
/// stderr and becomes exit code 1. Per-image failures never reach here — they are
/// summarised by `pc_pipeline::BatchSummary` and become exit code 2.
pub fn run(cli: Cli) -> i32 {
    logging::init(cli.verbose, cli.quiet);

    let result = match cli.command {
        Command::Clean(args) => run_clean(args),
        Command::Ocr(args) => run_ocr(args),
        Command::Inpaint(args) => standalone_inpaint::run(args),
        Command::ResidualCheck(args) => residual_check::run(args),
        Command::Profile { command } => run_profile(command),
        Command::Cache { command } => run_cache(command),
        Command::Models { command } => run_models(command),
    };

    match result {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error:#}");
            EXIT_FATAL
        }
    }
}

/// spec §13.1's `clean` (task X1).
///
/// Contract (each clause is a frozen test):
///   1. expand `paths` (`pc_pipeline::expand_inputs`); an empty result is fatal (§5.3);
///   2. load the app config + profile (`setup::load_app_config`/`load_profile`) and
///      build options (`setup::build_clean_options`) — all three already implemented;
///   3. build the detector provider (`detector::build_provider`); ONNX resolves and verifies
///      its model on first detection use, while an `Err` at construction remains fatal and
///      must print [`detector::ONNX_UNAVAILABLE`] verbatim for `--detector onnx`
///      (§16.12 item 2, §16.18);
///   4. create the cache dir (fatal on failure, §5.3) and run
///      `pc_pipeline::run_batch`;
///   5. always print `BatchSummary::render()`; print the analytics tables unless
///      `--hide-analytics`; show an `indicatif` progress bar when stderr is a terminal;
///   6. delete the per-run images dir (`{cache_root}/images`) afterwards unless `--keep-cache`
///      (and never in Memory mode, where there is none). The detect store
///      (`{cache_root}/detect-store`, task SD-2) is not part of it and outlives the run;
///   7. return `summary.exit_code()`.
///
/// Startup model check (maintainer decision 2026-12-14: "mỗi lần mở app, app kiểm tra model, nếu
/// chưa có thì tải"): before step 3, an ONNX run ([`models::startup_check_applies`]) checks the
/// device policy, then a detector override's path (if any), then verifies every `Required` model
/// -- the managed detector excepted when overridden -- and, when some are missing, fetches them
/// only after a yes to a `[y/N]` prompt on an interactive terminal (2026-12-15: "lời nhắc [y/N]
/// trên terminal cho đúng trường hợp cần tải model required nhé")
/// ([`models::ensure_required_models_at_startup`]); a refusal, a no, or a failure is fatal
/// (exit 1).
///
/// §16.59 (pending ratification): with `[text_detector] balloon_router = "lenient"` the balloon
/// router is built once at startup ([`router::build_balloon_router`]; every refusal exit 1
/// before any page) and injected into the pipeline; its rows join the analytics.
pub fn run_clean(args: CleanArgs) -> Result<i32> {
    run_clean_inner(
        args,
        &router::BALLOON_ROUTER_MODEL,
        StartupCheck::Production,
    )
}

/// Whether a `clean` / `ocr` entry point runs the startup model check. Only the production entry
/// points ([`run_clean`], [`run_ocr`]) do: the hidden seams below inject non-registry models (a
/// toy router graph, a mock OCR factory), for which a check of the registry's `Required` files
/// would demand ~932 MB the injected run never reads -- and in-process tests must never reach the
/// network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StartupCheck {
    Production,
    Skipped,
}

/// [`run_clean`] with the router model file injected (T6 fix round, review MC3; §16.59 pending
/// ratification). Not a second production path: `run_clean` is exactly this with
/// [`router::BALLOON_ROUTER_MODEL`] PLUS the startup model check (2026-12-14), which this seam
/// does not run ([`StartupCheck`]). It exists so the onnx tier can drive a full lenient `clean`
/// with a toy graph under its own digest and prove the built router is injected into the pipeline
/// (the production digest pins the real 168 MB file, which CI does not have).
#[doc(hidden)]
pub fn run_clean_with_router_file(
    args: CleanArgs,
    router_file: &router::RouterModelFile,
) -> Result<i32> {
    run_clean_inner(args, router_file, StartupCheck::Skipped)
}

fn run_clean_inner(
    args: CleanArgs,
    router_file: &router::RouterModelFile,
    startup_check: StartupCheck,
) -> Result<i32> {
    let images = pc_pipeline::expand_inputs(&args.paths)?;
    ensure_inputs(&images)?;

    let config = setup::load_app_config()?;
    let profile = setup::load_profile(
        args.profile.as_deref(),
        args.profile_path.as_deref(),
        &config,
    )?;
    ocr::check_clean_ocr_engine(&profile).map_err(|message| anyhow!(message))?;
    let device = profile.general.device;
    let cache_root = paths::resolve_cache_root(args.cache_dir.as_deref(), &config);
    // Startup model check (maintainer 2026-12-14: "mỗi lần mở app, app kiểm tra model, nếu chưa
    // có thì tải"; 2026-12-15: ask `[y/N]` on a terminal first): on the ONNX path, verify every
    // `Required` model and, after a yes on an interactive terminal, fetch the missing ones before
    // anything is built; off a terminal, a no, or a failure is run-fatal (exit 1) naming
    // `models download`.
    if startup_check == StartupCheck::Production && models::startup_check_applies(&args.detector) {
        models::ensure_required_models_at_startup(
            &cache_root,
            device,
            args.model_path.as_deref(),
            profile.text_detector.model_path(),
        )?;
    }
    let provider = detector::build_provider(
        &args.detector,
        args.model_path.as_deref(),
        profile.text_detector.model_path(),
        &cache_root,
        &profile.text_detector,
        device,
    )?;
    let ocr_factory = if profile.preprocessor.ocr_enabled {
        Some(ocr::build_factory_for_engine(
            &cache_root,
            device,
            profile.preprocessor.ocr_engine,
        )?)
    } else {
        None
    };
    // §16.59 (pending ratification), Fable ruling 4: the balloon router is built once, eagerly,
    // before any page, iff the key is `lenient` and the run reaches the routing step (the
    // NORMALISED skip flags do not skip preprocessing); shared by every page of the batch.
    let preprocess_skipped = args.skip_flags().normalized().preprocess;
    if profile.text_detector.balloon_router == pc_config::BalloonRouterMode::Lenient
        && preprocess_skipped
    {
        tracing::warn!("{}", router::PREPROCESS_SKIPPED_ROUTER_WARNING);
    }
    let router = router::build_balloon_router(
        profile.text_detector.balloon_router,
        preprocess_skipped,
        &cache_root,
        device,
        router_file,
    )?;
    let inpainting_enabled = setup::effective_inpainting_enabled(&args, &profile);
    let inpainter = inpainter::build_provider(inpainting_enabled, None, &cache_root, device);
    let mut profile = profile;
    profile.inpainter.inpainting_enabled = inpainting_enabled;
    let options = setup::build_clean_options(&args, profile, images.len(), &cache_root);
    // Shared detect (task SD-2): wrapped AFTER the factory, provider and router are built, so
    // every startup refusal keeps its order; the key config and device come from the FINAL
    // profile, the one `options` carries.
    let model_override = args
        .model_path
        .as_deref()
        .or(options.profile.text_detector.model_path());
    let stored_provider = detect_store::wrap_detector(
        provider.as_ref(),
        detect_store::store_for(
            &args.detector,
            model_override,
            options.checkpointing,
            args.no_cache,
        ),
        &cache_root,
        &options.profile,
    );
    let provider: &dyn pc_pipeline::DetectorProvider = match &stored_provider {
        Some(stored) => stored,
        None => provider.as_ref(),
    };
    let stored_router = detect_store::wrap_router(
        router.as_deref(),
        options.checkpointing,
        args.no_cache,
        &cache_root,
        router_file,
        options.profile.general.device,
    );
    let router: Option<&dyn pc_detect::router::BalloonRouter> = match &stored_router {
        Some(stored) => Some(stored),
        None => router.as_deref(),
    };
    run_pipeline(
        &images,
        options,
        provider,
        ocr_factory.as_deref(),
        inpainter.as_deref(),
        router,
        !args.hide_analytics,
    )
}

/// spec §13.1's `ocr` (task X1). Runs stages 1–2 with `performing_ocr = true` and writes the
/// report — stdout or `--output FILE` — using one eagerly constructed OCR factory.
///
/// `performing_ocr` stops the chain after preprocessing (see
/// `pc_pipeline::process_image`), so the report is the run's only user-facing product: `ocr` has
/// no `--output-dir` and must never write cleaning artifacts. It does persist, like `clean`, the
/// detector's (and, for csv, the router's) model output in the shared detect store under
/// `{cache_root}/detect-store` (tasks SD-2 / SD-3), so a later `clean` or `ocr` of the same page
/// does not detect or classify again; `cache clear` / `cache clear --images` remove it.
///
/// The two formats (task SD-3, shared-detect ruling addendum; ratification pending):
///   * `--format csv` (the default): the 7-column `filename,startx,starty,endx,endy,text,kind`
///     CSV, one row per detected box ([`ocr_csv_report`]). It REQUIRES the balloon router (E-R),
///     built by [`router::build_report_router`] after the OCR factory and the detector provider
///     and before any page; the router only classifies (`ocr` routes nothing). A report sink
///     makes the pipeline skip its preprocess OCR pass and read each box once; a failed read is
///     a row with empty text (E-F).
///   * `--format txt`: unchanged — no router, no sink; rendered from `OcrAnalytic.removed`.
///
/// Long strips (E-S1, task SD-5; ratification pending): `ocr`, in both formats, splits a long
/// strip exactly as `clean` does and detects each segment, so the two commands share one
/// detector entry per segment. Csv rows are shifted back into the original strip's coordinates;
/// nothing is stitched or exported. Where `clean` would not split (the key off, the aspect gate,
/// a one-segment plan), `ocr` detects the strip as one page too.
pub fn run_ocr(args: OcrArgs) -> Result<i32> {
    run_ocr_inner(
        args,
        &ocr::build_factory_for_engine,
        &router::BALLOON_ROUTER_MODEL,
        StartupCheck::Production,
    )
}

/// The OCR factory builder `run_ocr` calls (always [`ocr::build_factory_for_engine`]).
type OcrFactoryBuilder = dyn Fn(
    &Path,
    pc_core::device::Device,
    pc_config::OcrEngine,
) -> Result<Box<dyn pc_ocr::OcrEngineFactory>, pc_core::StageError>;

/// [`run_ocr`] with the OCR factory builder injected (task SD-2). Not a second production path:
/// `run_ocr` is exactly this with [`ocr::build_factory_for_engine`], called at the same point of
/// the startup order, PLUS the startup model check (2026-12-14), which this seam does not run
/// (`StartupCheck`). It exists so a test can drive a whole `ocr` run with a mock OCR engine
/// (every real engine needs model files) and observe its use of the detect store.
#[doc(hidden)]
pub fn run_ocr_with_factory(args: OcrArgs, build_factory: &OcrFactoryBuilder) -> Result<i32> {
    run_ocr_with_factory_and_router_file(args, build_factory, &router::BALLOON_ROUTER_MODEL)
}

/// [`run_ocr_with_factory`] with the router model file injected as well (task SD-3, the
/// [`run_clean_with_router_file`] pattern). Not a second production path: `run_ocr_with_factory`
/// is exactly this with [`router::BALLOON_ROUTER_MODEL`]. It exists so the onnx tier can drive a
/// whole `ocr --format csv` with the toy router graph under its own digest. Like its sibling, it
/// does not run the startup model check.
#[doc(hidden)]
pub fn run_ocr_with_factory_and_router_file(
    args: OcrArgs,
    build_factory: &OcrFactoryBuilder,
    router_file: &router::RouterModelFile,
) -> Result<i32> {
    run_ocr_inner(args, build_factory, router_file, StartupCheck::Skipped)
}

fn run_ocr_inner(
    args: OcrArgs,
    build_factory: &OcrFactoryBuilder,
    router_file: &router::RouterModelFile,
    startup_check: StartupCheck,
) -> Result<i32> {
    let images = pc_pipeline::expand_inputs(&args.paths)?;
    ensure_inputs(&images)?;
    let csv = args.format == ReportFormatArg::Csv;

    let config = setup::load_app_config()?;
    let mut profile = setup::load_profile(
        args.profile.as_deref(),
        args.profile_path.as_deref(),
        &config,
    )?;
    ocr::apply_report_overrides(&mut profile);
    // §16.59 (pending ratification), Fable ruling 6 / 9: routing is a cleaning policy, `ocr`
    // routes nothing, and says so once. Task SD-3: the wording depends on the format, because a
    // csv run does use the router (for `kind` only) and a txt run never does.
    if profile.text_detector.balloon_router == pc_config::BalloonRouterMode::Lenient {
        if csv {
            tracing::warn!("{}", router::OCR_CSV_ROUTER_NOTICE);
        } else {
            tracing::warn!("{}", router::OCR_IGNORES_ROUTER_WARNING);
        }
    }
    let device = profile.general.device;
    let cache_root = paths::resolve_cache_root(args.cache_dir.as_deref(), &config);
    // The startup model check, as in `run_clean_inner`: before the factory, the provider and the
    // router are built.
    if startup_check == StartupCheck::Production && models::startup_check_applies(&args.detector) {
        models::ensure_required_models_at_startup(
            &cache_root,
            device,
            None,
            profile.text_detector.model_path(),
        )?;
    }
    let ocr_factory = build_factory(&cache_root, device, profile.preprocessor.ocr_engine)?;
    let provider = detector::build_provider(
        &args.detector,
        None,
        profile.text_detector.model_path(),
        &cache_root,
        &profile.text_detector,
        device,
    )?;
    // Task SD-3 (E-R): csv needs the router for `kind`; built after the factory and the provider
    // (their refusals keep their order) and before any page. txt never builds or reads it.
    let router = if csv {
        Some(router::build_report_router(
            &cache_root,
            device,
            router_file,
        )?)
    } else {
        None
    };
    let cache_dir = paths::image_cache_dir(&cache_root);
    let options = PipelineOptions {
        threads: pc_pipeline::resolve_threads(profile.general.max_threads, images.len()),
        profile,
        cache_dir,
        performing_ocr: true,
        ..PipelineOptions::default()
    };
    // Shared detect (task SD-2): `ocr` publishes into and reuses the same store as `clean`, keyed
    // by the FINAL profile (after `apply_report_overrides`).
    let stored_provider = detect_store::wrap_detector(
        provider.as_ref(),
        detect_store::store_for(
            &args.detector,
            options.profile.text_detector.model_path(),
            options.checkpointing,
            // `ocr` has no `--no-cache` flag.
            false,
        ),
        &cache_root,
        &options.profile,
    );
    let provider: &dyn pc_pipeline::DetectorProvider = match &stored_provider {
        Some(stored) => stored,
        None => provider.as_ref(),
    };
    // Task SD-3: the router `ocr` built is wrapped in the same router store as `clean`'s (same
    // identity: the verified router file and the device), so either command reuses the other's
    // classification inference.
    let stored_router = detect_store::wrap_router(
        router.as_deref(),
        options.checkpointing,
        // `ocr` has no `--no-cache` flag.
        false,
        &cache_root,
        router_file,
        options.profile.general.device,
    );
    let router: Option<&dyn pc_detect::router::BalloonRouter> = match &stored_router {
        Some(stored) => Some(stored),
        None => router.as_deref(),
    };
    let sink = pc_pipeline::CollectingReportSink::new();
    let mut ctx = PipelineCtx::new(provider).with_ocr(ocr_factory.as_ref());
    if let Some(router) = router {
        // Only a csv run has a router, and a csv run always has one: the sink goes with it.
        ctx = ctx.with_router(router).with_report_sink(&sink);
    }
    let summary = pc_pipeline::run_batch(&images, &options, &ctx);
    if let Some(message) = summary.fatal_model_message() {
        cleanup_cache(&options)?;
        return Err(anyhow!(message));
    }
    let report = if csv {
        ocr_csv_report(&images, sink.pages())
    } else {
        ocr_report(&summary, pc_export::ReportFormat::Txt)
    };
    match args.output {
        Some(path) => std::fs::write(&path, report)
            .with_context(|| format!("failed to write OCR report `{}`", path.display()))?,
        None => print!("{report}"),
    }
    print!("{}", summary.render());
    cleanup_cache(&options)?;
    Ok(summary.exit_code())
}

/// The `ocr --format csv` report (task SD-3; ratification pending): `pages` (as a report sink
/// recorded them, in any order) written by `pc_export::ocr_report::write_report_csv` in the
/// order of `inputs` (the run's expanded input list; the sink's order is the worker threads'),
/// rows within a page as recorded (reading order). A run with no row anywhere — no page recorded,
/// or only pages with no row — is the header line alone (E-H), never an empty file.
pub fn ocr_csv_report(inputs: &[PathBuf], mut pages: Vec<pc_core::PageReport>) -> String {
    let mut order = std::collections::HashMap::with_capacity(inputs.len());
    for (index, input) in inputs.iter().enumerate() {
        order.entry(input).or_insert(index);
    }
    pages.sort_by_key(|page| order.get(&page.original).copied().unwrap_or(usize::MAX));
    if pages.iter().all(|page| page.rows.is_empty()) {
        return format!("{}\n", pc_export::ocr_report::REPORT_CSV_HEADER);
    }
    pc_export::ocr_report::write_report_csv(&pages)
}

/// spec §13.1's `profile new|show|list|validate|edit` — thin wrappers over `pc-config`.
pub fn run_profile(command: ProfileCommand) -> Result<i32> {
    match command {
        ProfileCommand::New { path } => {
            pc_config::ProfileDocument::new_default()
                .save(&path)
                .with_context(|| format!("failed to write profile `{}`", path.display()))?;
        }
        ProfileCommand::Show {
            profile,
            profile_path,
        } => {
            if profile.is_some() && profile_path.is_some() {
                bail!("--profile and --profile-path cannot be used together");
            }
            let config = setup::load_app_config()?;
            let loaded = setup::load_profile(profile.as_deref(), profile_path.as_deref(), &config)?;
            print!(
                "{}",
                pc_config::ProfileDocument::from_profile(&loaded).to_toml_string()
            );
        }
        ProfileCommand::List => {
            let config = setup::load_app_config()?;
            for name in config.saved_profiles.keys() {
                println!("{name}");
            }
        }
        ProfileCommand::Validate { path } => {
            let config = pc_config::Config::default();
            setup::load_profile(None, Some(&path), &config)?;
            println!("valid: {}", path.display());
        }
        ProfileCommand::Edit { profile } => {
            let config = setup::load_app_config()?;
            let name = profile
                .as_deref()
                .or(config.default_profile.as_deref())
                .context("no profile selected; pass --profile NAME or configure default_profile")?;
            let path = config
                .profile_path(name)
                .with_context(|| format!("no profile named `{name}` in the app config"))?;
            let editor = resolve_editor(paths::Platform::HOST, &paths::ProcessEnv)
                .context("$EDITOR is not set")?;
            let status = std::process::Command::new(editor)
                .arg(path)
                .status()
                .context("failed to start $EDITOR")?;
            if !status.success() {
                bail!("$EDITOR exited with {status}");
            }
        }
    }
    Ok(EXIT_OK)
}

/// spec §13.1's `cache show|clear`.
pub fn run_cache(command: CacheCommand) -> Result<i32> {
    let config = setup::load_app_config()?;
    let cli_override = match &command {
        CacheCommand::Show { cache_dir } | CacheCommand::Clear { cache_dir, .. } => {
            cache_dir.as_deref()
        }
    };
    let cache_dir = paths::resolve_cache_root(cli_override, &config);
    match command {
        CacheCommand::Show { .. } => {
            println!(
                "{}\t{} bytes",
                cache_dir.display(),
                directory_size(&cache_dir)?
            );
        }
        CacheCommand::Clear { models, images, .. } => {
            let clear_all = !models && !images;
            // Per category, never the whole root: `--images` must not take `models/` with
            // it (task D1's weights are expensive to re-download), and `--models` must not
            // take the per-image artifacts.
            if clear_all || images {
                remove_dir_contents(&paths::image_cache_dir(&cache_dir))?;
                // Shared detect (task SD-2): the store goes with the per-image artifacts (it is
                // what the stale-entry error's `cache clear --images` remedy must reach), never
                // with `--models`.
                remove_dir_contents(&paths::detect_store_dir(&cache_dir))?;
            }
            if clear_all || models {
                remove_dir_contents(&paths::models_dir(&cache_dir))?;
            }
        }
    }
    Ok(EXIT_OK)
}

/// spec §13.1's `models download|verify|path`.
pub fn run_models(command: ModelsCommand) -> Result<i32> {
    match command {
        ModelsCommand::Download {
            cache_dir,
            include_optional,
        } => {
            let models_dir = models::resolve_managed_models_dir(cache_dir.as_deref())?;
            // §16.38 item 19(c): never a silent skip. Every optional model left out is
            // named, together with the flag that would fetch it. Printed BEFORE the
            // transfers rather than after, so a run that fails partway through a required
            // download has still told the user what it was never going to fetch.
            for spec in pc_models::skipped(include_optional) {
                println!("{}", models::skipped_optional_notice(spec));
            }
            let fetcher = pc_models::ReqwestFetcher::new();
            let mut progress = models::progress_sink();
            for spec in pc_models::selected(include_optional) {
                let path = pc_models::ensure_available(
                    spec,
                    &models_dir,
                    None,
                    &fetcher,
                    progress.as_mut(),
                )
                .with_context(|| format!("failed to install model `{}`", spec.name))?;
                println!("{}\t{}", spec.name, path.display());
            }
            Ok(EXIT_OK)
        }
        ModelsCommand::Verify {
            cache_dir,
            include_optional,
        } => {
            let models_dir = models::resolve_managed_models_dir(cache_dir.as_deref())?;
            let mut all_ok = true;
            for spec in pc_models::selected(include_optional) {
                // The whole classification is `pc_models::verify`'s, so the policy is
                // unit-testable without a filesystem walk through `pc-cli` and without any
                // network path in reach (§16.18 item 3).
                let verification =
                    pc_models::verify(spec, &models_dir, models::expected_size(spec));
                println!("{}", models::verify_row(spec.name, &verification));
                if verification.status.is_failure() {
                    all_ok = false;
                }
            }
            Ok(if all_ok { EXIT_OK } else { EXIT_FATAL })
        }
        ModelsCommand::Path { cache_dir } => {
            let models_dir = models::resolve_managed_models_dir(cache_dir.as_deref())?;
            println!("{}", models_dir.display());
            for spec in pc_models::ALL {
                let resolution = pc_models::resolve(spec, &models_dir, None)?;
                let present = matches!(resolution, pc_models::Resolution::Cached(_));
                println!(
                    "{}\t{}\t{}",
                    spec.name,
                    resolution.path().display(),
                    if present { "present" } else { "missing" }
                );
            }
            Ok(EXIT_OK)
        }
    }
}

fn ensure_inputs(images: &[PathBuf]) -> Result<()> {
    if images.is_empty() {
        bail!("no input images found");
    }
    Ok(())
}

fn run_pipeline(
    images: &[PathBuf],
    options: PipelineOptions,
    provider: &dyn pc_pipeline::DetectorProvider,
    ocr: Option<&dyn pc_ocr::OcrEngineFactory>,
    inpainter: Option<&dyn pc_pipeline::InpainterProvider>,
    router: Option<&dyn pc_detect::router::BalloonRouter>,
    show_analytics: bool,
) -> Result<i32> {
    if options.checkpointing == Checkpointing::Disk {
        std::fs::create_dir_all(&options.cache_dir).with_context(|| {
            format!(
                "failed to create cache directory `{}`",
                options.cache_dir.display()
            )
        })?;
    }
    let progress = std::io::stderr().is_terminal().then(|| {
        let bar = indicatif::ProgressBar::new(images.len() as u64);
        bar.set_message("cleaning pages");
        bar
    });
    let mut ctx = PipelineCtx::new(provider);
    if let Some(ocr) = ocr {
        ctx = ctx.with_ocr(ocr);
    }
    if let Some(inpainter) = inpainter {
        ctx = ctx.with_inpainter(inpainter);
    }
    if let Some(router) = router {
        ctx = ctx.with_router(router);
    }
    let summary = pc_pipeline::run_batch(images, &options, &ctx);
    if let Some(bar) = progress {
        bar.finish_with_message("cleaning complete");
    }
    if let Some(message) = summary.fatal_model_message() {
        cleanup_cache(&options)?;
        return Err(anyhow!(message));
    }
    print!("{}", summary.render());
    if show_analytics {
        render_analytics(&summary);
    }
    cleanup_cache(&options)?;
    Ok(summary.exit_code())
}

/// Delete this run's per-image cache directory (`{root}/images`, never the root itself, so
/// a future `{root}/models` survives an ordinary `clean`).
fn cleanup_cache(options: &PipelineOptions) -> Result<()> {
    if options.checkpointing == Checkpointing::Disk
        && !options.keep_cache
        && options.cache_dir.exists()
    {
        std::fs::remove_dir_all(&options.cache_dir).with_context(|| {
            format!(
                "failed to remove cache directory `{}`",
                options.cache_dir.display()
            )
        })?;
    }
    Ok(())
}

fn render_analytics(summary: &pc_pipeline::BatchSummary) {
    for line in analytics_lines(summary) {
        println!("{line}");
    }
}

/// The analytics rows `clean` prints unless `--hide-analytics` (§5.4), one string per row, in
/// output order. Pure, so the row shapes are assertable without running the binary. Only
/// `Completed` pages have analytics.
///
/// §16.59 (pending ratification), Fable ruling 7.1: when the balloon router ran on a page, a
/// `router\t{path}\t{blocks_in}\t{skipped}` row follows its `detect` row, then one
/// `skipped_not_balloon\t{path}\t{x1}\t{y1}\t{x2}\t{y2}\t{tb:.3}\t{tf:.3}` row per block taken
/// out of cleaning (ORIGINAL-image coordinates; segment-local for a split strip). No router row
/// when the router did not run, so the output is unchanged with the key off.
pub fn analytics_lines(summary: &pc_pipeline::BatchSummary) -> Vec<String> {
    let mut lines = Vec::new();
    for outcome in &summary.outcomes {
        let ImageOutcome::Completed { analytics, .. } = outcome else {
            continue;
        };
        if let Some(detect) = &analytics.detect {
            lines.push(format!(
                "detect\t{}\t{}\t{}",
                detect.path.display(),
                detect.blocks_detected,
                detect.blocks_kept
            ));
        }
        if let Some(router) = &analytics.router {
            lines.push(format!(
                "router\t{}\t{}\t{}",
                router.path.display(),
                router.blocks_in,
                router.skipped_not_balloon.len()
            ));
            for skipped in &router.skipped_not_balloon {
                lines.push(format!(
                    "skipped_not_balloon\t{}\t{}\t{}\t{}\t{}\t{:.3}\t{:.3}",
                    router.path.display(),
                    skipped.rect.x1,
                    skipped.rect.y1,
                    skipped.rect.x2,
                    skipped.rect.y2,
                    skipped.tb,
                    skipped.tf
                ));
            }
        }
        if let Some(ocr) = &analytics.ocr {
            lines.push(format!("ocr\t{}\t{}", ocr.path.display(), ocr.num_boxes));
        }
        for mask in &analytics.mask_fitting {
            lines.push(format!(
                "mask\t{}\t{}\t{}",
                mask.path.display(),
                mask.fit_found,
                mask.std_deviation
            ));
        }
        if let Some(denoise) = &analytics.denoise {
            lines.push(format!(
                "denoise\t{}\t{}",
                denoise.path.display(),
                denoise.boxes_denoised
            ));
        }
    }
    lines
}

pub fn ocr_report(summary: &pc_pipeline::BatchSummary, format: pc_export::ReportFormat) -> String {
    let analytics = summary
        .outcomes
        .iter()
        .filter_map(|outcome| match outcome {
            ImageOutcome::Completed { analytics, .. } => {
                analytics.ocr.as_ref().filter(|ocr| !ocr.removed.is_empty())
            }
            _ => None,
        })
        .cloned()
        .collect::<Vec<_>>();
    pc_export::render_ocr_report(format, &analytics)
}

fn directory_size(path: &Path) -> Result<u64> {
    if !path.exists() {
        return Ok(0);
    }
    let mut bytes = 0;
    for entry in std::fs::read_dir(path)
        .with_context(|| format!("failed to read cache directory `{}`", path.display()))?
    {
        let entry = entry?;
        let child = entry.path();
        if child.is_dir() {
            bytes += directory_size(&child)?;
        } else {
            bytes += entry.metadata()?.len();
        }
    }
    Ok(bytes)
}

fn remove_dir_contents(path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(path)
        .with_context(|| format!("failed to read cache directory `{}`", path.display()))?
    {
        let child = entry?.path();
        if child.is_dir() {
            std::fs::remove_dir_all(&child)?;
        } else {
            std::fs::remove_file(&child)?;
        }
    }
    Ok(())
}
