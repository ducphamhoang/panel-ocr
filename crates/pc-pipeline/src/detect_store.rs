//! Shared detect, task SD-1 (Fable ruling D1-D4, 2026-12-13; ratification pending) -- the
//! cross-invocation store of MODEL OUTPUTS, so `ocr` and `clean` (either order, with or without a
//! report) run each model once per input.
//!
//! # What is stored (D1, D4)
//!
//! Only what a model returned, never anything derived after the model call:
//!
//! ```text
//! {root}/detector/{key}/entry.json       {format, key_preimage, base_sha256, base_dims, written_by}
//!                       blocks.json      Vec<RawBlock>, the `<stem>_detector_blocks.json` layout
//!                       mask.png         the MODEL mask (8-bit gray), not a refined one
//! {root}/router/{key}/entry.json         {format, key_preimage, written_by}
//!                     detections.json    Vec<BalloonDetection> as {class: 0..=2, x1, y1, x2, y2, score}
//! ```
//!
//! No `#raw.json`, no base image, no refined mask, no block kind and no router identity: resize,
//! mask refinement, the coverage/rescue filter and `classify_blocks` re-run from the stored model
//! output on every run, so a changed post-model setting or kind rule takes effect instead of being
//! served stale. Router detections are `f32` and round-trip through `serde_json` bit for bit
//! (measured by Fable over every `f32` in `[0, 16384)`).
//!
//! # Keys (D3)
//!
//! * Detector: sha256 of the canonical JSON of `{store_format, crate_version, input_sha256,
//!   target_height_lower, target_height_upper, model_sha256, device}` ([`detector_key_preimage`]).
//!   `input_sha256` is the sha256 of the input FILE BYTES `detector_for` is asked about.
//! * Router: sha256 of `{store_format, base_sha256, base_width, base_height, router_sha256,
//!   device}` ([`router_key_preimage`]), over the base pixels the router is given.
//! * NOT in a key (their code re-runs, or they cannot change the model output):
//!   `mask_refine_mode`, `confidence_rescue_threshold`, `DEFAULT_MIN_MASK_COVERAGE`,
//!   `balloon_router`, `[preprocessor]`, `[masker]`, `concurrent_models`, `intra_threads`,
//!   `inter_threads`. No binary hash (E-B): crate version + [`STORE_FORMAT`] only, so a code change
//!   inside `TextDetector::detect` / `BalloonRouter::detect_balloons` with no format bump is NOT
//!   detected -- bump [`STORE_FORMAT`] for one.
//! * G1: [`DetectKeyConfig::from_profile`] destructures `GeneralConfig` and `TextDetectorConfig`
//!   with no `..`, so a new profile field there does not compile until it is placed in or out of
//!   the key.
//!
//! # Model identity (G2; implemented by the caller, task SD-2)
//!
//! [`ModelIdentity`] is supplied by whoever builds the wrapper. Per backend:
//! managed onnx detector = the pinned `pc_models::COMIC_TEXT_DETECTOR.sha256` constant (no file
//! read); a `model_path` override = the sha256 of that file; `replay:DIR` = the sha256 over the
//! sorted names and bytes of the directory. Replay runs ARE wrapped (hermetic CLI tests count
//! hits); `mock` and `--no-cache` runs are not. `device` is the device the model runs on. The
//! router identity is the router model file's sha256 plus its device.
//!
//! # Publishing
//!
//! An entry is written into `{root}/{detector|router}/.tmp-{uuid}/` with `entry.json` LAST and then
//! renamed to `{key}`; readers require `entry.json`. If the target already holds a valid entry
//! (another process, or a duplicate input in the same batch, won) the temp dir is deleted and the
//! existing entry stands; an invalid target is removed and the rename retried once. Nothing is
//! created before the first publish ([`DetectStore::new`] does no I/O).
//!
//! # Failure classes (cookbook rule 4: declared, not inferred)
//!
//! | event | class |
//! |---|---|
//! | entry missing | a miss, logged `... store: miss` |
//! | entry unreadable / unparseable / a file missing / wrong format / mask size or colour type wrong / a stored block outside the recorded base, with a non-finite or out-of-range confidence, or an undefined class index / a router label or value invalid | not an error: WARN, a miss, replaced on publish |
//! | a fresh detection that would itself fail those block checks | not stored (WARN); the page continues with it, exactly as without the store |
//! | publish error (disk full, permissions, store root not a directory) | not an error: WARN, the page continues with its fresh result |
//! | detector hit whose recorded `base_sha256` disagrees with the base `detect()` receives | per-image `Failed { step: Detect }` naming `panel-ocr cache clear --images` (a fresh detect cannot be substituted from inside `detect()` without mislabelling a missing model) |
//! | inner `detector_for` error on a miss | unchanged: the inner provider's declared fatality ([`DetectorProvider::failures_are_run_fatal`] delegates) |
//! | inner `detect()` / router error on a miss | unchanged: per-image `Failed { step: Detect }`; nothing published |
//! | input file unreadable, so no key | the inner provider is asked as if unwrapped (today's behaviour) |
//!
//! A detector entry is loaded AND validated completely inside `detector_for` (blocks parsed, mask
//! decoded, dimensions checked) and the returned detector owns that data, because an error out of
//! `detect()` is always per-image: "corrupt entry -> miss" is only possible while the inner provider
//! can still be asked with its own fatality.
//!
//! # Logging
//!
//! Each wrapper logs ONE `INFO` line per page: `detect store: hit|miss <input path>` and
//! `router store: hit|miss <entry dir>` (the router sees only pixels, so it names its entry).

