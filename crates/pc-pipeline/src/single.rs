//! spec §4.3 — the single-image chain: `PageDataRaw` → `PageData` → `MaskData` →
//! denoised → exported files, with checkpoint writes between stages and the four skip
//! levels loading from cache instead.
//!
//! Three layers, per §16.14 item 1:
//!   * [`run_stages`] — stages 1–4 for one image *or one strip segment*, no export;
//!   * [`process_image`] — `run_stages` + one export, for one image (task G1-chain);
//!   * [`process_image_with_splitting`] — §4.3's `[split?]` box above both: the entry
//!     point [`crate::batch`] calls, which turns a qualifying long strip into segments,
//!     runs the chain per segment and exports the stitched result **once** (an `ocr` run,
//!     task SD-5, takes the same split and records the strip's rows instead of exporting).

use crate::cache::CachePaths;
use crate::checkpoint;
use crate::ctx::{PipelineCtx, ReportSink};
use crate::options::{Checkpointing, PipelineOptions};
use crate::outcome::{ImageAnalytics, ImageOutcome, PipelineError, SkipReason};
use pc_config::BalloonRouterMode;
use pc_core::{
    DetectedBlock, ImageHandle, OcrAnalytic, Output, PageData, PageDataRaw, PageReport, ReportRow,
    RouterAnalytic, SkippedNotBalloon, Stage, StageError, Step, TextBox,
};
use pc_denoise::{DenoiseDests, DenoiseInput, DenoiseOutput, DenoiseStage};
use pc_detect::router::BalloonRouter;
use pc_detect::{DetectInput, DetectStage};
use pc_export::{ExportInput, ExportSources, ExportStage};
use pc_inpaint::{inpaint_page, PageInput};
use pc_mask::{MaskDests, MaskInput, MaskOutput, MaskStage};
use pc_preprocess::{PreprocessInput, PreprocessStage};
use std::path::{Path, PathBuf};

/// spec §4.3 / §8.2 — `(base_image_dest, raw_mask_dest)`. Both `None` in Memory mode.
pub fn detect_dests(cache: Option<&CachePaths>) -> (Option<PathBuf>, Option<PathBuf>) {
    match cache {
        Some(paths) => (
            Some(paths.for_output(Output::BaseImage)),
            Some(paths.for_output(Output::RawMask)),
        ),
        None => (None, None),
    }
}

/// spec §10.2 / §16.12 item 15 — the masker's six destinations.
///
/// `text_layer` is `Some` only with `--extract-text`; the three debug artifacts only
/// with debug outputs active (which §4.1 restricts to `Disk` mode).
pub fn mask_dests(
    cache: Option<&CachePaths>,
    extract_text: bool,
    debug_outputs: bool,
) -> MaskDests {
    let Some(paths) = cache else {
        return MaskDests::default();
    };
    MaskDests {
        combined_mask: Some(paths.for_output(Output::FinalMask)),
        cleaned: Some(paths.for_output(Output::MaskedOutput)),
        text_layer: extract_text.then(|| paths.for_output(Output::IsolatedText)),
        box_mask: debug_outputs.then(|| paths.for_output(Output::BoxMask)),
        cut_mask: debug_outputs.then(|| paths.for_output(Output::CutMask)),
        mask_overlay: debug_outputs.then(|| paths.for_output(Output::MaskOverlay)),
    }
}

/// spec §11.2 — the denoiser's two destinations. All `None` when denoising is disabled
/// (§16.12 item 5) or in Memory mode.
pub fn denoise_dests(cache: Option<&CachePaths>, denoising_enabled: bool) -> DenoiseDests {
    match cache {
        Some(paths) if denoising_enabled => DenoiseDests {
            noise_mask: Some(paths.for_output(Output::DenoiseMask)),
            denoised: Some(paths.for_output(Output::DenoisedOutput)),
        },
        _ => DenoiseDests::default(),
    }
}

/// L6-owned cache destinations for the two inpainting artifacts.
pub const INPAINTING_SUFFIX: &str = "_inpainting.png";
pub const CLEAN_INPAINT_SUFFIX: &str = "_clean_inpaint.png";

