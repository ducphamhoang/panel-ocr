//! spec §13.1 — the `clap` surface. Fresh and idiomatic, with no docopt compatibility
//! (decisions doc #6).
//!
//! Fully pinned; implemented, not stubbed. §1 rule 3: nothing here does any work beyond
//! parsing and validating what the user typed.

use clap::{ArgAction, Args, Parser, Subcommand, ValueEnum};
use pc_pipeline::{SaveOnly, SkipFlags};
use std::path::PathBuf;
use std::str::FromStr;

#[derive(Debug, Parser)]
#[command(
    name = "panel-ocr",
    version,
    about = "Detect and clean text bubbles in manga/comic pages",
    propagate_version = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,

    /// Increase log verbosity (repeatable): -v info, -vv debug, -vvv trace.
    #[arg(short = 'v', long = "verbose", global = true, action = ArgAction::Count)]
    pub verbose: u8,

    /// Log errors only.
    #[arg(short = 'q', long, global = true, conflicts_with = "verbose")]
    pub quiet: bool,
}

/// The `after_help` of `clean` and `ocr` (fix round 1, review F2): the startup model check
/// (`crate::models::ensure_required_models_at_startup`), its `[y/N]` prompt (2026-12-15) and its
/// skip switch (`crate::models::SKIP_MODEL_CHECK_ENV`).
const STARTUP_MODEL_CHECK_HELP: &str = "Models: a run with the default `--detector onnx` first \
checks the five required models (detector, OCR encoder and decoder, LaMa inpainter, balloon \
router). If any is missing or broken (about 932 MB in total on the first run), it asks \
`Download now? [y/N]` on an interactive terminal and downloads them only on `y`; without a \
terminal (a script, a pipe), or with the CI environment variable set (other than 0 or false), it \
does not ask, downloads nothing and stops. `panel-ocr models download` fetches them ahead of \
time. Set PANEL_OCR_SKIP_MODEL_CHECK=1 to skip the check (a missing model then stops the run only \
when it is read).";

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Clean pages: detect → preprocess → mask → denoise → export.
    #[command(after_help = STARTUP_MODEL_CHECK_HELP)]
    Clean(CleanArgs),
    /// Run OCR over the detected boxes and write a CSV/TXT report. The CSV (the default) lists
    /// every detected box with a `kind` column (`balloon` / `free_text`) and needs the balloon
    /// router model (a required model, fetched by `panel-ocr models download` or, after a yes, by
    /// the startup check); `--format txt` does not.
    #[command(after_help = STARTUP_MODEL_CHECK_HELP)]
    Ocr(OcrArgs),
    /// Inpaint a user-supplied mask over an image directly — no cache/uuid state (spec-adjacent,
    /// not part of the `clean` pipeline's five stages).
    Inpaint(InpaintArgs),
    /// Run the text detector over an already-cleaned image and report residual text it still
    /// finds. Non-gating diagnostic: reports numbers, never fails the process on detections.
    ResidualCheck(ResidualCheckArgs),
    /// Inspect and manage profiles.
    Profile {
        #[command(subcommand)]
        command: ProfileCommand,
    },
    /// Inspect and clear the cache.
    Cache {
        #[command(subcommand)]
        command: CacheCommand,
    },
    /// Manage model files.
    Models {
        #[command(subcommand)]
        command: ModelsCommand,
    },
}

#[derive(Debug, Args)]
pub struct CleanArgs {
    /// Image files and/or directories of images.
    #[arg(required = true, value_name = "PATHS")]
    pub paths: Vec<PathBuf>,

    /// Where exports go. Absolute => used as-is; relative => next to each input.
    #[arg(long, value_name = "DIR", default_value = "cleaned")]
    pub output_dir: PathBuf,

    /// A profile name from the app config.
    #[arg(long, value_name = "NAME", conflicts_with = "profile_path")]
    pub profile: Option<String>,
    /// A profile TOML file, bypassing the app config.
    #[arg(long, value_name = "FILE")]
    pub profile_path: Option<PathBuf>,

