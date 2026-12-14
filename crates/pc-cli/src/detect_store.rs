//! Shared detect, task SD-2 (Fable ruling D1-D4 + grafts G1/G2, 2026-12-13; ratification
//! pending): how `clean` and `ocr` plug `pc_pipeline::detect_store` (SD-1) in.
//!
//! * Location: [`crate::paths::detect_store_dir`] = `{cache_root}/detect-store`, a sibling of the
//!   per-run `images/` directory, so a run's cleanup never removes it.
//! * When ([`store_for`], pure): the detector is wrapped for managed onnx, a model-file override
//!   and `replay:DIR`; never for `mock` (it has no model output worth keeping), never with
//!   `clean --no-cache` ("never touch the cache", whatever the page count) and never in
//!   [`Checkpointing::Memory`]. The router is wrapped whenever a run built one -- a lenient
//!   `clean`, or (task SD-3) every `ocr --format csv` -- under the same two conditions
//!   ([`router_store_enabled`]); `ocr` has no `--no-cache` flag and passes `false`.
//! * Identity (G2, [`detector_identity`]): managed onnx = the pinned
//!   `pc_models::COMIC_TEXT_DETECTOR.sha256`, with NO file read (a hit runs with the model file
//!   absent); override = the sha256 of that file, read once per run; `replay:DIR` = the sha256
//!   over the sorted relative names and bytes of the directory ([`replay_dir_sha256`]) with the
//!   input's file stem folded in per input, because replay output depends on the stem while the
//!   key hashes only the input bytes (two same-bytes inputs with different stems would otherwise
//!   share an entry). `device` = the run's `[general] device`. The router identity is the pinned
//!   digest of the router file the run verified ([`router_identity`]); `clean` and `ocr` verify
//!   the same file, so they share router entries.
//! * Key config: [`DetectKeyConfig::from_profile`] over the run's FINAL profile, the same
//!   `Profile` its `PipelineOptions` carry ([`wrap_detector`] takes that profile).
//! * An identity that cannot be computed (override file or replay directory unreadable) runs the
//!   detector unwrapped with an INFO line; the inner provider then gives its own refusal with its
//!   own declared fatality, exactly as without the store.

use crate::args::DetectorSpec;
use crate::router::RouterModelFile;
use pc_config::Profile;
use pc_core::device::Device;
use pc_core::StageError;
use pc_detect::router::BalloonRouter;
use pc_detect::TextDetector;
use pc_pipeline::detect_store::{
    DetectKeyConfig, DetectStore, ModelIdentity, StoreBackedProvider, StoreBackedRouter,
};
use pc_pipeline::{Checkpointing, DetectorProvider};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Where a wrapped detector's identity comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreSource {
    /// `--detector onnx` with no model override: the pinned managed digest.
    ManagedOnnx,
    /// `--detector onnx` with `--model-path` (or the profile's `model_path`): that file.
    ModelFile(PathBuf),
    /// `--detector replay:DIR`: the directory's content, per input stem.
    ReplayDir(PathBuf),
}

/// The wrap decision (pure). `model_override` is the path that wins for the onnx backend
/// (`--model-path`, else the profile's `[text_detector] model_path`); replay ignores it, as the
/// replay backend does. `no_cache` is `clean`'s `--no-cache` FLAG ("never touch the cache"): it
/// turns the store off even when the run checkpoints to disk, which `select_checkpointing` does
/// for more than one page (SD-2 review F1). `ocr` has no such flag and passes `false`.
pub fn store_for(
    spec: &DetectorSpec,
    model_override: Option<&Path>,
    checkpointing: Checkpointing,
    no_cache: bool,
) -> Option<StoreSource> {
    if no_cache || checkpointing == Checkpointing::Memory {
        return None;
    }
    match spec {
        DetectorSpec::Mock => None,
        DetectorSpec::Onnx => Some(match model_override {
            Some(path) => StoreSource::ModelFile(path.to_path_buf()),
            None => StoreSource::ManagedOnnx,
        }),
        DetectorSpec::Replay(dir) => Some(StoreSource::ReplayDir(dir.clone())),
    }
}

/// Whether a run's router (when it built one: lenient `clean`, or `ocr --format csv` since task
/// SD-3) is wrapped: not with `clean --no-cache`, not in Memory mode (the same rule as the
/// detector, [`store_for`]).
pub fn router_store_enabled(checkpointing: Checkpointing, no_cache: bool) -> bool {
    !no_cache && checkpointing != Checkpointing::Memory
}

/// A detector identity, resolved once per run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetectorIdentity {
    /// The same identity for every input.
    Fixed(ModelIdentity),
    /// Replay: the directory digest, combined with each input's stem.
    Replay { dir_sha256: String, device: String },
}

impl DetectorIdentity {
    /// The identity for one input. `None` only for a replay input with no file stem (the replay
    /// provider refuses such an input itself).
    pub fn for_input(&self, original: &Path) -> Option<ModelIdentity> {
        match self {
            Self::Fixed(identity) => Some(identity.clone()),
            Self::Replay { dir_sha256, device } => {
                let stem = original.file_stem()?.to_string_lossy();
                let digest = Sha256::digest(format!("replay-dir:{dir_sha256}\nstem:{stem}"));
                Some(ModelIdentity {
                    model_sha256: hex(&digest),
                    device: device.clone(),
                })
            }
        }
    }
}