#[derive(Debug, Clone, Default)]
pub struct InpaintDests {
    pub inpainting: Option<PathBuf>,
    pub clean_inpaint: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct InpaintOutput {
    pub inpainting: ImageHandle,
    pub clean_inpaint: ImageHandle,
    pub growths: Vec<u32>,
    pub tiles_inferred: usize,
}

pub fn inpaint_dests(cache: Option<&CachePaths>) -> InpaintDests {
    cache.map_or_else(InpaintDests::default, |cache| InpaintDests {
        inpainting: Some(cache.for_suffix(INPAINTING_SUFFIX)),
        clean_inpaint: Some(cache.for_suffix(CLEAN_INPAINT_SUFFIX)),
    })
}

#[allow(clippy::too_many_arguments)]
pub fn run_inpaint(
    original: &ImageHandle,
    raw_mask: &ImageHandle,
    mask_data: &pc_core::MaskData,
    noise_mask: Option<&ImageHandle>,
    min_mask_thickness: u32,
    config: &pc_config::InpainterConfig,
    dests: InpaintDests,
    provider: Option<&dyn crate::InpainterProvider>,
) -> Result<Option<InpaintOutput>, PipelineError> {
    let eligible = pc_inpaint::select_regions(&mask_data.regions, config);
    if !config.inpainting_enabled || eligible.is_empty() {
        return Ok(None);
    }
    let provider = provider.ok_or_else(|| {
        PipelineError::Stage(StageError::InvalidInput(
            "inpainting is eligible but no inpainter provider was injected".into(),
        ))
    })?;
    let inpainter = provider.inpainter().map_err(|error| {
        if provider.failures_are_run_fatal() {
            PipelineError::RunFatal(error)
        } else {
            PipelineError::Stage(error)
        }
    })?;
    let original = original.load().map_err(PipelineError::Stage)?.to_rgb8();
    let raw_mask = raw_mask.load().map_err(PipelineError::Stage)?.to_luma8();
    let combined_mask = mask_data
        .combined_mask
        .load()
        .map_err(PipelineError::Stage)?
        .to_rgba8();
    let noise = noise_mask
        .map(|handle| handle.load().map(|image| image.to_rgba8()))
        .transpose()
        .map_err(PipelineError::Stage)?;
    let output = inpaint_page(
        PageInput {
            original: &original,
            raw_mask: &raw_mask,
            combined_mask: &combined_mask,
            noise_mask: noise.as_ref(),
            regions: &mask_data.regions,
            min_mask_thickness,
            config,
        },
        inpainter.as_ref(),
    )
    .map_err(PipelineError::Stage)?;
    let write =
        |image: &image::RgbaImage, path: Option<PathBuf>| -> Result<ImageHandle, PipelineError> {
            match path {
                Some(path) => {
                    if let Some(parent) = path.parent() {
                        std::fs::create_dir_all(parent).map_err(|source| {
                            PipelineError::Stage(StageError::Io {
                                path: parent.to_path_buf(),
                                source,
                            })
                        })?;
                    }
                    image
                        .save_with_format(&path, image::ImageFormat::Png)
                        .map_err(|error| {
                            PipelineError::Stage(StageError::Io {
                                path: path.clone(),
                                source: std::io::Error::other(error),
                            })
                        })?;
                    Ok(ImageHandle::from_path(path))
                }
                None => Ok(ImageHandle::from_memory(image::DynamicImage::ImageRgba8(
                    image.clone(),
                ))),
            }
        };
    Ok(Some(InpaintOutput {
        inpainting: write(&output.inpainting, dests.inpainting)?,
        clean_inpaint: write(&output.clean_inpaint, dests.clean_inpaint)?,
        growths: output.growths,
        tiles_inferred: output.tiles_inferred,
    }))
}

/// contract (`pc-export` owns precedence). A `None` stage output contributes nothing.
pub fn export_sources(
    mask: Option<&MaskOutput>,
    denoise: Option<&DenoiseOutput>,
    inpaint: Option<&InpaintOutput>,
) -> ExportSources {
    ExportSources {
        masked: mask.map(|output| output.cleaned.clone()),
        denoised: denoise.map(|output| output.denoised.clone()),
        inpainted: inpaint.map(|output| output.clean_inpaint.clone()),
        final_mask: mask.map(|output| output.combined_mask.clone()),
        denoise_mask: denoise.map(|output| output.noise_mask.clone()),
        inpainted_mask: inpaint.map(|output| output.inpainting.clone()),
        isolated_text: mask.and_then(|output| output.text_layer.clone()),
    }
}

/// spec §4.2/§4.4 + §16.12 item 8 — the cache entry this image uses.
///
///   * Memory mode → `Ok(None)`: nothing is persisted, so nothing needs a uuid.
///   * Disk mode, starting at `Detect` → a fresh [`CachePaths::new`].
///   * Disk mode, resuming → [`CachePaths::discover`]; a miss is an error, because the
///     user asked to load artifacts that do not exist.
pub fn cache_paths_for(
    original: &Path,
    options: &PipelineOptions,
) -> Result<Option<CachePaths>, StageError> {
    if options.checkpointing == Checkpointing::Memory {
        return Ok(None);
    }
    if options.start_step() == pc_core::Step::Detect {
        return Ok(Some(CachePaths::new(original, &options.cache_dir)));
    }
    CachePaths::discover(&options.cache_dir, original)?
        .map(Some)
        .ok_or_else(|| {
            StageError::InvalidInput(format!(
                "no cached artifacts for `{}` in `{}`; cannot honour --skip-*",
                original.display(),
                options.cache_dir.display()
            ))
        })
}

/// §5 item 6's skip decision, declared per path rather than inferred from one field: the
/// `clean` and `ocr` paths mean different things by an empty `text_boxes` (§16.34).
///
///   * `clean` (`performing_ocr == false`) — unchanged, bit for bit: `text_boxes.is_empty()`
///     is exactly §5 item 6's trigger.
///   * `ocr` with an OCR analytic present — §15's overrides move every OCR'd box out of
///     `text_boxes` into `OcrAnalytic.removed` (§16.11 item 11), so `text_boxes` is empty *by
///     design*. The population §5 item 6 counts is `OcrAnalytic.num_boxes`, already defined by
///     §16.8 item 11 as "the number of tight boxes at entry to step 7 (pre-removal)" — no new
///     field is added anywhere.
///   * `ocr` with no analytic (no factory, or the pass never ran) — the pass never ran, so
///     nothing was consumed and `text_boxes` is still the whole population; falls back to the
///     `clean` reading.
fn no_text_for(performing_ocr: bool, text_boxes_empty: bool, ocr: Option<&OcrAnalytic>) -> bool {
    match (performing_ocr, ocr) {
        (true, Some(ocr)) => ocr.num_boxes == 0,
        _ => text_boxes_empty,
    }
}
/// Everything stages 1–4 produced for one image — or for one strip segment (§16.14
/// item 1) — before stage 5 turns it into user-facing files.
#[derive(Debug)]
pub struct ChainOutputs {
    /// §12.3 step 2's availability set, ready for `pc_export`.
    pub sources: ExportSources,
    pub analytics: ImageAnalytics,
    /// The per-path §5 item 6 `no_text_for` decision for this image or strip segment.
    pub no_text: bool,
    /// detect-kind (DK-4, ratification pending): the report rows of this image or strip
    /// segment, in ORIGINAL coordinates of the image `run_stages` was given (segment-local for
    /// a strip segment; the split path shifts them). `Some` iff `ctx.report` is set and the run
    /// preprocessed (a `clean` run, or, since task SD-3, an `ocr` run); never recorded by
    /// `run_stages` itself.
    pub report: Option<Vec<ReportRow>>,
}

/// spec §4.3 — stages 1–4 for one image, with **no** export.
///
/// Split out of [`process_image`] by §16.14 item 1 so the long-strip path can run the
/// chain per segment and export **once**, for the whole strip. `cache` is the entry this
/// image's artifacts belong to (`None` in `Checkpointing::Memory`), already created on
/// disk by the caller. The `Err` half names the step that failed, so the caller can build
/// an `ImageOutcome::Failed` for whichever *original* input this call belongs to.
///
/// Contract (each clause is a frozen test):
///   1. Stages run in `Step` order starting at `options.start_step()`; skipped steps
///      load their predecessor's checkpoint through `crate::checkpoint` instead
///      (§4.4), and a malformed/missing checkpoint is an `Err`, never a panic.
///   2. In `Disk` mode each stage's persisted struct is written to
///      `CachePaths::for_output` immediately after that stage returns (§4.3), before
///      the next stage runs.
///   3. Denoising is skipped entirely when `options.denoising_enabled()` is false
///      (§16.12 item 5).
///   4. No `catch_unwind` here — that is [`crate::batch`]'s boundary (§5.2).
///   5. §16.59 (pending ratification), the balloon router: with `[text_detector]
///      balloon_router = "lenient"` on a `clean` run (`!performing_ocr`) that runs
///      preprocessing (not resumed at mask or later), the detect stage's blocks are routed at
///      the head of the NON-resumed preprocess arm -- after `#raw.json` and the raw mask are
///      written (they keep every detected block), before `PreprocessStage` -- so
///      `#clean.json` is the first checkpoint that reflects routing. The policy reads each
///      block's stored kind (`route_classified`); no inference happens at routing. `lenient`
///      with no router in `ctx` is `RunFatal` at `Step::Preprocess`, checked before any
///      page-dependent work. `off` without a report never touches `ctx.router`.
///   6. detect-kind (DK-4, ratification pending; Fable detect-kind ruling 1(a)-(c) and the
///      shared-detect ruling's predicate): when `needs_kind = !preprocess_resumed &&
///      (ctx.report.is_some() || (!performing_ocr && lenient))`, every block's kind is
///      classified ONCE per page, between `DetectStage::run` and the `#raw.json` write (so the
///      detect checkpoint carries it): one `detect_balloons` on the BASE image, none on a page
///      with no block. On a `--skip-text-detection` resume a cache whose every block carries a
///      kind is TRUSTED (no inference); otherwise all blocks are classified in memory with one
///      inference and the cache is not rewritten. A classification failure is a per-image
///      `Failed` at `Step::Detect` on both paths. `needs_kind` with no router, a report with no
///      OCR factory, and a report on a run resumed at mask or later are `RunFatal` at
///      `Step::Preprocess`, before any page-dependent work. Runs that do not need kind are
///      byte-identical to before (no router call, no `classification` key).
///   7. detect-kind (DK-4): with `ctx.report` on a `clean` run, [`ChainOutputs::report`]
///      holds the page's rows (see `report_rows_for_page`). Building them never changes
///      `#clean.json`, the masks or the exported pixels.
///   8. Task SD-3 (shared-detect ruling, addendum (b); ratification pending): with `ctx.report`
///      on an `ocr` run (`performing_ocr`) the preprocess OCR pass is SKIPPED (`ocr: None`), so
///      `text_boxes` keeps every box and `analytics.ocr` stays `None`; the same row function
///      then reads each box once, and [`ChainOutputs::report`] holds one row per box (a failed
///      read is a row with empty text). Without a sink an `ocr` run is unchanged.
pub fn run_stages(
    original: &Path,
    cache: Option<&CachePaths>,
    options: &PipelineOptions,
    ctx: &PipelineCtx<'_>,
) -> Result<ChainOutputs, (Step, PipelineError)> {
    let original_buf = original.to_path_buf();
    let flags = options.skips.normalized();
    let source = ImageHandle::from_path(original);
    let mut analytics = ImageAnalytics::default();

    // §16.59 (pending ratification) + detect-kind (DK-4): resolved before any page-dependent
    // work, so none of the refusals can depend on the page's content. Order: the lenient
    // refusal first (its message is unchanged), then the report's own needs, then the router
    // that classification needs.
    let routes = balloon_policy_applies(options, flags.preprocess, ctx)?;
    let report_sink = report_sink_for(flags.preprocess, ctx)?;
    let classifier = classifier_for(options, flags.preprocess, report_sink, ctx)?;

    let raw = if flags.text_detection {
        let Some(cache) = cache else {
            return Err((
                Step::Detect,
                PipelineError::Stage(StageError::InvalidInput(
                    "cannot resume text detection without disk checkpoints".into(),
                )),
            ));
        };
        let mut raw = checkpoint::read_page_raw(&cache.for_output(Output::RawJson))
            .map_err(|error| (Step::Detect, PipelineError::Stage(error)))?;
        // Fable detect-kind ruling 1(b): a fully classified cache is trusted; otherwise every
        // block is classified in memory (one inference) and the cache is NOT rewritten.
        if let Some(router) = classifier {
            if raw
                .blocks
                .iter()
                .any(|block| block.classification.is_none())
            {
                classify_page(&mut raw, router)
                    .map_err(|error| (Step::Detect, PipelineError::Stage(error)))?;
            }
        }
        raw
    } else {
        let detector = ctx.detectors.detector_for(original).map_err(|error| {
            // Fatality is declared by the provider, never inferred from the `StageError`
            // variant; both a provisioning refusal and a missing replay fixture arrive as
            // `StageError::Model`.
            let failure = if ctx.detectors.failures_are_run_fatal() {
                PipelineError::RunFatal(error)
            } else {
                PipelineError::Stage(error)
            };
            (Step::Detect, failure)
        })?;
        let (base_image_dest, raw_mask_dest) = detect_dests(cache);
        let output = DetectStage::run(
            DetectInput {
                schema_version: pc_core::SCHEMA_VERSION,
                source: source.clone(),
                original_path: original_buf.clone(),
                target_height_lower: options.profile.general.input_height_lower_target,
                target_height_upper: options.profile.general.input_height_upper_target,
                base_image_dest,
                raw_mask_dest,
                min_mask_coverage: pc_detect::DEFAULT_MIN_MASK_COVERAGE,
                config: options.profile.text_detector.clone(),
            },
            detector.as_ref(),
        )
        .map_err(|error| (Step::Detect, PipelineError::Stage(error)))?;
        let mut page = output.page;
        // Fable detect-kind ruling 1(a)/(c): classified once, before the detect checkpoint is
        // written, so `#raw.json` carries every block's kind; a failure is part of producing
        // the detect result (`Step::Detect`) and leaves no `#raw.json` for this page.
        if let Some(router) = classifier {
            classify_page(&mut page, router)
                .map_err(|error| (Step::Detect, PipelineError::Stage(error)))?;
        }
        if let Some(cache) = cache {
            checkpoint::write_page_raw(&page, &cache.for_output(Output::RawJson))
                .map_err(|error| (Step::Detect, PipelineError::Stage(error)))?;
        }
        analytics.detect = Some(output.analytics);
        page
    };
    let mut report = None;

    let page = if flags.preprocess {
        let Some(cache) = cache else {
            return Err((
                Step::Preprocess,
                PipelineError::Stage(StageError::InvalidInput(
                    "cannot resume preprocessing without disk checkpoints".into(),
                )),
            ));
        };
        checkpoint::read_page(&cache.for_output(Output::CleanJson))
            .map_err(|error| (Step::Preprocess, PipelineError::Stage(error)))?
    } else {
        let mut raw = raw;
        // The report joins kinds over EVERY classified block, so keep them before routing
        // moves the free-text ones out.
        let classified_blocks = report_sink.is_some().then(|| raw.blocks.clone());
        let mut routed_out = Vec::new();
        if routes {
            let (router_report, skipped) = route_page(original, &mut raw)
                .map_err(|error| (Step::Preprocess, PipelineError::Stage(error)))?;
            analytics.router = Some(router_report);
            routed_out = skipped;
        }
        // Task SD-3 (shared-detect ruling, addendum (b)): an `ocr` run with a report sink SKIPS
        // the preprocess OCR pass, so `text_boxes` keeps every box and the row function below
        // reads each box exactly once. Without a sink (`ocr --format txt`, every `clean`) the
        // pass runs exactly as before.
        let preprocess_ocr = if options.performing_ocr && report_sink.is_some() {
            None
        } else {
            ctx.ocr
        };
        let output = PreprocessStage::run(
            PreprocessInput {
                schema_version: pc_core::SCHEMA_VERSION,
                page: raw,
                config: options.profile.preprocessor.clone(),
                performing_ocr: options.performing_ocr,
            },
            preprocess_ocr,
        )
        .map_err(|error| (Step::Preprocess, PipelineError::Stage(error)))?;
        if let Some(cache) = cache {
            checkpoint::write_page(&output.page, &cache.for_output(Output::CleanJson))
                .map_err(|error| (Step::Preprocess, PipelineError::Stage(error)))?;
        }
        analytics.ocr = output.ocr_analytic.clone();
        // One row function for both commands. On an `ocr` run nothing is routed
        // (`balloon_policy_applies` is false), so `routed_out` is empty and the rows are exactly
        // the page's `text_boxes`, one per box.
        if let Some(blocks) = classified_blocks {
            let factory = ctx
                .ocr
                .expect("report_sink_for refuses a report without an OCR factory");
            report = Some(
                report_rows_for_page(&output.page, &blocks, routed_out, options, factory)
                    .map_err(|error| (Step::Preprocess, PipelineError::Stage(error)))?,
            );
        }
        output.page
    };
    let no_text = no_text_for(
        options.performing_ocr,
        page.text_boxes.is_empty(),
        analytics.ocr.as_ref(),
    );

    // Preserve the detector's raw mask before moving the page into masking. In Memory mode
    // this is the page's cached, path-less image; in Disk mode it remains the cached
    // `_raw_mask.png` handle. The inpaint stage must not substitute MaskData::base_image.
    let raw_mask = page.raw_mask.clone();

    // §13.1: `panel-ocr ocr`'s job is "run OCR over the detected boxes and write a
    // CSV/TXT report" — stages 1–2 plus a report, and it has no `--output-dir` to write
    // images to. Stop here so an `ocr` run never masks, denoises or exports.
    if options.performing_ocr {
        return Ok(ChainOutputs {
            sources: ExportSources::default(),
            analytics,
            no_text,
            report,
        });
    }

    let mask = if flags.mask {
        let Some(cache) = cache else {
            return Err((
                Step::Mask,
                PipelineError::Stage(StageError::InvalidInput(
                    "cannot resume masking without disk checkpoints".into(),
                )),
            ));
        };
        let mask_data = checkpoint::read_mask_data(&cache.for_output(Output::MaskDataJson))
            .map_err(|error| (Step::Mask, PipelineError::Stage(error)))?;
        cached_mask_output(cache, mask_data, options.extract_text)
    } else {
        let output = MaskStage::run(
            MaskInput {
                schema_version: pc_core::SCHEMA_VERSION,
                page,
                original_image: source.clone(),
                config: options.profile.masker.clone(),
                extract_text: options.extract_text,
                debug_outputs: options.debug_outputs_active(),
                dests: mask_dests(cache, options.extract_text, options.debug_outputs_active()),
            },
            (),
        )
        .map_err(|error| (Step::Mask, PipelineError::Stage(error)))?;
        if let Some(cache) = cache {
            checkpoint::write_mask_data(&output.mask_data, &cache.for_output(Output::MaskDataJson))
                .map_err(|error| (Step::Mask, PipelineError::Stage(error)))?;
        }
        analytics.mask_fitting = output.analytics.clone();
        output
    };

    let denoise = if options.denoising_enabled() {
        let output = DenoiseStage::run(
            DenoiseInput {
                schema_version: pc_core::SCHEMA_VERSION,
                mask_data: mask.mask_data.clone(),
                original_image: source.clone(),
                masked_image: mask.cleaned.clone(),
                config: options.profile.denoiser.clone(),
                dests: denoise_dests(cache, true),
            },
            (),
        )
        .map_err(|error| (Step::Denoise, PipelineError::Stage(error)))?;
        analytics.denoise = Some(output.analytics.clone());
        Some(output)
    } else {
        None
    };

    let inpaint = if options.profile.inpainter.inpainting_enabled {
        run_inpaint(
            &source,
            &raw_mask,
            &mask.mask_data,
            denoise.as_ref().map(|value| &value.noise_mask),
            options.profile.masker.min_mask_thickness,
            &options.profile.inpainter,
            inpaint_dests(cache),
            ctx.inpainter,
        )
        .map_err(|error| (Step::Inpaint, error))?
    } else {
        None
    };

    Ok(ChainOutputs {
        sources: export_sources(Some(&mask), denoise.as_ref(), inpaint.as_ref()),
        analytics,
        no_text,
        report,
    })
}

/// §16.59 (pending ratification) — whether this `run_stages` call applies the lenient policy.
/// `false` when the key is `off`, on an `ocr` run (the key is a cleaning policy), and on a run
/// resumed at mask or later (`preprocess_resumed`: routing's effect is already in the cached
/// `#clean.json`). Otherwise `true`, or `RunFatal` at `Step::Preprocess` when no router was
/// injected: no image could satisfy the key, and routing nothing would be the opt-in silently
/// doing nothing. (Since DK-4 the policy itself reads stored kinds; the router is what
/// classification needs, and this refusal keeps its message and step.)
fn balloon_policy_applies(
    options: &PipelineOptions,
    preprocess_resumed: bool,
    ctx: &PipelineCtx<'_>,
) -> Result<bool, (Step, PipelineError)> {
    let routes = options.profile.text_detector.balloon_router == BalloonRouterMode::Lenient
        && !options.performing_ocr
        && !preprocess_resumed;
    if routes && ctx.router.is_none() {
        return Err((
            Step::Preprocess,
            PipelineError::RunFatal(StageError::Model(
                "text_detector.balloon_router is \"lenient\" but no balloon router was \
                 provided to the pipeline"
                    .into(),
            )),
        ));
    }
    Ok(routes)
}

/// detect-kind (DK-4, ratification pending) — the report sink, if the caller injected one,
/// after the two content-independent refusals a report needs (both `RunFatal` at
/// `Step::Preprocess`, Fable detect-kind ruling 1(c)): a run resumed at mask or later (its
/// boxes would come from a cached `#clean.json` with no kind and no text), and no OCR factory
/// (a report row's text is read even when the profile's `ocr_enabled` is false).
fn report_sink_for<'a>(
    preprocess_resumed: bool,
    ctx: &PipelineCtx<'a>,
) -> Result<Option<&'a dyn ReportSink>, (Step, PipelineError)> {
    let Some(sink) = ctx.report else {
        return Ok(None);
    };
    let refuse = |message: &str| {
        Err((
            Step::Preprocess,
            PipelineError::RunFatal(StageError::Model(message.into())),
        ))
    };
    if preprocess_resumed {
        return refuse(
            "a report needs this run's own preprocessing; it cannot be built from a run \
             resumed at the mask step or later",
        );
    }
    if ctx.ocr.is_none() {
        return refuse("a report needs an OCR engine, but none was provided to the pipeline");
    }
    Ok(Some(sink))
}