    /// Load `#raw.json` from the cache instead of running detection.
    #[arg(long)]
    pub skip_text_detection: bool,
    /// Load `#clean.json` from the cache instead of running preprocessing.
    #[arg(long)]
    pub skip_preprocess: bool,
    /// Load `#mask_data.json` from the cache instead of running masking.
    #[arg(long)]
    pub skip_mask: bool,
    /// Disable denoising entirely (spec §16.12 item 5 — this one is *disable*, not
    /// *load from cache*).
    #[arg(long)]
    pub skip_denoise: bool,

    /// Disable inpainting entirely (spec §16.38 item 16(e) — this one is *disable*, not
    /// *load from cache*).
    #[arg(long)]
    pub skip_inpaint: bool,

    /// Write only the cleaned image.
    #[arg(long, group = "save_only")]
    pub save_only_cleaned: bool,
    /// Write only the mask image.
    #[arg(long, group = "save_only")]
    pub save_only_mask: bool,
    /// Write only the isolated-text image.
    #[arg(long, group = "save_only", requires = "extract_text")]
    pub save_only_text: bool,

    /// Also produce the isolated text layer (`_text.png`).
    #[arg(long)]
    pub extract_text: bool,

    /// Keep the debug mask artifacts (`_box_mask`, `_cut_mask`, `_with_masks`).
    #[arg(long, conflicts_with = "no_cache")]
    pub cache_masks: bool,
    /// Do not delete the cache directory when the run finishes.
    #[arg(long, conflicts_with = "no_cache")]
    pub keep_cache: bool,
    /// Never touch the cache: a single image runs entirely in memory (spec §4.1).
    #[arg(long)]
    pub no_cache: bool,

    /// Abort on the first failed image instead of isolating it (spec §5.4).
    #[arg(long)]
    pub fail_fast: bool,

    /// Worker threads; 0 or omitted uses the profile's `general.max_threads`.
    #[arg(long, value_name = "N")]
    pub threads: Option<usize>,

    /// Override the detector model file.
    #[arg(long, value_name = "FILE")]
    pub model_path: Option<PathBuf>,

    /// Suppress the per-stage analytics tables.
    #[arg(long)]
    pub hide_analytics: bool,

    /// Detector backend (spec §16.12 items 2 and 21). Hidden: `onnx` is the documented
    /// default and is available when pc-cli is built with its non-default `onnx` feature.
    #[arg(long, value_name = "SPEC", default_value = "onnx", hide = true)]
    pub detector: DetectorSpec,

    /// Cache directory override (spec §16.12 item 21).
    #[arg(long, value_name = "DIR", hide = true)]
    pub cache_dir: Option<PathBuf>,
}

impl CleanArgs {
    /// spec §16.12 item 16 — at most one category narrowing.
    pub fn save_only(&self) -> Option<SaveOnly> {
        if self.save_only_cleaned {
            Some(SaveOnly::Cleaned)
        } else if self.save_only_mask {
            Some(SaveOnly::Mask)
        } else if self.save_only_text {
            Some(SaveOnly::Text)
        } else {
            None
        }
    }

    /// The raw flags, **before** §16.12 item 6's prefix normalisation (the pipeline
    /// normalises and warns).
    pub fn skip_flags(&self) -> SkipFlags {
        SkipFlags {
            text_detection: self.skip_text_detection,
            preprocess: self.skip_preprocess,
            mask: self.skip_mask,
            denoise: self.skip_denoise,
        }
    }
}

#[derive(Debug, Args)]
pub struct OcrArgs {
    #[arg(required = true, value_name = "PATHS")]
    pub paths: Vec<PathBuf>,

    /// `csv`: `filename,startx,starty,endx,endy,text,kind`, one row per detected box; needs the
    /// balloon router model (a required model, `panel-ocr models download`) for `kind`. `txt`:
    /// the recognised text per file; needs no router.
    #[arg(long, value_enum, default_value_t = ReportFormatArg::Csv)]
    pub format: ReportFormatArg,

    /// Write the report here instead of to stdout.
    #[arg(long, value_name = "FILE")]
    pub output: Option<PathBuf>,