use crate::ctx::DetectorProvider;
use image::{DynamicImage, GrayImage, RgbImage};
use pc_config::{GeneralConfig, Profile, TextDetectorConfig};
use pc_core::StageError;
use pc_detect::router::{BalloonClass, BalloonDetection, BalloonRouter};
use pc_detect::{RawBlock, RawDetection, TextDetector};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Version of the on-disk entry layout AND of the model-call code it stands for. Bump it when
/// either changes; every older entry then misses.
pub const STORE_FORMAT: u32 = 1;

/// The command a stale-entry failure names.
pub const CLEAR_COMMAND: &str = "panel-ocr cache clear --images";

const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");
const DETECTOR_DIR: &str = "detector";
const ROUTER_DIR: &str = "router";
const ENTRY_FILE: &str = "entry.json";
const BLOCKS_FILE: &str = "blocks.json";
const MASK_FILE: &str = "mask.png";
const DETECTIONS_FILE: &str = "detections.json";

/// The store's root directory. Cheap to clone; constructing it does no I/O.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectStore {
    root: PathBuf,
}

impl DetectStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn kind_dir(&self, kind: &str) -> PathBuf {
        self.root.join(kind)
    }
}

/// Which model produced an output: the model file's sha256 and the device it ran on (G2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelIdentity {
    pub model_sha256: String,
    pub device: String,
}

/// The profile values that reach the detector key. Built only by [`Self::from_profile`] (G1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DetectKeyConfig {
    target_height_lower: u32,
    target_height_upper: u32,
}

impl DetectKeyConfig {
    /// G1 (binding): every field of `[general]` and `[text_detector]` is named here, with NO
    /// `..`, so adding a field to either does not compile until it is placed in or out of the key.
    /// Only fields that change what `TextDetector::detect` receives or which model runs belong
    /// in the key; the model and device come from [`ModelIdentity`].
    pub fn from_profile(profile: &Profile) -> Self {
        let GeneralConfig {
            preferred_file_type: _,
            preferred_mask_file_type: _,
            // IN: the resize of the image `detect()` receives.
            input_height_lower_target,
            input_height_upper_target,
            // OUT: splitting changes WHICH file is detected; each segment file has its own bytes.
            split_long_strips: _,
            preferred_split_height: _,
            split_tolerance_margin: _,
            long_strip_aspect_ratio: _,
            merge_after_split: _,
            max_threads: _,
            always_cache_masks: _,
            // OUT here, IN via `ModelIdentity::device`.
            device: _,
        } = &profile.general;
        let TextDetectorConfig {
            // OUT here, IN via `ModelIdentity::model_sha256`.
            model_path: _,
            // OUT: session/thread layout, not the model output.
            concurrent_models: _,
            intra_threads: _,
            inter_threads: _,
            // OUT: post-model code that re-runs on every hit.
            mask_refine_mode: _,
            confidence_rescue_threshold: _,
            balloon_router: _,
        } = &profile.text_detector;
        Self {
            target_height_lower: *input_height_lower_target,
            target_height_upper: *input_height_upper_target,
        }
    }