/// detect-kind (DK-4, ratification pending) — the router that classifies this run's blocks,
/// iff `needs_kind = !preprocess_resumed && (report || (!performing_ocr && lenient))`
/// (shared-detect ruling, DK-4 predicate). `needs_kind` with no router injected is `RunFatal`
/// at `Step::Preprocess`, content-independent (Fable detect-kind ruling 1(b): required even if
/// every page turns out to be trusted from its cache).
fn classifier_for<'a>(
    options: &PipelineOptions,
    preprocess_resumed: bool,
    report_sink: Option<&dyn ReportSink>,
    ctx: &PipelineCtx<'a>,
) -> Result<Option<&'a dyn BalloonRouter>, (Step, PipelineError)> {
    let lenient = options.profile.text_detector.balloon_router == BalloonRouterMode::Lenient;
    let needs_kind =
        !preprocess_resumed && (report_sink.is_some() || (!options.performing_ocr && lenient));
    if !needs_kind {
        return Ok(None);
    }
    ctx.router.map(Some).ok_or_else(|| {
        (
            Step::Preprocess,
            PipelineError::RunFatal(StageError::Model(
                "a report needs each block's balloon/free-text kind, but no balloon router was \
                 provided to the pipeline"
                    .into(),
            )),
        )
    })
}