/// G2. Managed onnx reads nothing; a model file is hashed; a replay directory is hashed.
pub fn detector_identity(source: &StoreSource, device: Device) -> Result<DetectorIdentity, String> {
    let device = device.as_str().to_string();
    match source {
        StoreSource::ManagedOnnx => Ok(DetectorIdentity::Fixed(ModelIdentity {
            model_sha256: pc_models::COMIC_TEXT_DETECTOR.sha256.to_string(),
            device,
        })),
        StoreSource::ModelFile(path) => {
            let model_sha256 = pc_models::sha256_hex(path)
                .map_err(|e| format!("cannot hash `{}`: {e}", path.display()))?;
            Ok(DetectorIdentity::Fixed(ModelIdentity {
                model_sha256,
                device,
            }))
        }
        StoreSource::ReplayDir(dir) => Ok(DetectorIdentity::Replay {
            dir_sha256: replay_dir_sha256(dir)
                .map_err(|e| format!("cannot hash `{}`: {e}", dir.display()))?,
            device,
        }),
    }
}

/// sha256 over every file under `dir` (recursively), in the byte order of its relative path with
/// components joined by `/`; per file: the u64-LE length of that name, the name, the u64-LE length
/// of the content, the content. An error if `dir` cannot be read.
pub fn replay_dir_sha256(dir: &Path) -> std::io::Result<String> {
    let mut files = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((path, prefix)) = stack.pop() {
        for entry in std::fs::read_dir(&path)? {
            let entry = entry?;
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if entry.file_type()?.is_dir() {
                stack.push((entry.path(), format!("{name}/")));
            } else {
                files.push((name, entry.path()));
            }
        }
    }
    files.sort();
    let mut hasher = Sha256::new();
    for (name, path) in files {
        let content = std::fs::read(&path)?;
        hasher.update((name.len() as u64).to_le_bytes());
        hasher.update(name.as_bytes());
        hasher.update((content.len() as u64).to_le_bytes());
        hasher.update(&content);
    }
    Ok(hex(&hasher.finalize()))
}

/// The router identity: the digest of the router file the run verified (`clean` or
/// `ocr --format csv`), and the device.
pub fn router_identity(file: &RouterModelFile, device: Device) -> ModelIdentity {
    ModelIdentity {
        model_sha256: file.sha256.to_string(),
        device: device.as_str().to_string(),
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// A [`DetectorProvider`] that asks SD-1's [`StoreBackedProvider`] with the identity of each
/// input (the replay identity depends on the stem).
pub struct CliStoreProvider<'a> {
    inner: &'a dyn DetectorProvider,
    store: DetectStore,
    identity: DetectorIdentity,
    config: DetectKeyConfig,
}

impl DetectorProvider for CliStoreProvider<'_> {
    fn detector_for(&self, original: &Path) -> Result<Arc<dyn TextDetector>, StageError> {
        match self.identity.for_input(original) {
            Some(identity) => {
                StoreBackedProvider::new(self.inner, self.store.clone(), identity, self.config)
                    .detector_for(original)
            }
            None => self.inner.detector_for(original),
        }
    }

    fn failures_are_run_fatal(&self) -> bool {
        self.inner.failures_are_run_fatal()
    }
}

/// Wrap `inner` in the store when `source` says so. `profile` must be the run's FINAL profile (the
/// one its `PipelineOptions` carry): the key config and the device come from it.
pub fn wrap_detector<'a>(
    inner: &'a dyn DetectorProvider,
    source: Option<StoreSource>,
    cache_root: &Path,
    profile: &Profile,
) -> Option<CliStoreProvider<'a>> {
    let source = source?;
    let identity = match detector_identity(&source, profile.general.device) {
        Ok(identity) => identity,
        Err(reason) => {
            tracing::info!("detect store: not used for this run ({reason})");
            return None;
        }
    };
    Some(CliStoreProvider {
        inner,
        store: DetectStore::new(crate::paths::detect_store_dir(cache_root)),
        identity,
        config: DetectKeyConfig::from_profile(profile),
    })
}

/// Wrap the run's router in the store, when it built one (lenient `clean`; `ocr --format csv`
/// since task SD-3) and the run may touch the cache.
pub fn wrap_router<'a>(
    inner: Option<&'a dyn BalloonRouter>,
    checkpointing: Checkpointing,
    no_cache: bool,
    cache_root: &Path,
    file: &RouterModelFile,
    device: Device,
) -> Option<StoreBackedRouter<'a>> {
    let inner = inner?;
    router_store_enabled(checkpointing, no_cache).then(|| {
        StoreBackedRouter::new(
            inner,
            DetectStore::new(crate::paths::detect_store_dir(cache_root)),
            router_identity(file, device),
        )
    })
}