    /// `(lower, upper)` target heights.
    pub fn target_heights(&self) -> (u32, u32) {
        (self.target_height_lower, self.target_height_upper)
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// sha256 over the width, height (u32 little-endian each) and the raw RGB bytes of `image`.
fn image_sha256(image: &RgbImage) -> String {
    let mut hasher = Sha256::new();
    hasher.update(image.width().to_le_bytes());
    hasher.update(image.height().to_le_bytes());
    hasher.update(image.as_raw());
    hex(&hasher.finalize())
}

fn canonical_bytes(value: &Value) -> Vec<u8> {
    fn write(value: &Value, out: &mut Vec<u8>) {
        match value {
            Value::Object(map) => {
                let sorted: BTreeMap<&String, &Value> = map.iter().collect();
                out.push(b'{');
                for (i, (k, v)) in sorted.into_iter().enumerate() {
                    if i > 0 {
                        out.push(b',');
                    }
                    out.extend(serde_json::to_vec(k).expect("a string serialises"));
                    out.push(b':');
                    write(v, out);
                }
                out.push(b'}');
            }
            Value::Array(items) => {
                out.push(b'[');
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(b',');
                    }
                    write(v, out);
                }
                out.push(b']');
            }
            other => out.extend(serde_json::to_vec(other).expect("a scalar serialises")),
        }
    }
    let mut out = Vec::new();
    write(value, &mut out);
    out
}

fn key_of(preimage: &Value) -> String {
    sha256_hex(&canonical_bytes(preimage))
}

/// The detector key's preimage for an input file's bytes (D3). Exactly seven fields.
pub fn detector_key_preimage(input: &[u8], config: &DetectKeyConfig, id: &ModelIdentity) -> Value {
    let ModelIdentity {
        model_sha256,
        device,
    } = id;
    let (lower, upper) = config.target_heights();
    serde_json::json!({
        "store_format": STORE_FORMAT,
        "crate_version": CRATE_VERSION,
        "input_sha256": sha256_hex(input),
        "target_height_lower": lower,
        "target_height_upper": upper,
        "model_sha256": model_sha256,
        "device": device,
    })
}

/// Lowercase hex sha256 of the canonical (sorted keys, compact) JSON of `preimage`.
pub fn detector_key(preimage: &Value) -> String {
    key_of(preimage)
}

/// The router key's preimage for the base pixels the router is given (D3). Exactly six fields.
pub fn router_key_preimage(image: &RgbImage, id: &ModelIdentity) -> Value {
    let ModelIdentity {
        model_sha256,
        device,
    } = id;
    serde_json::json!({
        "store_format": STORE_FORMAT,
        "base_sha256": image_sha256(image),
        "base_width": image.width(),
        "base_height": image.height(),
        "router_sha256": model_sha256,
        "device": device,
    })
}

/// Lowercase hex sha256 of the canonical JSON of a router `preimage`.
pub fn router_key(preimage: &Value) -> String {
    key_of(preimage)
}