/// detect-kind (DK-4) — classify every block of `raw` in place with ONE router inference on
/// the page's BASE image (the frame `raw.blocks` live in). No inference on a page with no
/// block. Any error depends on this image, so the caller fails only this image.
fn classify_page(raw: &mut PageDataRaw, router: &dyn BalloonRouter) -> Result<(), StageError> {
    if raw.blocks.is_empty() {
        return Ok(());
    }
    let base = raw.base_image.load()?.to_rgb8();
    let detections = router.detect_balloons(&base)?;
    pc_detect::router::classify_blocks(&mut raw.blocks, &detections);
    Ok(())
}

/// §16.59 (pending ratification) — apply the lenient rule to `raw.blocks` in place and report
/// what was taken out. Since DK-4 the rule reads each block's STORED kind
/// (`route_classified`, Fable detect-kind ruling 1(b)): no inference here. Reported rects are
/// scaled back to ORIGINAL image coordinates like `RemovedBox` (§2.7, §9.3 step 7). Also
/// returns the routed-out blocks themselves (base space), for the report.
fn route_page(
    original: &Path,
    raw: &mut PageDataRaw,
) -> Result<(RouterAnalytic, Vec<DetectedBlock>), StageError> {
    let blocks_in = raw.blocks.len();
    let mut report = RouterAnalytic {
        path: original.to_path_buf(),
        blocks_in,
        skipped_not_balloon: Vec::new(),
    };
    if blocks_in == 0 {
        return Ok((report, Vec::new()));
    }
    let routed = pc_detect::router::route_classified(std::mem::take(&mut raw.blocks))?;
    raw.blocks = routed.kept;
    let mut routed_out = Vec::with_capacity(routed.skipped_not_balloon.len());
    report.skipped_not_balloon = routed
        .skipped_not_balloon
        .into_iter()
        .map(|skipped| {
            let rect = pc_preprocess::scale_to_original(skipped.block.rect, raw.scale);
            routed_out.push(skipped.block);
            SkippedNotBalloon {
                rect,
                tb: skipped.tb,
                tf: skipped.tf,
            }
        })
        .collect();
    Ok((report, routed_out))
}