    #[arg(long, value_name = "NAME", conflicts_with = "profile_path")]
    pub profile: Option<String>,
    #[arg(long, value_name = "FILE")]
    pub profile_path: Option<PathBuf>,

    #[arg(long, value_name = "SPEC", default_value = "onnx", hide = true)]
    pub detector: DetectorSpec,

    #[arg(long, value_name = "DIR", hide = true)]
    pub cache_dir: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct InpaintArgs {
    /// The image to inpaint.
    #[arg(required = true, value_name = "IMAGE")]
    pub image: PathBuf,

    /// RGBA PNG the same pixel dimensions as IMAGE. Alpha > 0 marks a painted pixel;
    /// RGB is ignored. Disjoint painted blobs become separate inpaint regions.
    #[arg(long, value_name = "FILE")]
    pub mask: PathBuf,

    /// Where to write the inpainted result (format inferred from the extension; use `.png`).
    #[arg(long, value_name = "FILE")]
    pub output: PathBuf,

    #[arg(long, value_name = "NAME", conflicts_with = "profile_path")]
    pub profile: Option<String>,
    #[arg(long, value_name = "FILE")]
    pub profile_path: Option<PathBuf>,

    /// Override the LaMa inpainting model file (bypasses the managed cache and its digest
    /// check, same latitude `clean --model-path` gives the detector).
    #[arg(long, value_name = "FILE")]
    pub model_path: Option<PathBuf>,

    /// Cache directory override — used only to locate/download the managed LaMa model,
    /// never for pipeline checkpoints (this command has none). Hidden like `clean`'s.
    #[arg(long, value_name = "DIR", hide = true)]
    pub cache_dir: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct ResidualCheckArgs {
    /// The already-cleaned image to check for residual detected text.
    #[arg(required = true, value_name = "IMAGE")]
    pub image: PathBuf,

    /// RGBA PNG the same pixel dimensions as IMAGE. Alpha > 0 marks the region that was
    /// supposed to be erased; only confident blocks overlapping a masked pixel count as
    /// residual. Omit to check the whole image.
    #[arg(long, value_name = "FILE")]
    pub mask: Option<PathBuf>,

    /// Minimum detector confidence for a block to count as residual text found.
    #[arg(long, value_name = "F32")]
    pub threshold: Option<f32>,

    /// Report format: `text` (default, human-readable) or `json` (for automated aggregation).
    #[arg(long, value_enum, default_value_t = ResidualFormat::Text)]
    pub format: ResidualFormat,

    /// Write the report here instead of to stdout.
    #[arg(long, value_name = "FILE")]
    pub output: Option<PathBuf>,

    /// Detector backend. Hidden: `onnx` is the documented default and is available when
    /// pc-cli is built with its non-default `onnx` feature.
    #[arg(long, value_name = "SPEC", default_value = "onnx", hide = true)]
    pub detector: DetectorSpec,

    #[arg(long, value_name = "NAME", conflicts_with = "profile_path")]
    pub profile: Option<String>,
    #[arg(long, value_name = "FILE")]
    pub profile_path: Option<PathBuf>,

    /// Override the detector model file.
    #[arg(long, value_name = "FILE", hide = true)]
    pub model_path: Option<PathBuf>,

    /// Cache directory override (spec §16.12 item 21).
    #[arg(long, value_name = "DIR", hide = true)]
    pub cache_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ResidualFormat {
    Text,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ReportFormatArg {
    Csv,
    Txt,
}

impl From<ReportFormatArg> for pc_export::ReportFormat {
    fn from(value: ReportFormatArg) -> Self {
        match value {
            ReportFormatArg::Csv => pc_export::ReportFormat::Csv,
            ReportFormatArg::Txt => pc_export::ReportFormat::Txt,
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum ProfileCommand {
    /// Write the default profile to a file.
    New { path: PathBuf },
    /// Print a profile as TOML.
    Show {
        #[arg(long, value_name = "NAME")]
        profile: Option<String>,
        #[arg(long, value_name = "FILE")]
        profile_path: Option<PathBuf>,
    },
    /// List the profiles the app config knows about.
    List,
    /// Validate a profile file.
    Validate { path: PathBuf },
    /// Open a profile in `$EDITOR`.
    Edit {
        #[arg(long, value_name = "NAME")]
        profile: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum CacheCommand {
    /// Report the cache location and size.
    Show {
        /// Cache directory override (spec §16.12 item 21).
        #[arg(long, value_name = "DIR", hide = true)]
        cache_dir: Option<PathBuf>,
    },
    /// Delete cached files: with no flag, the per-image artifacts, the downloaded models and the
    /// detect store.
    Clear {
        /// Delete only the downloaded models (keeps the per-image artifacts and the detect store).
        #[arg(long)]
        models: bool,
        /// Delete only the per-image artifacts and the detect store (keeps the downloaded models).
        #[arg(long)]
        images: bool,
        /// Cache directory override (spec §16.12 item 21).
        #[arg(long, value_name = "DIR", hide = true)]
        cache_dir: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
pub enum ModelsCommand {
    /// Download the required detector/OCR/inpainting/router models into the managed cache, repairing entries with mismatched digests. Requires network access; 931,568,442 bytes in total (~932 MB) across all five required models — detector 95 MB, OCR encoder 343 MB, OCR decoder 117 MB, LaMa inpainter 207 MB, balloon router 168 MB. `clean` and `ocr` run the same check at startup and fetch whatever is missing, so this is only needed to provision ahead of time (e.g. before going offline). No `onnx` feature or ONNX Runtime is required.
    Download {
        /// Cache directory override (spec §16.12 item 21).
        #[arg(long, value_name = "DIR", hide = true)]
        cache_dir: Option<PathBuf>,
        /// Also fetch optional models: the two Latin OCR model files (used only with
        /// `ocr_engine = "latin"`; spec §16.57 items 4 and 10), which a default run does not
        /// need. Spec §13.1 as superseded by §16.38 item 19. Visible on purpose, unlike
        /// `--cache-dir`.
        #[arg(long)]
        include_optional: bool,
    },
    /// Verify model availability and digests without modifying the cache, reporting each model's status. Exits 1 if any required model is missing or if any reported model fails verification, making it useful as a preflight or CI check. No `onnx` feature or ONNX Runtime is required.
    Verify {
        /// Cache directory override (spec §16.12 item 21).
        #[arg(long, value_name = "DIR", hide = true)]
        cache_dir: Option<PathBuf>,
        /// Also report optional models (the two Latin OCR model files, used only with
        /// `ocr_engine = "latin"`). An absent optional model is reported and is not a failure;
        /// a corrupt one still is. Spec §13.1 as superseded by §16.38 item 19.
        #[arg(long)]
        include_optional: bool,
    },
    /// Print where models are looked up.
    Path {
        /// Cache directory override (spec §16.12 item 21).
        #[arg(long, value_name = "DIR", hide = true)]
        cache_dir: Option<PathBuf>,
    },
}

/// spec §16.12 item 2 — `--detector`'s value grammar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetectorSpec {
    /// The real ONNX backend. Not buildable in v1 (tasks D1/D4).
    Onnx,
    /// Zero blocks, blank mask — a page with no detected text (§5.6 still exports it).
    Mock,
    /// `pc-detect`'s `ReplayDetector`, keyed per image stem out of `<DIR>` (§7.2.1).
    Replay(PathBuf),
}

impl FromStr for DetectorSpec {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "onnx" => Ok(DetectorSpec::Onnx),
            "mock" => Ok(DetectorSpec::Mock),
            other => match other.split_once(':') {
                Some(("replay", dir)) if !dir.is_empty() => {
                    Ok(DetectorSpec::Replay(PathBuf::from(dir)))
                }
                _ => Err(format!(
                    "unknown detector `{other}`; expected `onnx`, `mock` or `replay:<DIR>`"
                )),
            },
        }
    }
}

impl std::fmt::Display for DetectorSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DetectorSpec::Onnx => write!(f, "onnx"),
            DetectorSpec::Mock => write!(f, "mock"),
            DetectorSpec::Replay(dir) => write!(f, "replay:{}", dir.display()),
        }
    }
}