// ------------------------------------------------------------------------------ entries

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DetectorEntry {
    format: u32,
    key_preimage: Value,
    base_sha256: String,
    base_dims: [u32; 2],
    written_by: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RouterEntry {
    format: u32,
    key_preimage: Value,
    written_by: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredBalloon {
    class: u8,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    score: f32,
}

fn label_of(class: BalloonClass) -> u8 {
    match class {
        BalloonClass::Bubble => 0,
        BalloonClass::TextBubble => 1,
        BalloonClass::TextFree => 2,
    }
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("cannot parse {}: {e}", path.display()))
}

fn check_header(format: u32, stored: &Value, expected: &Value) -> Result<(), String> {
    if format != STORE_FORMAT {
        return Err(format!("store format {format}, expected {STORE_FORMAT}"));
    }
    // `Value` map equality ignores key order.
    if stored != expected {
        return Err("its recorded key preimage does not match its key".into());
    }
    Ok(())
}

/// The highest `class_index` the detector's class mapping defines: `pc_detect::yolo::
/// class_to_language` maps 0 (English), 1 (Japanese) and 2 (no language, "retained for the spec
/// mapping", spec §8.3 step 4); any other index is its "unknown detector class index" WARN arm.
/// The real model emits only `0..N_CLASSES` (= 0..=1); 2 is accepted because the spec mapping
/// defines it and mock/replay boundaries in this repo use it (e.g. `d7_run.rs`).
const MAX_CLASS_INDEX: u8 = 2;

/// One stored block, checked against the recorded base size (SD-1 review F1): a rect with
/// `0 <= x1 <= x2 <= width` and `0 <= y1 <= y2 <= height` (so every `Rect` width, height, centre
/// and area is free of `i32` overflow, and it passes `PageDataRaw::validate`), a finite
/// confidence in `[0, 1]`, and a class index the detector's mapping defines. Zero-area rects are
/// accepted: the detector's own clamp (DEVIATION(18), `yolo.rs` `rescale`) can produce one.
fn check_block(index: usize, block: &RawBlock, (width, height): (u32, u32)) -> Result<(), String> {
    let RawBlock {
        rect,
        class_index,
        confidence,
    } = block;
    let inside = rect.x1 >= 0
        && rect.y1 >= 0
        && rect.x1 <= rect.x2
        && rect.y1 <= rect.y2
        && i64::from(rect.x2) <= i64::from(width)
        && i64::from(rect.y2) <= i64::from(height);
    if !inside {
        return Err(format!(
            "block {index} rect {rect:?} is not inside the recorded base {width}x{height}"
        ));
    }
    if !confidence.is_finite() || !(0.0..=1.0).contains(confidence) {
        return Err(format!("block {index} has confidence {confidence}"));
    }
    if *class_index > MAX_CLASS_INDEX {
        return Err(format!("block {index} has class index {class_index}"));
    }
    Ok(())
}

/// A detector entry, loaded and validated in full.
struct LoadedDetection {
    base_sha256: String,
    base_dims: (u32, u32),
    blocks: Vec<RawBlock>,
    mask: GrayImage,
}

/// `Ok(None)`: no entry (no `entry.json`). `Err`: an entry that cannot be used.
fn load_detector_entry(dir: &Path, expected: &Value) -> Result<Option<LoadedDetection>, String> {
    let entry_path = dir.join(ENTRY_FILE);
    if !entry_path.exists() {
        return Ok(None);
    }
    let entry: DetectorEntry = read_json(&entry_path)?;
    check_header(entry.format, &entry.key_preimage, expected)?;
    let [width, height] = entry.base_dims;
    if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
        return Err(format!("recorded base dimensions {width}x{height}"));
    }
    if entry.base_sha256.len() != 64 {
        return Err("recorded base digest is not a sha256".into());
    }
    let blocks: Vec<RawBlock> = read_json(&dir.join(BLOCKS_FILE))?;
    for (index, block) in blocks.iter().enumerate() {
        check_block(index, block, (width, height))?;
    }
    let mask_path = dir.join(MASK_FILE);
    let mask = match image::open(&mask_path) {
        Ok(DynamicImage::ImageLuma8(mask)) => mask,
        Ok(other) => {
            return Err(format!(
                "{} is {:?}, expected 8-bit gray",
                mask_path.display(),
                other.color()
            ))
        }
        Err(e) => return Err(format!("cannot decode {}: {e}", mask_path.display())),
    };
    if mask.dimensions() != (width, height) {
        return Err(format!(
            "mask is {:?}, recorded base is {width}x{height}",
            mask.dimensions()
        ));
    }
    Ok(Some(LoadedDetection {
        base_sha256: entry.base_sha256,
        base_dims: (width, height),
        blocks,
        mask,
    }))
}

fn load_router_entry(
    dir: &Path,
    expected: &Value,
) -> Result<Option<Vec<BalloonDetection>>, String> {
    let entry_path = dir.join(ENTRY_FILE);
    if !entry_path.exists() {
        return Ok(None);
    }
    let entry: RouterEntry = read_json(&entry_path)?;
    check_header(entry.format, &entry.key_preimage, expected)?;
    let stored: Vec<StoredBalloon> = read_json(&dir.join(DETECTIONS_FILE))?;
    stored
        .into_iter()
        .enumerate()
        .map(|(i, s)| {
            let class = BalloonClass::from_label(i64::from(s.class))
                .ok_or_else(|| format!("detection {i} has label {}", s.class))?;
            if [s.x1, s.y1, s.x2, s.y2, s.score]
                .iter()
                .any(|v| !v.is_finite())
            {
                return Err(format!("detection {i} has a non-finite value"));
            }
            Ok(BalloonDetection {
                class,
                x1: s.x1,
                y1: s.y1,
                x2: s.x2,
                y2: s.y2,
                score: s.score,
            })
        })
        .collect::<Result<_, _>>()
        .map(Some)
}