/// detect-kind (DK-4, ratification pending; Fable detect-kind ruling 2) — the report rows of
/// one page (or strip segment), in reading order, rects in ORIGINAL coordinates of that image:
///   * cleaned rows = this run's own final text boxes (`page.text_boxes`, what `#clean.json`
///     holds and what is masked), kind joined over EVERY classified block of the page;
///   * under lenient, routed-out rows = `PreprocessStage::run` over the routed-out blocks
///     ALONE (same config and OCR factory, so size filter, merge, padding and blacklist treat
///     them as if they had been cleaned), kind joined over those blocks only, so always
///     `free_text`; nothing of that run is cached or reaches `#clean.json`.
///
/// Accepted limitation (maintainer, 2026-12-13, quoted in Fable's ruling addendum): because the
/// two lists are preprocessed separately, under lenient this box list can differ from the
/// `off`/`ocr` box list where a free-text block and a kept block contain each other's centres;
/// clean's masks are unaffected. No machinery forces the lists equal.
///
/// Order: one reading-order sort over both lists (§9.3 step 6's key and direction, the page
/// language taken from the cleaned page, or from the routed-out page when nothing is cleaned);
/// stable, so equal keys keep cleaned rows first. Text: one [`crate::report::read_box_text`]
/// per row, read from the BASE image.
fn report_rows_for_page(
    page: &PageData,
    classified_blocks: &[DetectedBlock],
    routed_out: Vec<DetectedBlock>,
    options: &PipelineOptions,
    factory: &dyn pc_ocr::OcrEngineFactory,
) -> Result<Vec<ReportRow>, StageError> {
    let config = &options.profile.preprocessor;
    let mut page_language = page.page_language;
    let mut entries: Vec<(TextBox, &[DetectedBlock])> = page
        .text_boxes
        .iter()
        .map(|text_box| (text_box.clone(), classified_blocks))
        .collect();
    if !routed_out.is_empty() {
        let routed_page = PreprocessStage::run(
            PreprocessInput {
                schema_version: pc_core::SCHEMA_VERSION,
                page: PageDataRaw {
                    schema_version: page.schema_version,
                    original_path: page.original_path.clone(),
                    base_image: page.base_image.clone(),
                    raw_mask: page.raw_mask.clone(),
                    scale: page.scale,
                    image_size: page.image_size,
                    blocks: routed_out.clone(),
                },
                config: config.clone(),
                performing_ocr: options.performing_ocr,
            },
            Some(factory),
        )?
        .page;
        if page.text_boxes.is_empty() {
            page_language = routed_page.page_language;
        }
        entries.extend(
            routed_page
                .text_boxes
                .iter()
                .map(|text_box| (text_box.clone(), routed_out.as_slice())),
        );
    }
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let right_to_left = pc_preprocess::is_right_to_left(config.reading_order, page_language);
    entries.sort_by(|(a, _), (b, _)| {
        pc_preprocess::sort_key(a.rect, right_to_left)
            .total_cmp(&pc_preprocess::sort_key(b.rect, right_to_left))
    });

    // One base-image load for every read of this page.
    let read_page = PageDataRaw {
        schema_version: page.schema_version,
        original_path: page.original_path.clone(),
        base_image: ImageHandle::from_memory(page.base_image.load()?.as_ref().clone()),
        raw_mask: page.raw_mask.clone(),
        scale: page.scale,
        image_size: page.image_size,
        blocks: Vec::new(),
    };
    entries
        .iter()
        .map(|(text_box, blocks)| {
            let text = crate::report::read_box_text(text_box, &read_page, config, factory)?;
            crate::report::report_row(text_box, blocks, page.scale, text)
        })
        .collect()
}

/// §16.59 (pending ratification), Fable ruling §6(c): a page whose every detected block was
/// routed out becomes the ordinary `Skipped { NoTextDetected }` (the closed `SkipReason` set
/// is not extended), and a skipped page's analytics are never printed — so this WARN is the
/// only place that page's dropped blocks are reported.
fn warn_if_every_block_was_routed_out(original: &Path, analytics: &ImageAnalytics) {
    if let Some(router) = &analytics.router {
        let skipped = router.skipped_not_balloon.len();
        if router.blocks_in > 0 && skipped == router.blocks_in {
            tracing::warn!(
                "balloon router: all {skipped} detected blocks on `{}` were routed out as \
                 non-balloon text; the page is exported untouched and reported as \
                 \"no text detected\"",
                original.display()
            );
        }
    }
}