/// Write an entry atomically: into `{kind_dir}/.tmp-{uuid}` via `write` (which writes
/// `entry.json` last), then rename to `{kind_dir}/{key}`. An existing valid target wins; an
/// invalid one is removed and the rename retried once.
fn publish(
    kind_dir: &Path,
    key: &str,
    write: impl FnOnce(&Path) -> Result<(), String>,
    valid: impl Fn(&Path) -> bool,
) -> Result<(), String> {
    std::fs::create_dir_all(kind_dir)
        .map_err(|e| format!("cannot create {}: {e}", kind_dir.display()))?;
    let tmp = kind_dir.join(format!(".tmp-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&tmp).map_err(|e| format!("cannot create {}: {e}", tmp.display()))?;
    let discard = |result: Result<(), String>| {
        let _ = std::fs::remove_dir_all(&tmp);
        result
    };
    if let Err(e) = write(&tmp) {
        return discard(Err(e));
    }
    let target = kind_dir.join(key);
    if std::fs::rename(&tmp, &target).is_ok() {
        return Ok(());
    }
    if valid(&target) {
        return discard(Ok(()));
    }
    // An unusable entry (or a half-written one from a crashed writer) is replaced.
    let _ = std::fs::remove_dir_all(&target);
    match std::fs::rename(&tmp, &target) {
        Ok(()) => Ok(()),
        Err(_) if valid(&target) => discard(Ok(())),
        Err(e) => discard(Err(format!(
            "cannot move {} to {}: {e}",
            tmp.display(),
            target.display()
        ))),
    }
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn to_json<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    serde_json::to_vec(value).map_err(|e| format!("cannot serialise: {e}"))
}

// ---------------------------------------------------------------------------- detector

/// A [`DetectorProvider`] that serves a stored model output when one exists for the input's
/// bytes, and otherwise asks `inner` and publishes what its detector returns.
pub struct StoreBackedProvider<'a> {
    inner: &'a dyn DetectorProvider,
    store: DetectStore,
    identity: ModelIdentity,
    config: DetectKeyConfig,
}

impl<'a> StoreBackedProvider<'a> {
    /// `config` must come from the same profile the run's `PipelineOptions` carry.
    pub fn new(
        inner: &'a dyn DetectorProvider,
        store: DetectStore,
        identity: ModelIdentity,
        config: DetectKeyConfig,
    ) -> Self {
        Self {
            inner,
            store,
            identity,
            config,
        }
    }
}

impl DetectorProvider for StoreBackedProvider<'_> {
    fn detector_for(&self, original: &Path) -> Result<Arc<dyn TextDetector>, StageError> {
        let bytes = match std::fs::read(original) {
            Ok(bytes) => bytes,
            Err(error) => {
                tracing::warn!(
                    "detect store: cannot read {} to key it ({error}); detecting without the store",
                    original.display()
                );
                return self.inner.detector_for(original);
            }
        };
        let preimage = detector_key_preimage(&bytes, &self.config, &self.identity);
        let key = detector_key(&preimage);
        let dir = self.store.kind_dir(DETECTOR_DIR).join(&key);
        match load_detector_entry(&dir, &preimage) {
            Ok(Some(loaded)) => {
                tracing::info!("detect store: hit {}", original.display());
                return Ok(Arc::new(StoredDetector { loaded, dir }));
            }
            Ok(None) => {}
            Err(reason) => tracing::warn!(
                "detect store: ignoring unusable entry {} ({reason}); detecting afresh",
                dir.display()
            ),
        }
        tracing::info!("detect store: miss {}", original.display());
        let inner = self.inner.detector_for(original)?;
        Ok(Arc::new(RecordingDetector {
            inner,
            kind_dir: self.store.kind_dir(DETECTOR_DIR),
            key,
            preimage,
        }))
    }

    fn failures_are_run_fatal(&self) -> bool {
        self.inner.failures_are_run_fatal()
    }
}

/// A hit: owns the validated entry.
struct StoredDetector {
    loaded: LoadedDetection,
    dir: PathBuf,
}

impl TextDetector for StoredDetector {
    fn detect(&self, image: &RgbImage) -> Result<RawDetection, StageError> {
        let digest = image_sha256(image);
        if digest != self.loaded.base_sha256 || image.dimensions() != self.loaded.base_dims {
            return Err(StageError::InvalidInput(format!(
                "detect store entry {} was recorded for a different base image ({}x{}, sha256 {}) \
                 than this run gives the detector ({}x{}, sha256 {digest}); run `{CLEAR_COMMAND}` \
                 to discard the store",
                self.dir.display(),
                self.loaded.base_dims.0,
                self.loaded.base_dims.1,
                self.loaded.base_sha256,
                image.width(),
                image.height(),
            )));
        }
        Ok(RawDetection {
            blocks: self.loaded.blocks.clone(),
            mask: self.loaded.mask.clone(),
        })
    }
}

/// A miss: detects with the inner detector, then publishes the result (failures WARN only).
struct RecordingDetector {
    inner: Arc<dyn TextDetector>,
    kind_dir: PathBuf,
    key: String,
    preimage: Value,
}

impl RecordingDetector {
    fn publish(&self, image: &RgbImage, detection: &RawDetection) -> Result<(), String> {
        let entry = DetectorEntry {
            format: STORE_FORMAT,
            key_preimage: self.preimage.clone(),
            base_sha256: image_sha256(image),
            base_dims: [image.width(), image.height()],
            written_by: format!("panel-ocr {CRATE_VERSION}"),
        };
        if detection.mask.dimensions() != image.dimensions() {
            return Err(format!(
                "the detector's mask is {:?}, its image {:?}; not stored",
                detection.mask.dimensions(),
                image.dimensions()
            ));
        }
        for (index, block) in detection.blocks.iter().enumerate() {
            check_block(index, block, image.dimensions())
                .map_err(|reason| format!("{reason}; not stored"))?;
        }
        publish(
            &self.kind_dir,
            &self.key,
            |tmp| {
                write_file(&tmp.join(BLOCKS_FILE), &to_json(&detection.blocks)?)?;
                detection
                    .mask
                    .save_with_format(tmp.join(MASK_FILE), image::ImageFormat::Png)
                    .map_err(|e| format!("cannot write the mask: {e}"))?;
                write_file(&tmp.join(ENTRY_FILE), &to_json(&entry)?)
            },
            |target| matches!(load_detector_entry(target, &self.preimage), Ok(Some(_))),
        )
    }
}

impl TextDetector for RecordingDetector {
    fn detect(&self, image: &RgbImage) -> Result<RawDetection, StageError> {
        let detection = self.inner.detect(image)?;
        if let Err(reason) = self.publish(image, &detection) {
            tracing::warn!(
                "detect store: could not store the detection under {} ({reason}); continuing",
                self.kind_dir.join(&self.key).display()
            );
        }
        Ok(detection)
    }
}

// ------------------------------------------------------------------------------ router

/// A [`BalloonRouter`] that serves stored detections for identical base pixels, and otherwise
/// asks `inner` and publishes what it returns.
pub struct StoreBackedRouter<'a> {
    inner: &'a dyn BalloonRouter,
    store: DetectStore,
    identity: ModelIdentity,
}

impl<'a> StoreBackedRouter<'a> {
    pub fn new(inner: &'a dyn BalloonRouter, store: DetectStore, identity: ModelIdentity) -> Self {
        Self {
            inner,
            store,
            identity,
        }
    }
}

impl BalloonRouter for StoreBackedRouter<'_> {
    fn detect_balloons(&self, image: &RgbImage) -> Result<Vec<BalloonDetection>, StageError> {
        let preimage = router_key_preimage(image, &self.identity);
        let key = router_key(&preimage);
        let kind_dir = self.store.kind_dir(ROUTER_DIR);
        let dir = kind_dir.join(&key);
        match load_router_entry(&dir, &preimage) {
            Ok(Some(detections)) => {
                tracing::info!("router store: hit {}", dir.display());
                return Ok(detections);
            }
            Ok(None) => {}
            Err(reason) => tracing::warn!(
                "router store: ignoring unusable entry {} ({reason}); routing afresh",
                dir.display()
            ),
        }
        tracing::info!("router store: miss {}", dir.display());
        let detections = self.inner.detect_balloons(image)?;
        let entry = RouterEntry {
            format: STORE_FORMAT,
            key_preimage: preimage.clone(),
            written_by: format!("panel-ocr {CRATE_VERSION}"),
        };
        let stored: Vec<StoredBalloon> = detections
            .iter()
            .map(|d| StoredBalloon {
                class: label_of(d.class),
                x1: d.x1,
                y1: d.y1,
                x2: d.x2,
                y2: d.y2,
                score: d.score,
            })
            .collect();
        let result = publish(
            &kind_dir,
            &key,
            |tmp| {
                write_file(&tmp.join(DETECTIONS_FILE), &to_json(&stored)?)?;
                write_file(&tmp.join(ENTRY_FILE), &to_json(&entry)?)
            },
            |target| matches!(load_router_entry(target, &preimage), Ok(Some(_))),
        );
        if let Err(reason) = result {
            tracing::warn!(
                "router store: could not store the detections under {} ({reason}); continuing",
                dir.display()
            );
        }
        Ok(detections)
    }
}