/// spec §4.3 — run all five stages for one image, exporting that image's own outputs.
///
/// This is the non-split path (and the per-image path a caller who has already handled
/// splitting uses). §16.14 item 1 puts the long-strip branch **above** it, in
/// [`process_image_with_splitting`]; `process_image` itself is unchanged.
///
/// Contract (each clause is a frozen test):
///   1. Everything [`run_stages`] guarantees.
///   2. `ExportInput.denoising_enabled` carries `options.denoising_enabled()`
///      (§16.12 item 5).
///   3. A page whose `PageData::text_boxes` is empty still exports, and the outcome is
///      `Skipped { NoTextDetected, files_written }` (§5.6, §16.12 item 12).
///   4. The returned `ImageOutcome::Failed.step` names the stage that actually failed.
///   5. No `catch_unwind` here — that is [`crate::batch`]'s boundary (§5.2).
///   6. An input whose suffix is not in [`crate::discovery::SUPPORTED_INPUT_SUFFIXES`] is
///      `Skipped { UnsupportedFormat, files_written: [] }` — §5.1/§5.6 make an unsupported
///      format a graceful skip, so one stray non-image file among named inputs must not
///      turn an otherwise-successful batch into exit code 2. This is the per-image
///      boundary `crate::discovery::expand_inputs` defers to for explicitly named files.
///   7. With `options.performing_ocr` (`panel-ocr ocr`, §13.1) the chain stops after
///      preprocessing and **nothing is exported**: the run's only product is the report
///      `pc-cli` renders -- from `ImageAnalytics::ocr` without a sink (`--format txt`), or from
///      the rows recorded into `ctx.report` (task SD-3, `--format csv`).
pub fn process_image(
    original: &Path,
    options: &PipelineOptions,
    ctx: &PipelineCtx<'_>,
) -> ImageOutcome {
    let original_buf = original.to_path_buf();
    if !crate::discovery::is_supported_input(original) {
        return ImageOutcome::Skipped {
            original: original_buf,
            reason: SkipReason::UnsupportedFormat {
                suffix: crate::discovery::input_suffix(original),
            },
            files_written: Vec::new(),
        };
    }
    warn_on_implied_skips(options);

    let cache = match prepare_cache(original, options) {
        Ok(cache) => cache,
        Err((step, error)) => return failed(original_buf, step, error),
    };

    let chain = match run_stages(original, cache.as_ref(), options, ctx) {
        Ok(chain) => chain,
        Err((step, PipelineError::Stage(error))) => return failed(original_buf, step, error),
        Err((step, PipelineError::RunFatal(error))) => return run_fatal(original_buf, step, error),
    };

    if options.performing_ocr {
        // Task SD-3: an `ocr` run exports nothing, so its rows are recorded here, whatever
        // `outcome_for` makes of the page (a page with no box records an empty row list).
        record_report(ctx, &original_buf, chain.report);
        return outcome_for(original_buf, chain.no_text, Vec::new(), chain.analytics);
    }

    let files_written = match export_once(&original_buf, chain.sources, options) {
        Ok(files_written) => files_written,
        Err((step, error)) => return failed(original_buf, step, error),
    };

    // detect-kind (DK-4): recorded only once the page exported, whatever `outcome_for` makes of
    // it -- a `Skipped { NoTextDetected }` page (e.g. every block routed out) still lists its
    // rows, because a skipped outcome carries no analytics.
    record_report(ctx, &original_buf, chain.report);
    outcome_for(original_buf, chain.no_text, files_written, chain.analytics)
}

/// detect-kind (DK-4) — hand one exported page's rows to the report sink, if both exist.
fn record_report(ctx: &PipelineCtx<'_>, original: &Path, rows: Option<Vec<ReportRow>>) {
    if let (Some(sink), Some(rows)) = (ctx.report, rows) {
        sink.record(PageReport {
            original: original.to_path_buf(),
            rows,
        });
    }
}

/// spec §4.3's `[split?]` box + §13 row 26 — the **entry point a batch uses**.
///
/// §16.14 item 1: `general.split_long_strips` is on by default, so this branch (not
/// [`process_image`]) is what `crate::batch` calls. A qualifying long strip is cut into
/// segments *before* stage 1, every segment runs [`run_stages`] against its own cache
/// entry, and [`crate::strip::merged_strip_export`] stitches and exports **once** — so the
/// batch summary still shows exactly one row per ORIGINAL input file.
///
/// Task SD-5 (shared detect, E-S1; ratification pending): an `ocr` run (`options.performing_ocr`)
/// takes the SAME split — same gate, same plan, same segment files, so the same detect-store
/// entries as `clean` — minus the export: each segment's report rows are shifted into the
/// ORIGINAL strip's coordinates and recorded once for the strip, the segment analytics are
/// merged by [`merge_analytics`] (the `--format txt` path reads them), and nothing is stitched
/// or exported. Rows are in strip coordinates whatever `general.merge_after_split` says, because
/// that key only decides how `clean` exports.
///
/// Splitting is not attempted (and the call is a plain [`process_image`]) — for `clean` and
/// `ocr` alike — when:
///   * `general.split_long_strips` is false, or the image fails §16.6 item 8's aspect
///     gate / plans to a single segment;
///   * `options.checkpointing == Checkpointing::Memory` — segments must be materialised
///     to be handed to five stages and stitched, and Memory mode writes nothing (§4.1).
///     Because that combination is reachable from a default-on config key, it logs a
///     `WARN` rather than silently no-oping;
///   * `options.start_step() != Step::Detect` — a resumed run's cache entries belong to
///     the segments of the earlier run, and re-planning would orphan them. Also a `WARN`.
pub fn process_image_with_splitting(
    original: &Path,
    options: &PipelineOptions,
    ctx: &PipelineCtx<'_>,
) -> ImageOutcome {
    let original_buf = original.to_path_buf();
    let general = &options.profile.general;

    if !general.split_long_strips {
        return process_image(original, options, ctx);
    }
    // Cheap header-only probe: never decode the image twice just to answer the gate.
    let Ok(size) = image::image_dimensions(original) else {
        // Not a decodable image — let `process_image` report the real error.
        return process_image(original, options, ctx);
    };
    if !crate::strip::should_split(size, general) {
        return process_image(original, options, ctx);
    }
    if options.checkpointing == Checkpointing::Memory {
        tracing::warn!(
            image = %original.display(),
            "general.split_long_strips is on but long-strip splitting needs the cache; \
             processing this strip as a single page (drop --no-cache to enable splitting)"
        );
        return process_image(original, options, ctx);
    }
    if options.start_step() != Step::Detect {
        tracing::warn!(
            image = %original.display(),
            "general.split_long_strips is on but a resumed run reuses the earlier run's \
             segments; processing this strip as a single page"
        );
        return process_image(original, options, ctx);
    }

    warn_on_implied_skips(options);
    let cache = match prepare_cache(original, options) {
        Ok(Some(cache)) => cache,
        Ok(None) => return process_image(original, options, ctx),
        Err((step, error)) => return failed(original_buf, step, error),
    };

    let manifest = match crate::strip::plan_and_write_segments(original, &cache, general) {
        // §16.6 item 8: a plan with no split rows is an ordinary page after all.
        Ok(None) => return process_image(original, options, ctx),
        Ok(Some(manifest)) => manifest,
        Err(error) => return failed(original_buf, Step::Detect, error),
    };

    let mut segment_sources = Vec::with_capacity(manifest.segments.len());
    let mut analytics = ImageAnalytics::default();
    let mut no_text = true;
    let mut any_eligible = false;
    // detect-kind (DK-4): the strip's report rows, in STRIP coordinates (each segment's rows
    // shifted down by the row the segment starts at), recorded once after the merged export
    // (or, on an `ocr` run, once after the last segment: task SD-5).
    let mut strip_rows: Option<Vec<ReportRow>> = None;
    for (index, segment) in manifest.segments.iter().enumerate() {
        let segment_top = match index {
            0 => 0,
            _ => manifest.split_rows[index - 1],
        };
        let segment_cache = CachePaths::discover(&options.cache_dir, segment)
            .ok()
            .flatten()
            .unwrap_or_else(|| CachePaths::new(segment, &options.cache_dir));
        match run_stages(segment, Some(&segment_cache), options, ctx) {
            Ok(chain) => {
                no_text &= chain.no_text;
                merge_analytics(&mut analytics, chain.analytics, &original_buf);
                if let Some(rows) = chain.report {
                    strip_rows
                        .get_or_insert_with(Vec::new)
                        .extend(rows.into_iter().map(|row| shift_row_down(row, segment_top)));
                }
                if options.performing_ocr {
                    // Task SD-5: `run_stages` stopped after preprocessing; there is nothing to
                    // stitch, so no export source (nor an inpaint placeholder) is built.
                    continue;
                }
                let mut sources = chain.sources;
                if sources.inpainted.is_some() {
                    any_eligible = true;
                }
                if sources.inpainted.is_none()
                    && options.profile.inpainter.inpainting_enabled
                    && general.merge_after_split
                {
                    // An ineligible segment still occupies its stitched cleaned span, but
                    // must not receive a synthetic L6 cache artifact.
                    sources.inpainted = sources.denoised.clone().or_else(|| sources.masked.clone());
                    let dimensions = image::image_dimensions(segment).map_err(|error| {
                        failed(
                            original_buf.clone(),
                            Step::Export,
                            StageError::Io {
                                path: segment.clone(),
                                source: std::io::Error::other(error),
                            },
                        )
                    });
                    let dimensions = match dimensions {
                        Ok(dimensions) => dimensions,
                        Err(outcome) => return outcome,
                    };
                    sources.inpainted_mask =
                        Some(ImageHandle::from_memory(image::DynamicImage::ImageRgba8(
                            image::RgbaImage::new(dimensions.0, dimensions.1),
                        )));
                }
                segment_sources.push(sources);
            }
            Err((step, PipelineError::Stage(error))) => return failed(original_buf, step, error),
            Err((step, PipelineError::RunFatal(error))) => {
                return run_fatal(original_buf, step, error)
            }
        }
    }

    if options.performing_ocr {
        // Task SD-5: an `ocr` strip exports nothing (§13.1); its rows, already in the original
        // strip's coordinates, are recorded once for the strip, as `process_image` records an
        // `ocr` page's, whatever `outcome_for` makes of it.
        record_report(ctx, &original_buf, strip_rows);
        return outcome_for(original_buf, no_text, Vec::new(), analytics);
    }

    let export_options = if any_eligible {
        options.clone()
    } else {
        // Do not manufacture original-strip L6 artifacts when every segment was
        // ineligible; remove the temporary fallback sources before stitching.
        for sources in &mut segment_sources {
            sources.inpainted = None;
            sources.inpainted_mask = None;
        }
        let mut options = options.clone();
        options.profile.inpainter.inpainting_enabled = false;
        options
    };
    match crate::strip::merged_strip_export(&manifest, &segment_sources, &export_options) {
        Ok(output) => {
            record_report(ctx, &original_buf, strip_rows);
            outcome_for(original_buf, no_text, output.files_written, analytics)
        }
        Err(error) => failed(original_buf, Step::Export, error),
    }
}

/// detect-kind (DK-4) — a segment's report row moved into the strip's coordinates: a segment
/// starting at strip row `top` is cut out of the original strip at that row, so its original
/// coordinates shift by exactly `top` in y. Unlike `OcrAnalytic.removed`, which stays
/// segment-local (§16.59 item 5).
fn shift_row_down(mut row: ReportRow, top: u32) -> ReportRow {
    let top = i32::try_from(top).unwrap_or(i32::MAX);
    row.rect.y1 = row.rect.y1.saturating_add(top);
    row.rect.y2 = row.rect.y2.saturating_add(top);
    row
}

/// §16.12 item 6's `WARN`, hoisted so both entry points emit it exactly once.
fn warn_on_implied_skips(options: &PipelineOptions) {
    if options.skips.implies_more() {
        tracing::warn!("normalising skip flags so resumed stages have their predecessors");
    }
}

/// [`cache_paths_for`] plus the `mkdir -p` both entry points need.
fn prepare_cache(
    original: &Path,
    options: &PipelineOptions,
) -> Result<Option<CachePaths>, (Step, StageError)> {
    let cache =
        cache_paths_for(original, options).map_err(|error| (options.start_step(), error))?;
    if let Some(cache) = cache.as_ref() {
        std::fs::create_dir_all(cache.cache_dir()).map_err(|source| {
            (
                options.start_step(),
                StageError::Io {
                    path: cache.cache_dir().to_path_buf(),
                    source,
                },
            )
        })?;
    }
    Ok(cache)
}

/// The single `pc_export::run` call of the non-split path (§16.11 item 1 owns the
/// destination rules; the pipeline only supplies `export_path` and `output_dir`).
fn export_once(
    original: &Path,
    sources: ExportSources,
    options: &PipelineOptions,
) -> Result<Vec<PathBuf>, (Step, StageError)> {
    ExportStage::run(
        ExportInput {
            schema_version: pc_core::SCHEMA_VERSION,
            original_path: original.to_path_buf(),
            export_path: original.to_path_buf(),
            output_dir: options.output_dir.clone(),
            outputs: options.requested_outputs(),
            sources,
            preferred_file_type: options.profile.general.cleaned_suffix(),
            preferred_mask_file_type: options.profile.general.preferred_mask_file_type.clone(),
            denoising_enabled: options.denoising_enabled(),
            inpainting_enabled: options.profile.inpainter.inpainting_enabled,
        },
        (),
    )
    .map(|output| output.files_written)
    .map_err(|error| (Step::Export, error))
}

/// §5.6 / §16.12 item 12 — one `ImageOutcome` per ORIGINAL input file.
fn outcome_for(
    original: PathBuf,
    no_text: bool,
    files_written: Vec<PathBuf>,
    analytics: ImageAnalytics,
) -> ImageOutcome {
    if no_text {
        warn_if_every_block_was_routed_out(&original, &analytics);
        ImageOutcome::Skipped {
            original,
            reason: SkipReason::NoTextDetected,
            files_written,
        }
    } else {
        ImageOutcome::Completed {
            original,
            files_written,
            analytics: Box::new(analytics),
        }
    }
}

/// §16.14 item 2 — collapse one segment's analytics into the strip's.
///
/// The per-page singletons accumulate (counts add, σ lists concatenate) and every `path`
/// is rewritten to the ORIGINAL strip, so the analytics printout has one row per user
/// input rather than one per segment.
fn merge_analytics(into: &mut ImageAnalytics, segment: ImageAnalytics, original: &Path) {
    if let Some(detect) = segment.detect {
        let total = into.detect.get_or_insert(pc_core::DetectAnalytic {
            path: original.to_path_buf(),
            blocks_detected: 0,
            blocks_kept: 0,
        });
        total.blocks_detected += detect.blocks_detected;
        total.blocks_kept += detect.blocks_kept;
    }
    if let Some(ocr) = segment.ocr {
        let total = into.ocr.get_or_insert(pc_core::OcrAnalytic {
            path: original.to_path_buf(),
            num_boxes: 0,
            box_areas_ocred: Vec::new(),
            box_areas_removed: Vec::new(),
            removed: Vec::new(),
        });
        total.num_boxes += ocr.num_boxes;
        total.box_areas_ocred.extend(ocr.box_areas_ocred);
        total.box_areas_removed.extend(ocr.box_areas_removed);
        total.removed.extend(ocr.removed);
    }
    for mut fitting in segment.mask_fitting {
        fitting.path = original.to_path_buf();
        into.mask_fitting.push(fitting);
    }
    if let Some(denoise) = segment.denoise {
        let total = into.denoise.get_or_insert(pc_core::DenoiseAnalytic {
            path: original.to_path_buf(),
            std_deviations: Vec::new(),
            boxes_denoised: 0,
        });
        total.std_deviations.extend(denoise.std_deviations);
        total.boxes_denoised += denoise.boxes_denoised;
    }
    // §16.59 (pending ratification): counts add, skipped lists concatenate in segment order;
    // the skipped rects stay segment-local, as `OcrAnalytic.removed` already does.
    if let Some(router) = segment.router {
        let total = into.router.get_or_insert(RouterAnalytic {
            path: original.to_path_buf(),
            blocks_in: 0,
            skipped_not_balloon: Vec::new(),
        });
        total.blocks_in += router.blocks_in;
        total.skipped_not_balloon.extend(router.skipped_not_balloon);
    }
}

fn failed(original: PathBuf, step: Step, error: StageError) -> ImageOutcome {
    ImageOutcome::Failed {
        original,
        step,
        error,
    }
}

fn run_fatal(original: PathBuf, step: Step, error: StageError) -> ImageOutcome {
    ImageOutcome::RunFatal {
        original,
        step,
        error,
    }
}

fn cached_mask_output(
    cache: &CachePaths,
    mask_data: pc_core::MaskData,
    extract_text: bool,
) -> MaskOutput {
    let text_path = cache.for_output(Output::IsolatedText);
    MaskOutput {
        combined_mask: mask_data.combined_mask.clone(),
        cleaned: ImageHandle::from_path(cache.for_output(Output::MaskedOutput)),
        text_layer: (extract_text && text_path.exists()).then(|| ImageHandle::from_path(text_path)),
        mask_data,
        analytics: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pc_core::{OcrAnalytic, Rect, RemovedBox};

    /// An `OcrAnalytic` carrying the two fields these tests vary. `num_boxes` is §16.8
    /// item 11's "number of tight boxes at entry to step 7 (pre-removal)"; `removed` is
    /// the post-OCR survivor list §16.34 item 2 explicitly refuses to key the skip
    /// decision on.
    fn analytic(num_boxes: usize, removed: Vec<RemovedBox>) -> OcrAnalytic {
        OcrAnalytic {
            path: PathBuf::from("page01.png"),
            num_boxes,
            box_areas_ocred: Vec::new(),
            box_areas_removed: Vec::new(),
            removed,
        }
    }

    fn a_removed_box() -> RemovedBox {
        RemovedBox {
            text: "ハロー".to_string(),
            rect: Rect::new(18, 18, 85, 62),
        }
    }

    /// §16.34 item 2 — the whole truth table of `no_text_for`, one row per line, each
    /// expectation transcribed from item 2's doc comment rather than computed from the
    /// function:
    ///
    /// | `performing_ocr` | `text_boxes_empty` | `ocr`             | expected | why (§16.34 item 2) |
    /// |---|---|---|---|---|
    /// | `false` | `true`  | `None`            | `true`  | `clean`, unchanged: §5 item 6's trigger |
    /// | `false` | `true`  | `Some{num_boxes:2}` | `true` | `clean` **control**: the OCR filter discarded every box, so the page has nothing to mask and is still a skip — the predicate must not key off `ocr` being `Some` |
    /// | `false` | `false` | `None`            | `false` | `clean`, boxes survive |
    /// | `false` | `false` | `Some{num_boxes:2}` | `false` | same, with an analytic present |
    /// | `true`  | `true`  | `Some{num_boxes:2}` | `false` | the defect row: §15's overrides emptied `text_boxes` by design, and 2 boxes entered step 7 |
    /// | `true`  | `true`  | `Some{num_boxes:0}` | `true`  | the `ocr` path genuinely saw no boxes |
    /// | `true`  | `true`  | `None`            | `true`  | the fallback arm: the pass never ran, so `text_boxes` is still the whole population |
    ///
    /// The `(false, false, _)` row of item 2's enumeration is expanded into both of its
    /// `ocr` instantiations, which is strictly stronger than the single `_` row.
    ///
    /// What turns this red: reverting the call site to `text_boxes.is_empty()` fails row 5;
    /// dropping the `performing_ocr` guard (keying on `ocr.is_some()` alone) fails row 2;
    /// matching `(true, None)` to `false` fails row 7.
    #[test]
    fn no_text_for_matches_the_truth_table_declared_in_16_34_item_2() {
        // clean path (`performing_ocr == false`): `text_boxes_empty` decides, alone.
        assert!(
            no_text_for(false, true, None),
            "row 1: clean + empty text_boxes is §5 item 6's skip"
        );
        assert!(
            no_text_for(false, true, Some(&analytic(2, Vec::new()))),
            "row 2: clean + every box OCR-filtered away is still a skip (the control)"
        );
        assert!(
            !no_text_for(false, false, None),
            "row 3: clean + surviving boxes is not a skip"
        );
        assert!(
            !no_text_for(false, false, Some(&analytic(2, Vec::new()))),
            "row 4: clean + surviving boxes is not a skip, analytic or not"
        );

        // report path (`performing_ocr == true`): `OcrAnalytic::num_boxes` decides when an
        // analytic exists, and `text_boxes_empty` decides when it does not.
        assert!(
            !no_text_for(true, true, Some(&analytic(2, vec![a_removed_box()]))),
            "row 5: the defect — 2 boxes entered step 7, so the page HAS text"
        );
        assert!(
            no_text_for(true, true, Some(&analytic(0, Vec::new()))),
            "row 6: the ocr path saw zero boxes"
        );
        assert!(
            no_text_for(true, true, None),
            "row 7: no analytic — fall back to the clean reading of text_boxes"
        );
    }

    /// §16.34 item 2's *rejected candidate*, pinned so it cannot be reintroduced: gating on
    /// `ocr.removed.is_empty()` instead of `ocr.num_boxes == 0` "would report an OCR
    /// **failure** as an **absence**".
    ///
    /// Both `removed` shapes are pinned to a hard-coded expectation rather than to each
    /// other (a `f(a) == f(b)` pair would also hold for a predicate that returned the same
    /// wrong value twice — cookbook rule 1). The `num_boxes == 0` row carries a non-empty
    /// `removed`, a shape the pipeline never produces, asserted only to prove the predicate
    /// ignores that field in the other direction too.
    ///
    /// What turns this red: implementing the rejected `removed.is_empty()` predicate — it
    /// flips rows 1 and 3 below.
    #[test]
    fn no_text_for_ignores_the_removed_list_and_reads_num_boxes_only() {
        assert!(
            !no_text_for(true, true, Some(&analytic(2, Vec::new()))),
            "an all-boxes-failed-OCR page (num_boxes 2, removed []) has text, not absence"
        );
        assert!(
            !no_text_for(true, true, Some(&analytic(2, vec![a_removed_box()]))),
            "the same num_boxes with a populated removed list reads the same way"
        );
        assert!(
            no_text_for(true, true, Some(&analytic(0, vec![a_removed_box()]))),
            "num_boxes == 0 reads as no-text regardless of removed"
        );
    }
}
