//! SD-1 (shared detect, Fable ruling D1-D4, ratification pending) -- one detect result reused
//! across invocations. Maintainer: "quan trọng nhất là cái detect cho ra kết quả dùng được tiếp ở
//! bước ocr và bước clean, cho dù có --report hay không thì vẫn ko cần chạy lại detect" and
//! "Chỉ nên có 1 single source of truth".
//!
//! Requirements traced below (ids are this file's own, from the ruling + architect plan 4.2-4.4):
//! * R-SD1 reuse with no flag: a second run over the same input bytes calls no detector / router.
//! * R-SD2 a stale hit is impossible: every key component changed alone misses (D3); a key
//!   that acts after the model is NOT in the key and its new value is applied (D1).
//! * R-SD3 a hit never asks the inner provider (D2), a miss keeps the inner's declared fatality
//!   (cookbook rule 4).
//! * R-SD4 a hit run is indistinguishable from a fresh run (D1: only the model output is stored).
//! * R-SD5 store failures never fail a page; a recorded base that disagrees fails ONE page at
//!   Detect naming `panel-ocr cache clear --images`.
//! * R-SD6 the store holds only what a model returned (D1, D4): exact file sets, no kind.
//! * R-SD7 publish is atomic and lazy (architect 4.2).
//! * R-SD8 the router half (D3 router key, D4 f32 detections, kinds recomputed).
//!
//! Every expected value is a literal or comes from a store-less run (an independent oracle);
//! none is read back from the store under test except where the test is ABOUT what the store
//! holds (R-SD6), and there the expectation is a hard-coded set.

mod common;

use image::{GrayImage, Luma, Rgb, RgbImage};
use pc_config::{BalloonRouterMode, MaskRefineMode, Profile};
use pc_core::{Rect, StageError, Step};
use pc_detect::router::{
    classify_blocks, BalloonClass, BalloonDetection, BalloonRouter, MockBalloonRouter,
};
use pc_detect::{MockDetector, RawBlock, RawDetection, TextDetector};
use pc_pipeline::detect_store::{
    detector_key, detector_key_preimage, router_key_preimage, DetectKeyConfig, DetectStore,
    ModelIdentity, StoreBackedProvider, StoreBackedRouter, STORE_FORMAT,
};
use pc_pipeline::{DetectorProvider, ImageOutcome, PipelineCtx, PipelineOptions, SharedDetector};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Barrier};

// ------------------------------------------------------------------------------- helpers

const A: Rect = Rect {
    x1: 4,
    y1: 4,
    x2: 28,
    y2: 28,
};
const B: Rect = Rect {
    x1: 36,
    y1: 4,
    x2: 60,
    y2: 28,
};

fn id(sha: &str) -> ModelIdentity {
    ModelIdentity {
        model_sha256: sha.into(),
        device: "cpu".into(),
    }
}

fn id_on(sha: &str, device: &str) -> ModelIdentity {
    ModelIdentity {
        model_sha256: sha.into(),
        device: device.into(),
    }
}

/// Two blocks, a mask with a NON-trivial background (30) and block fill (200), so a stored mask
/// that was refined, thresholded or otherwise transformed changes `_raw_mask.png`. Confidence
/// 0.4567891 is an awkward f32 so a lossy blocks.json shows up in `#raw.json`.
fn mock() -> Arc<MockDetector> {
    Arc::new(
        MockDetector::new()
            .with_blocks(vec![
                RawBlock {
                    rect: A,
                    class_index: 1,
                    confidence: 0.9,
                },
                RawBlock {
                    rect: B,
                    class_index: 0,
                    confidence: 0.456_789_1,
                },
            ])
            .with_mask_fill(30)
            .with_block_fill(200),
    )
}

fn options(root: &Path, run: &str) -> PipelineOptions {
    let mut o = common::options(&root.join(run), &root.join(format!("{run}-out")));
    o.profile.general.preferred_file_type = ".png".to_string();
    o
}

fn annotation(root: &Path, run: &str) -> PipelineOptions {
    let mut o = options(root, run);
    o.profile.text_detector.mask_refine_mode = MaskRefineMode::Annotation;
    o
}

fn key_config(o: &PipelineOptions) -> DetectKeyConfig {
    DetectKeyConfig::from_profile(&o.profile)
}

fn page(dir: &Path, name: &str) -> PathBuf {
    common::write_page(dir, name, (64, 64))
}

/// One `run_batch` over `pages` with `provider` wrapped in a store at `store`.
fn run_wrapped(
    pages: &[PathBuf],
    o: &PipelineOptions,
    inner: &dyn DetectorProvider,
    store: &Path,
    identity: ModelIdentity,
) -> Vec<ImageOutcome> {
    let wrapped = StoreBackedProvider::new(inner, DetectStore::new(store), identity, key_config(o));
    pc_pipeline::run_batch(pages, o, &PipelineCtx::new(&wrapped)).outcomes
}

fn completed(outcomes: &[ImageOutcome]) {
    assert!(
        outcomes.iter().all(ImageOutcome::is_completed),
        "every page must complete: {outcomes:?}"
    );
}

/// Every file of a per-run cache dir as `(name minus uuid, bytes)`, JSON with the uuid and the
/// cache dir replaced, sorted. Two runs that are indistinguishable give equal vectors.
fn cache_files(cache: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(cache).unwrap() {
        let p = e.unwrap().path();
        if !p.is_file() {
            continue;
        }
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let (uuid, tail) = name.split_at(36);
        let mut bytes = std::fs::read(&p).unwrap();
        if tail.ends_with(".json") {
            let s = String::from_utf8(bytes)
                .unwrap()
                .replace(uuid, "U")
                .replace(&*cache.to_string_lossy(), "<C>");
            bytes = s.into_bytes();
        }
        v.push((tail.to_string(), bytes));
    }
    v.sort();
    v
}

fn raw_json(cache: &Path) -> String {
    let files: Vec<_> = cache_files(cache)
        .into_iter()
        .filter(|f| f.0.ends_with("#raw.json"))
        .collect();
    assert_eq!(files.len(), 1, "exactly one #raw.json in {cache:?}");
    String::from_utf8(files[0].1.clone()).unwrap()
}

/// Non-hidden entry directories under `{store}/{kind}`.
fn entries(store: &Path, kind: &str) -> Vec<PathBuf> {
    let dir = store.join(kind);
    if !dir.exists() {
        return Vec::new();
    }
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| !p.file_name().unwrap().to_string_lossy().starts_with('.'))
        .collect();
    v.sort();
    v
}

fn stray_tmp(store: &Path) -> Vec<PathBuf> {
    let mut v = Vec::new();
    for kind in ["detector", "router"] {
        let dir = store.join(kind);
        if dir.exists() {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(".tmp-")
                {
                    v.push(p);
                }
            }
        }
    }
    v
}

fn file_names(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

/// Every path under `root` with its length and mtime.
fn tree_state(root: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut v = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            let m = std::fs::metadata(&p).unwrap();
            v.push((p.clone(), m.len(), m.modified().unwrap()));
            if m.is_dir() {
                stack.push(p);
            }
        }
    }
    v.sort();
    v
}

fn sha_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn failed_at_detect(outcome: &ImageOutcome) -> &StageError {
    match outcome {
        ImageOutcome::Failed {
            step: Step::Detect,
            error,
            ..
        } => error,
        other => panic!("expected Failed at Detect, got {other:?}"),
    }
}

// ------------------------------------------------------------------------- R-SD1 / R-SD4

#[test]
// R-SD1 + R-SD4 (D1). Red if run 2 calls the detector, or if ANY per-run cache file (#raw.json,
// _base.png, _raw_mask.png, #clean.json, ...) differs between the miss run and the hit run --
// in Simple and in Annotation refinement (a stored refined mask or lossy blocks would differ).
fn a_second_run_over_the_same_bytes_never_calls_the_detector_and_writes_the_same_cache() {
    for refine in [MaskRefineMode::Simple, MaskRefineMode::Annotation] {
        let dir = tempfile::tempdir().unwrap();
        let p = page(dir.path(), "p.png");
        let store = dir.path().join("store");
        let m = mock();
        let inner = SharedDetector::new(m.clone() as Arc<dyn TextDetector>);
        let mut seen = Vec::new();
        for run in ["c1", "c2"] {
            let mut o = options(dir.path(), run);
            o.profile.text_detector.mask_refine_mode = refine;
            completed(&run_wrapped(
                std::slice::from_ref(&p),
                &o,
                &inner,
                &store,
                id("A"),
            ));
            seen.push(cache_files(&dir.path().join(run)));
        }
        assert_eq!(m.calls(), 1, "{refine:?}: run 2 must not call the detector");
        let names: Vec<_> = seen[0].iter().map(|f| f.0.clone()).collect();
        assert!(
            names.iter().any(|n| n.ends_with("#raw.json"))
                && names.iter().any(|n| n.ends_with("_raw_mask.png")),
            "premise: the compared set holds the detect checkpoint: {names:?}"
        );
        assert_eq!(
            names,
            seen[1].iter().map(|f| f.0.clone()).collect::<Vec<_>>()
        );
        for (a, b) in seen[0].iter().zip(&seen[1]) {
            assert!(
                a.1 == b.1,
                "{refine:?}: {} differs between miss and hit",
                a.0
            );
        }
    }
}

#[test]
// R-SD1. A batch naming the same file twice detects once (threads = 1: the second page finds
// the first page's published entry). Red if a same-run duplicate does not reuse.
fn a_batch_with_the_same_file_twice_detects_once() {
    let dir = tempfile::tempdir().unwrap();
    let p = page(dir.path(), "p.png");
    let m = mock();
    let inner = SharedDetector::new(m.clone() as Arc<dyn TextDetector>);
    let o = options(dir.path(), "c1");
    let outcomes = run_wrapped(
        &[p.clone(), p.clone()],
        &o,
        &inner,
        &dir.path().join("store"),
        id("A"),
    );
    assert_eq!(outcomes.len(), 2);
    completed(&outcomes);
    assert_eq!(m.calls(), 1);
    assert_eq!(entries(&dir.path().join("store"), "detector").len(), 1);
}

/// A detector whose output depends on the image: one block whose rect is the image's own
/// width, so two different pages give two different detections.
struct SizeDetector(std::sync::atomic::AtomicUsize);
impl TextDetector for SizeDetector {
    fn detect(&self, image: &RgbImage) -> Result<RawDetection, StageError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        let (w, h) = image.dimensions();
        let rect = Rect::new(2, 2, w as i32 - 2, 30);
        let mut mask = GrayImage::from_pixel(w, h, Luma([0]));
        for y in 2..30 {
            for x in 2..w - 2 {
                mask.put_pixel(x, y, Luma([255]));
            }
        }
        Ok(RawDetection {
            blocks: vec![RawBlock {
                rect,
                class_index: 1,
                confidence: 0.9,
            }],
            mask,
        })
    }
}

#[test]
// R-SD2. `a/p.png` and `b/p.png` (same FILE NAME, different bytes and dirs) are two entries, and
// a second run gives each page its OWN detection back (the detected rect is the page width:
// 64 vs 80, literals). Red if the key is the file name/stem or the path (a hit would then serve
// the other page: wrong rect or a base-digest failure).
fn two_inputs_with_the_same_file_name_but_different_bytes_are_distinct_entries() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("a")).unwrap();
    std::fs::create_dir_all(dir.path().join("b")).unwrap();
    let pa = common::write_page(&dir.path().join("a"), "p.png", (64, 64));
    let pb = common::write_page(&dir.path().join("b"), "p.png", (80, 64));
    let det = SizeDetector(Default::default());
    let inner = SharedDetector::new(Arc::new(det) as Arc<dyn TextDetector>);
    let store = dir.path().join("store");
    for run in ["c1", "c2"] {
        let o = options(dir.path(), run);
        for p in [&pa, &pb] {
            let wrapped =
                StoreBackedProvider::new(&inner, DetectStore::new(&store), id("A"), key_config(&o));
            let outcome = pc_pipeline::process_image(p, &o, &PipelineCtx::new(&wrapped));
            assert!(outcome.is_completed(), "{run} {p:?}: {outcome:?}");
        }
    }
    assert_eq!(entries(&store, "detector").len(), 2);
    // run 2's #raw.json per page: the block's x2 is its own page's width - 2.
    let raws: Vec<String> = std::fs::read_dir(dir.path().join("c2"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().ends_with("#raw.json"))
        .map(|p| std::fs::read_to_string(p).unwrap())
        .collect();
    assert_eq!(raws.len(), 2);
    let mut x2s: Vec<i64> = raws
        .iter()
        .map(|r| {
            let v: serde_json::Value = serde_json::from_str(r).unwrap();
            v["blocks"][0]["rect"]["x2"].as_i64().unwrap()
        })
        .collect();
    x2s.sort();
    assert_eq!(x2s, [62, 78]);
}

#[test]
// R-SD2 + R-SD7. A page edited in place (same path, one pixel changed) between two runs misses:
// the detector is called again and a second entry is published. Red if the key is the path or
// the file's metadata rather than its bytes.
fn an_input_edited_in_place_between_runs_misses() {
    let dir = tempfile::tempdir().unwrap();
    let p = page(dir.path(), "p.png");
    let m = mock();
    let inner = SharedDetector::new(m.clone() as Arc<dyn TextDetector>);
    let store = dir.path().join("store");
    completed(&run_wrapped(
        std::slice::from_ref(&p),
        &options(dir.path(), "c1"),
        &inner,
        &store,
        id("A"),
    ));
    let mut img = image::open(&p).unwrap().to_rgb8();
    img.put_pixel(0, 0, Rgb([254, 255, 255]));
    img.save_with_format(&p, image::ImageFormat::Png).unwrap();
    completed(&run_wrapped(
        std::slice::from_ref(&p),
        &options(dir.path(), "c2"),
        &inner,
        &store,
        id("A"),
    ));
    assert_eq!(m.calls(), 2);
    assert_eq!(entries(&store, "detector").len(), 2);
}

// --------------------------------------------------------------------------------- R-SD2

#[test]
// R-SD2 (D3). Each detector key component changed ALONE forces a miss: model sha, device,
// target_height_lower, target_height_upper, one input pixel. Each case starts from a populated
// store and uses a fresh counter that must go 0 -> 1 with the page Completed. Red if any one
// component is left out of the key (then that case is a hit: 0 calls, or a base-digest failure).
fn each_detector_key_component_changed_alone_forces_a_miss() {
    type Edit = fn(&mut PipelineOptions, &mut ModelIdentity, &Path);
    let cases: [(&str, Edit); 5] = [
        ("model_sha256", |_, i, _| i.model_sha256 = "B".into()),
        ("device", |_, i, _| i.device = "cuda".into()),
        ("target_height_lower", |o, _, _| {
            o.profile.general.input_height_lower_target = 999
        }),
        ("target_height_upper", |o, _, _| {
            o.profile.general.input_height_upper_target = 3999
        }),
        ("input byte", |_, _, p| {
            let mut img = image::open(p).unwrap().to_rgb8();
            img.put_pixel(63, 63, Rgb([0, 0, 0]));
            img.save_with_format(p, image::ImageFormat::Png).unwrap();
        }),
    ];
    for (what, edit) in cases {
        let dir = tempfile::tempdir().unwrap();
        let p = page(dir.path(), "p.png");
        let store = dir.path().join("store");
        let first = mock();
        let inner = SharedDetector::new(first.clone() as Arc<dyn TextDetector>);
        completed(&run_wrapped(
            std::slice::from_ref(&p),
            &options(dir.path(), "c1"),
            &inner,
            &store,
            id("A"),
        ));
        assert_eq!(first.calls(), 1, "premise");

        // control: nothing changed -> hit
        let control = mock();
        let inner = SharedDetector::new(control.clone() as Arc<dyn TextDetector>);
        completed(&run_wrapped(
            std::slice::from_ref(&p),
            &options(dir.path(), "c0"),
            &inner,
            &store,
            id("A"),
        ));
        assert_eq!(
            control.calls(),
            0,
            "control for {what}: unchanged inputs hit"
        );

        let mut o = options(dir.path(), "c2");
        let mut identity = id("A");
        edit(&mut o, &mut identity, &p);
        let second = mock();
        let inner = SharedDetector::new(second.clone() as Arc<dyn TextDetector>);
        completed(&run_wrapped(
            std::slice::from_ref(&p),
            &o,
            &inner,
            &store,
            identity,
        ));
        assert_eq!(second.calls(), 1, "{what} changed alone must miss");
        assert_eq!(
            entries(&store, "detector").len(),
            2,
            "{what}: a second entry"
        );
    }
}

#[test]
// R-SD2 (D1, the other direction). `confidence_rescue_threshold` acts after `detect()`: NOT in
// the key (one detector call over both runs) AND its new value is applied on the hit -- run 2's
// #raw.json equals a store-less run with the new value. Mask all 0, so at 0.0 the block is
// dropped (coverage 0 < 0.1) and at 0.5 it is rescued (confidence 0.9). Red if the key holds the
// threshold (2 calls), or the stage result is served stale (0 blocks on run 2).
fn a_changed_post_processing_key_reuses_the_detection_and_applies_the_new_value() {
    let dir = tempfile::tempdir().unwrap();
    let p = page(dir.path(), "p.png");
    let zero_mask = || {
        Arc::new(MockDetector::new().with_blocks(vec![RawBlock {
            rect: A,
            class_index: 1,
            confidence: 0.9,
        }]))
    };
    let m = zero_mask();
    let inner = SharedDetector::new(m.clone() as Arc<dyn TextDetector>);
    let store = dir.path().join("store");
    let mut kept = Vec::new();
    for (run, thr) in [("c1", 0.0), ("c2", 0.5)] {
        let mut o = options(dir.path(), run);
        o.profile.text_detector.confidence_rescue_threshold = thr;
        let out = run_wrapped(std::slice::from_ref(&p), &o, &inner, &store, id("A"));
        assert!(
            !matches!(
                out[0],
                ImageOutcome::Failed { .. } | ImageOutcome::RunFatal { .. }
            ),
            "{out:?}"
        );
        let v: serde_json::Value = serde_json::from_str(&raw_json(&dir.path().join(run))).unwrap();
        kept.push(v["blocks"].as_array().unwrap().len());
    }
    assert_eq!(m.calls(), 1);
    assert_eq!(kept, [0, 1]);

    // oracle: the same run with no store at all
    let mut o = options(dir.path(), "oracle");
    o.profile.text_detector.confidence_rescue_threshold = 0.5;
    let plain = SharedDetector::new(zero_mask() as Arc<dyn TextDetector>);
    let s = pc_pipeline::run_batch(std::slice::from_ref(&p), &o, &PipelineCtx::new(&plain));
    completed(&s.outcomes);
    assert_eq!(
        raw_json(&dir.path().join("c2")),
        raw_json(&dir.path().join("oracle"))
    );
}

#[test]
// R-SD2 / G1 + rule 13: the detector key preimage has EXACTLY these fields, with these values
// (literals; sha256(b"x") hard-coded). Red if a component is added, dropped or renamed (e.g.
// `store_format` or `crate_version` omitted) without this list changing, or if the store
// format moves without this test moving.
fn the_detector_key_preimage_has_exactly_these_fields() {
    let mut profile = Profile::default();
    profile.general.input_height_lower_target = 1000;
    profile.general.input_height_upper_target = 4000;
    let v = detector_key_preimage(
        b"x",
        &DetectKeyConfig::from_profile(&profile),
        &id_on("abc", "cuda"),
    );
    let obj = v.as_object().unwrap();
    let mut keys: Vec<_> = obj.keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "crate_version",
            "device",
            "input_sha256",
            "model_sha256",
            "store_format",
            "target_height_lower",
            "target_height_upper"
        ]
    );
    assert_eq!(obj["store_format"], 1);
    assert_eq!(STORE_FORMAT, 1);
    assert_eq!(obj["crate_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        obj["input_sha256"],
        "2d711642b726b04401627ca9fbac32f5c8530fb1903cc4db02258717921a4881"
    );
    assert_eq!(obj["target_height_lower"], 1000);
    assert_eq!(obj["target_height_upper"], 4000);
    assert_eq!(obj["model_sha256"], "abc");
    assert_eq!(obj["device"], "cuda");

    // The key is sha256 of the canonical (sorted-key, compact) JSON, recomputed here by an
    // independent route (a BTreeMap serialised by serde_json).
    let canonical: std::collections::BTreeMap<String, serde_json::Value> =
        obj.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let expect = sha_hex(&serde_json::to_vec(&canonical).unwrap());
    let key = detector_key(&v);
    assert_eq!(key, expect);
    assert_eq!(key.len(), 64);
    assert!(key
        .bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
}

#[test]
// G1 (binding): profile keys outside the key leave it unchanged, the two heights change it.
// The compile-time half (`DetectKeyConfig::from_profile` destructures `GeneralConfig` and
// `TextDetectorConfig` with NO `..`) is verified by a scratch mutation recorded in the SD-1
// report, not by this test. Red if a post-model key (or a thread key) reaches the key.
fn only_the_two_target_heights_of_the_profile_reach_the_detector_key() {
    let key = |p: &Profile| {
        detector_key(&detector_key_preimage(
            b"x",
            &DetectKeyConfig::from_profile(p),
            &id("A"),
        ))
    };
    let base = Profile::default();
    let k0 = key(&base);
    type Edit = fn(&mut Profile);
    let outside: [(&str, Edit); 9] = [
        ("mask_refine_mode", |p| {
            p.text_detector.mask_refine_mode = match p.text_detector.mask_refine_mode {
                MaskRefineMode::Simple => MaskRefineMode::Annotation,
                MaskRefineMode::Annotation => MaskRefineMode::Simple,
            }
        }),
        ("confidence_rescue_threshold", |p| {
            p.text_detector.confidence_rescue_threshold = 0.7
        }),
        ("balloon_router", |p| {
            p.text_detector.balloon_router = BalloonRouterMode::Lenient
        }),
        ("concurrent_models", |p| {
            p.text_detector.concurrent_models = 7
        }),
        ("intra_threads", |p| p.text_detector.intra_threads = 3),
        ("inter_threads", |p| p.text_detector.inter_threads = 3),
        ("model_path (identity carries it)", |p| {
            p.text_detector.model_path = "/elsewhere.onnx".into()
        }),
        ("preprocessor", |p| p.preprocessor.box_min_size += 1),
        ("split_long_strips", |p| {
            p.general.split_long_strips = !p.general.split_long_strips
        }),
    ];
    for (what, edit) in outside {
        let mut p = base.clone();
        edit(&mut p);
        assert_ne!(p, base, "premise: {what} edited");
        assert_eq!(key(&p), k0, "{what} must not be in the detector key");
    }
    let mut p = base.clone();
    p.general.input_height_lower_target += 1;
    assert_ne!(key(&p), k0, "target_height_lower is in the key");
    let mut p = base.clone();
    p.general.input_height_upper_target += 1;
    assert_ne!(key(&p), k0, "target_height_upper is in the key");
}

// --------------------------------------------------------------------------------- R-SD3

#[test]
// R-SD3 (D2). Run 2's inner provider refuses everything and declares it run-fatal: on a hit it
// is never asked (attempts == 0) and the page completes. Red if the wrapper asks the inner
// provider before (or as well as) looking up.
fn a_hit_never_asks_the_inner_provider() {
    let dir = tempfile::tempdir().unwrap();
    let p = page(dir.path(), "p.png");
    let store = dir.path().join("store");
    let inner = SharedDetector::new(mock() as Arc<dyn TextDetector>);
    completed(&run_wrapped(
        std::slice::from_ref(&p),
        &options(dir.path(), "c1"),
        &inner,
        &store,
        id("A"),
    ));
    let refusing = common::FatalityProvider::new(true);
    completed(&run_wrapped(
        std::slice::from_ref(&p),
        &options(dir.path(), "c2"),
        &refusing,
        &store,
        id("A"),
    ));
    assert_eq!(refusing.attempts.load(Ordering::SeqCst), 0);
}

#[test]
// R-SD3, cookbook rule 4 (delegated fatality). On a miss the inner provider is asked and its
// DECLARED fatality decides: true -> RunFatal at Detect, false -> Failed at Detect. Red if the
// wrapper hard-codes `failures_are_run_fatal`.
fn a_miss_keeps_the_inner_providers_declared_fatality() {
    for fatal in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let p = page(dir.path(), "p.png");
        let inner = common::FatalityProvider::new(fatal);
        let out = run_wrapped(
            std::slice::from_ref(&p),
            &options(dir.path(), "c1"),
            &inner,
            &dir.path().join("store"),
            id("A"),
        );
        assert_eq!(inner.attempts.load(Ordering::SeqCst), 1);
        match (&out[0], fatal) {
            (
                ImageOutcome::RunFatal {
                    step: Step::Detect, ..
                },
                true,
            ) => {}
            (
                ImageOutcome::Failed {
                    step: Step::Detect, ..
                },
                false,
            ) => {}
            other => panic!("fatal={fatal}: {other:?}"),
        }
        assert!(entries(&dir.path().join("store"), "detector").is_empty());
    }
}

#[test]
// Failure classes: a detector that fails `detect()` on a miss stays a per-image Failed at
// Detect, and nothing is published. Red if a failed detection publishes an entry.
fn a_failing_detection_on_a_miss_fails_the_page_and_publishes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let p = page(dir.path(), "p.png");
    let inner = SharedDetector::new(common::failing_detector());
    let out = run_wrapped(
        std::slice::from_ref(&p),
        &options(dir.path(), "c1"),
        &inner,
        &dir.path().join("store"),
        id("A"),
    );
    failed_at_detect(&out[0]);
    assert!(entries(&dir.path().join("store"), "detector").is_empty());
}

#[test]
// Failure classes: an input the wrapper cannot read (so no key) goes to the inner provider
// unchanged -- today's behaviour: the inner provider is asked once (here it refuses, declared
// not run-fatal, so the page is a per-image Failed at Detect) and no store dir is created.
fn an_unreadable_input_is_passed_to_the_inner_provider_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("nope.png");
    let inner = common::FatalityProvider::new(false);
    let out = run_wrapped(
        std::slice::from_ref(&missing),
        &options(dir.path(), "c1"),
        &inner,
        &dir.path().join("store"),
        id("A"),
    );
    assert_eq!(inner.attempts.load(Ordering::SeqCst), 1);
    failed_at_detect(&out[0]);
    assert!(!dir.path().join("store").exists());
}

// --------------------------------------------------------------------------------- R-SD5

#[test]
// R-SD5. A corrupt entry is a miss (detector called again, page Completed) and is REPLACED: a
// third run over an inner provider that refuses everything hits it. Corruptions: truncated
// blocks.json, missing mask.png, garbage entry.json; and, PARSEABLE but damaged (SD-1 review
// F1/F2): a block rect outside the recorded base (x2 = 100000), a rect that would overflow i32
// arithmetic ({50,50,i32::MIN,-5}), a confidence of 1e300 (reads as f32 inf), a class index 200
// outside the detector's mapping, a mask of the wrong size (32x32) and a mask of the wrong colour
// type (RGB). Runs in Annotation refinement, where the overflow rect panicked when served. Red if
// a broken entry fails the page, is served, or is left in place.
fn a_corrupt_entry_is_a_miss_and_is_replaced() {
    type Corrupt = fn(&Path);
    fn edit_block(e: &Path, edit: fn(&mut serde_json::Value)) {
        let path = e.join("blocks.json");
        let mut v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        edit(&mut v[0]);
        std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
    }
    let cases: [(&str, Corrupt); 9] = [
        ("rect outside the base", |e| {
            edit_block(e, |b| b["rect"]["x2"] = 100_000.into())
        }),
        ("overflowing rect", |e| {
            edit_block(e, |b| {
                b["rect"] = serde_json::json!({"x1": 50, "y1": 50, "x2": i32::MIN, "y2": -5})
            })
        }),
        ("confidence 1e300", |e| {
            let path = e.join("blocks.json");
            let s = std::fs::read_to_string(&path).unwrap();
            assert!(s.contains("\"confidence\":0.9"), "premise: {s}");
            std::fs::write(
                &path,
                s.replacen("\"confidence\":0.9", "\"confidence\":1e300", 1),
            )
            .unwrap();
        }),
        ("class index 200", |e| {
            edit_block(e, |b| b["class_index"] = 200.into())
        }),
        ("mask 32x32", |e| {
            GrayImage::from_pixel(32, 32, Luma([200]))
                .save_with_format(e.join("mask.png"), image::ImageFormat::Png)
                .unwrap()
        }),
        ("mask RGB", |e| {
            RgbImage::from_pixel(64, 64, Rgb([200, 200, 200]))
                .save_with_format(e.join("mask.png"), image::ImageFormat::Png)
                .unwrap()
        }),
        ("truncated blocks.json", |e| {
            let b = std::fs::read(e.join("blocks.json")).unwrap();
            std::fs::write(e.join("blocks.json"), &b[..b.len() / 2]).unwrap();
        }),
        ("missing mask.png", |e| {
            std::fs::remove_file(e.join("mask.png")).unwrap()
        }),
        ("garbage entry.json", |e| {
            std::fs::write(e.join("entry.json"), b"\x00not json{{").unwrap()
        }),
    ];
    for (what, corrupt) in cases {
        let dir = tempfile::tempdir().unwrap();
        let p = page(dir.path(), "p.png");
        let store = dir.path().join("store");
        let m = mock();
        let inner = SharedDetector::new(m.clone() as Arc<dyn TextDetector>);
        completed(&run_wrapped(
            std::slice::from_ref(&p),
            &annotation(dir.path(), "c1"),
            &inner,
            &store,
            id("A"),
        ));
        let e = entries(&store, "detector");
        assert_eq!(e.len(), 1);
        corrupt(&e[0]);
        let out = run_wrapped(
            std::slice::from_ref(&p),
            &annotation(dir.path(), "c2"),
            &inner,
            &store,
            id("A"),
        );
        assert!(out[0].is_completed(), "{what}: {out:?}");
        assert_eq!(m.calls(), 2, "{what}: a corrupt entry is a miss");
        assert_eq!(
            file_names(&e[0]),
            ["blocks.json", "entry.json", "mask.png"]
                .map(String::from)
                .into(),
            "{what}: replaced in full"
        );
        let refusing = common::FatalityProvider::new(true);
        let out = run_wrapped(
            std::slice::from_ref(&p),
            &annotation(dir.path(), "c3"),
            &refusing,
            &store,
            id("A"),
        );
        assert!(
            out[0].is_completed(),
            "{what}: the replaced entry hits: {out:?}"
        );
        assert_eq!(refusing.attempts.load(Ordering::SeqCst), 0, "{what}");
        assert!(stray_tmp(&store).is_empty(), "{what}");
    }
}

#[test]
// R-SD5, publish side of the F1 block checks. A fresh detection whose block has a confidence
// (1.5) outside [0, 1] is NOT stored -- a reader would refuse it as
// corrupt -- and the page continues with it exactly as without the store. Red if such an entry
// is published (one entry would appear, and every later run would replace it forever).
fn a_fresh_detection_failing_the_block_checks_is_not_stored_and_the_page_continues() {
    let dir = tempfile::tempdir().unwrap();
    let p = page(dir.path(), "p.png");
    let store = dir.path().join("store");
    let m = Arc::new(
        MockDetector::new()
            .with_blocks(vec![RawBlock {
                rect: A,
                class_index: 1,
                confidence: 1.5,
            }])
            .with_block_fill(255),
    );
    let inner = SharedDetector::new(m.clone() as Arc<dyn TextDetector>);
    for run in ["c1", "c2"] {
        completed(&run_wrapped(
            std::slice::from_ref(&p),
            &options(dir.path(), run),
            &inner,
            &store,
            id("A"),
        ));
    }
    assert_eq!(m.calls(), 2, "never stored, so never hit");
    assert!(entries(&store, "detector").is_empty());
    assert!(stray_tmp(&store).is_empty());
}

#[test]
// R-SD5. A store that cannot be written (its root is a regular FILE, so no directory can be
// created under it -- works as root too) fails no page: both the detector and the router publish
// fail, the page completes with its fresh result. Red if a publish error fails the page.
fn a_publish_failure_does_not_fail_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let p = page(dir.path(), "p.png");
    let store = dir.path().join("store");
    std::fs::write(&store, b"i am a file").unwrap();
    let inner = SharedDetector::new(mock() as Arc<dyn TextDetector>);
    let mut o = options(dir.path(), "c1");
    o.profile.text_detector.balloon_router = BalloonRouterMode::Lenient;
    let router = MockBalloonRouter::new(vec![covering(BalloonClass::TextBubble, A)]);
    let srouter = StoreBackedRouter::new(&router, DetectStore::new(&store), id("R"));
    let wrapped =
        StoreBackedProvider::new(&inner, DetectStore::new(&store), id("A"), key_config(&o));
    let out = pc_pipeline::process_image(&p, &o, &PipelineCtx::new(&wrapped).with_router(&srouter));
    assert!(out.is_completed(), "{out:?}");
    assert_eq!(
        router.calls(),
        1,
        "premise: the router publish was attempted"
    );
    assert_eq!(std::fs::read(&store).unwrap(), b"i am a file");
}

#[test]
// R-SD5 / D2. A hit whose recorded base digest disagrees with the base `detect()` receives fails
// THAT page at Detect, naming the clear command; it is neither served nor silently re-detected.
// Red if the digest check is removed (the page would complete from the wrong entry).
fn a_hit_whose_base_digest_disagrees_fails_only_that_page_at_detect() {
    let dir = tempfile::tempdir().unwrap();
    let p = page(dir.path(), "p.png");
    let store = dir.path().join("store");
    let m = mock();
    let inner = SharedDetector::new(m.clone() as Arc<dyn TextDetector>);
    completed(&run_wrapped(
        std::slice::from_ref(&p),
        &options(dir.path(), "c1"),
        &inner,
        &store,
        id("A"),
    ));
    let e = entries(&store, "detector");
    let entry_path = e[0].join("entry.json");
    let mut entry: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&entry_path).unwrap()).unwrap();
    assert!(entry["base_sha256"].is_string(), "premise: {entry}");
    entry["base_sha256"] = "0".repeat(64).into();
    std::fs::write(&entry_path, serde_json::to_vec(&entry).unwrap()).unwrap();

    let other = page(dir.path(), "q.png");
    let mut img = image::open(&other).unwrap().to_rgb8();
    img.put_pixel(1, 1, Rgb([0, 0, 0]));
    img.save_with_format(&other, image::ImageFormat::Png)
        .unwrap();
    let out = run_wrapped(
        &[p.clone(), other],
        &options(dir.path(), "c2"),
        &inner,
        &store,
        id("A"),
    );
    let error = failed_at_detect(&out[0]);
    assert!(
        error.to_string().contains("panel-ocr cache clear --images"),
        "{error}"
    );
    assert!(out[1].is_completed(), "only that page fails: {out:?}");
    assert_eq!(
        m.calls(),
        2,
        "the stale page is not re-detected; the other page is"
    );
}

// --------------------------------------------------------------------------------- R-SD7

/// Blocks until `n` detections are in flight, so their publishes race.
struct BarrierDetector {
    barrier: Barrier,
    inner: MockDetector,
}
impl TextDetector for BarrierDetector {
    fn detect(&self, image: &RgbImage) -> Result<RawDetection, StageError> {
        let d = self.inner.detect(image);
        self.barrier.wait();
        d
    }
}

#[test]
// R-SD7. Eight threads miss the same key at once and publish concurrently: exactly ONE valid
// entry remains (a refusing inner provider then hits it) and no `.tmp-*` dir is left. Red if a
// losing publish errors the page, leaves its temp dir, or the winner's entry is damaged. (An
// interleaving-dependent defect -- a direct non-atomic write -- may still pass here; see report.)
fn concurrent_publishes_of_one_key_leave_one_valid_entry_and_no_temp_dirs() {
    const N: usize = 8;
    let dir = tempfile::tempdir().unwrap();
    let p = page(dir.path(), "p.png");
    let store = dir.path().join("store");
    let det = Arc::new(BarrierDetector {
        barrier: Barrier::new(N),
        inner: MockDetector::new()
            .with_blocks(vec![RawBlock {
                rect: A,
                class_index: 1,
                confidence: 0.9,
            }])
            .with_block_fill(255),
    });
    let inner = SharedDetector::new(det.clone() as Arc<dyn TextDetector>);
    let o = options(dir.path(), "c1");
    let wrapped =
        StoreBackedProvider::new(&inner, DetectStore::new(&store), id("A"), key_config(&o));
    let base = image::open(&p).unwrap().to_rgb8();
    let results: Vec<_> = std::thread::scope(|s| {
        let hs: Vec<_> = (0..N)
            .map(|_| {
                s.spawn(|| {
                    let d = wrapped.detector_for(&p).unwrap();
                    d.detect(&base).map(|r| r.blocks)
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(det.inner.calls(), N, "premise: all eight missed");
    for r in &results {
        assert_eq!(r.as_ref().unwrap().len(), 1);
    }
    assert_eq!(entries(&store, "detector").len(), 1);
    assert!(stray_tmp(&store).is_empty(), "{:?}", stray_tmp(&store));
    let refusing = common::FatalityProvider::new(true);
    let w2 = StoreBackedProvider::new(&refusing, DetectStore::new(&store), id("A"), key_config(&o));
    let hit = w2.detector_for(&p).expect("the surviving entry hits");
    assert_eq!(
        &hit.detect(&base).unwrap().blocks,
        results[0].as_ref().unwrap()
    );
    assert_eq!(refusing.attempts.load(Ordering::SeqCst), 0);
}

#[test]
// R-SD7 (lazy). Constructing a store, constructing both wrappers and running a batch of ZERO
// pages create nothing; a run that fully hits writes nothing new under the store (same paths,
// lengths and mtimes). Red if the store root is created eagerly or a hit rewrites its entry.
fn the_store_is_created_lazily_and_a_full_hit_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = dir.path().join("store");
    let inner = SharedDetector::new(mock() as Arc<dyn TextDetector>);
    let router = MockBalloonRouter::new(vec![covering(BalloonClass::TextBubble, A)]);
    let o = options(dir.path(), "c0");
    let _r = StoreBackedRouter::new(&router, DetectStore::new(&store), id("R"));
    let s = run_wrapped(&[], &o, &inner, &store, id("A"));
    assert!(s.is_empty());
    assert!(!store.exists(), "no page, no store dir");

    let p = page(dir.path(), "p.png");
    let lenient = |run: &str| {
        let mut o = options(dir.path(), run);
        o.profile.text_detector.balloon_router = BalloonRouterMode::Lenient;
        o
    };
    let run = |o: &PipelineOptions| {
        let srouter = StoreBackedRouter::new(&router, DetectStore::new(&store), id("R"));
        let wrapped =
            StoreBackedProvider::new(&inner, DetectStore::new(&store), id("A"), key_config(o));
        pc_pipeline::process_image(&p, o, &PipelineCtx::new(&wrapped).with_router(&srouter))
    };
    assert!(run(&lenient("c1")).is_completed());
    let before = tree_state(&store);
    assert_eq!(entries(&store, "detector").len(), 1);
    assert_eq!(entries(&store, "router").len(), 1);
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert!(run(&lenient("c2")).is_completed());
    assert_eq!(router.calls(), 1, "premise: run 2 hit");
    assert_eq!(tree_state(&store), before);
}

// --------------------------------------------------------------------------------- R-SD6

#[test]
// R-SD6 (D1, D4). An entry holds exactly what a model returned: detector entry = {entry.json,
// blocks.json, mask.png}; router entry = {entry.json, detections.json}; entry.json fields and a
// stored detection's fields are enumerated. No `#raw.json`, no base image, no refined mask, no
// kind/classification anywhere; no store file name contains `_mask` (x1_ocr_no_side_effects.rs
// filter). Red if anything derived after the model call is stored.
fn an_entry_holds_exactly_what_the_model_returned() {
    let dir = tempfile::tempdir().unwrap();
    let p = page(dir.path(), "p.png");
    let store = dir.path().join("store");
    let inner = SharedDetector::new(mock() as Arc<dyn TextDetector>);
    let router = MockBalloonRouter::new(vec![
        covering(BalloonClass::TextFree, A),
        covering(BalloonClass::TextBubble, B),
    ]);
    let mut o = options(dir.path(), "c1");
    o.profile.text_detector.balloon_router = BalloonRouterMode::Lenient;
    o.profile.text_detector.mask_refine_mode = MaskRefineMode::Annotation;
    let srouter = StoreBackedRouter::new(&router, DetectStore::new(&store), id("R"));
    let wrapped =
        StoreBackedProvider::new(&inner, DetectStore::new(&store), id("A"), key_config(&o));
    let out = pc_pipeline::process_image(&p, &o, &PipelineCtx::new(&wrapped).with_router(&srouter));
    assert!(out.is_completed(), "{out:?}");

    let set = |names: &[&str]| names.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
    assert_eq!(file_names(&store), set(&["detector", "router"]));
    let d = entries(&store, "detector");
    assert_eq!(d.len(), 1);
    assert_eq!(
        file_names(&d[0]),
        set(&["blocks.json", "entry.json", "mask.png"])
    );
    let r = entries(&store, "router");
    assert_eq!(r.len(), 1);
    assert_eq!(file_names(&r[0]), set(&["detections.json", "entry.json"]));

    let json = |p: PathBuf| -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    };
    let keys = |v: &serde_json::Value| {
        v.as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>()
    };
    let de = json(d[0].join("entry.json"));
    assert_eq!(
        keys(&de),
        set(&[
            "base_dims",
            "base_sha256",
            "format",
            "key_preimage",
            "written_by"
        ])
    );
    assert_eq!(de["base_dims"], serde_json::json!([64, 64]));
    let re = json(r[0].join("entry.json"));
    assert_eq!(keys(&re), set(&["format", "key_preimage", "written_by"]));
    let dets = json(r[0].join("detections.json"));
    assert_eq!(dets.as_array().unwrap().len(), 2);
    for det in dets.as_array().unwrap() {
        assert_eq!(keys(det), set(&["class", "score", "x1", "x2", "y1", "y2"]));
    }
    let blocks = json(d[0].join("blocks.json"));
    assert_eq!(blocks.as_array().unwrap().len(), 2);
    for b in blocks.as_array().unwrap() {
        assert_eq!(keys(b), set(&["class_index", "confidence", "rect"]));
    }
    // the stored mask is the MODEL mask (background 30, block 200), not a refined one
    let mask = image::open(d[0].join("mask.png")).unwrap();
    assert!(matches!(mask, image::DynamicImage::ImageLuma8(_)));
    let mask = mask.to_luma8();
    assert_eq!(mask.get_pixel(0, 0).0, [30]);
    assert_eq!(mask.get_pixel(10, 10).0, [200]);
    // nothing anywhere in the store names a kind or a classification
    for e in [&d[0], &r[0]] {
        for f in file_names(e) {
            assert!(!f.contains("_mask"), "{f}");
            if f.ends_with(".json") {
                let s = std::fs::read_to_string(e.join(&f)).unwrap();
                for word in ["kind", "classification", "balloon", "free_text", "raw.json"] {
                    assert!(!s.contains(word), "{f} mentions {word}: {s}");
                }
            }
        }
    }
}

#[test]
// Fable D3 recommendation (not binding). Pins STORE_FORMAT next to the sha256 of the committed
// detector boundary fixture, so re-recording that boundary without deciding about a format bump
// goes red. LIMIT: it catches a change inside `TextDetector::detect` only when the fixture is
// re-recorded; a code change with no re-record is not seen. Expected digests are literals
// (sha256sum of the committed files at HEAD 3f6baa9).
fn the_store_format_is_pinned_next_to_the_recorded_detector_boundary() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/recorded/detector");
    let stem = "ja_Pepper-and-Carrot_by-David-Revoy_E01P01";
    let digest =
        |suffix: &str| sha_hex(&std::fs::read(dir.join(format!("{stem}{suffix}"))).unwrap());
    let pinned = (
        STORE_FORMAT,
        digest("_detector_blocks.json"),
        digest("_detector_mask.png"),
    );
    assert_eq!(
        pinned,
        (
            1,
            "ea5a2e36ddb5ce591b5c41ca9f5cd5ef229b0bf961a510259359848b54b52b36".to_string(),
            "8052d7331648165cc01718e32cfd156ea24b50daf1b2544a6934878f94c7eac4".to_string(),
        ),
        "the recorded detector boundary changed: decide whether STORE_FORMAT must be bumped \
         (old store entries would otherwise be served), then update both together"
    );
}

// --------------------------------------------------------------------------------- R-SD8

fn covering(class: BalloonClass, r: Rect) -> BalloonDetection {
    BalloonDetection {
        class,
        x1: r.x1 as f32,
        y1: r.y1 as f32,
        x2: r.x2 as f32,
        y2: r.y2 as f32,
        score: 0.9,
    }
}

#[test]
// R-SD8 + R-SD1 (router half). Two lenient clean runs over one store: the router runs ONCE, run
// 2's inner router fails every call yet the page completes (hit never asks it), and run 2's
// #raw.json -- with every block's classification -- equals run 1's. Red if the router store
// does not hit, the hit calls the inner router, or the kinds differ across runs.
fn the_router_runs_once_per_base_image_across_runs_and_kinds_are_identical() {
    let dir = tempfile::tempdir().unwrap();
    let p = page(dir.path(), "p.png");
    let store = dir.path().join("store");
    let inner = SharedDetector::new(mock() as Arc<dyn TextDetector>);
    let first = MockBalloonRouter::new(vec![
        covering(BalloonClass::TextFree, A),
        covering(BalloonClass::TextBubble, B),
    ]);
    let failing = MockBalloonRouter::failing();
    let mut raws = Vec::new();
    for (run, router) in [("c1", &first), ("c2", &failing)] {
        let mut o = options(dir.path(), run);
        o.profile.text_detector.balloon_router = BalloonRouterMode::Lenient;
        let srouter = StoreBackedRouter::new(router, DetectStore::new(&store), id("R"));
        let wrapped =
            StoreBackedProvider::new(&inner, DetectStore::new(&store), id("A"), key_config(&o));
        let out =
            pc_pipeline::process_image(&p, &o, &PipelineCtx::new(&wrapped).with_router(&srouter));
        assert!(out.is_completed(), "{run}: {out:?}");
        raws.push(raw_json(&dir.path().join(run)));
    }
    assert_eq!(first.calls(), 1);
    assert_eq!(failing.calls(), 0);
    let v: serde_json::Value = serde_json::from_str(&raws[0]).unwrap();
    let kinds: Vec<_> = v["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["classification"]["kind"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        kinds,
        ["free_text", "balloon"],
        "premise: both kinds present"
    );
    assert_eq!(raws[0], raws[1]);
}

#[test]
// Failure classes / DK-4: an inner router error on a miss is unchanged -- a per-image Failed at
// Detect -- and nothing is published under router/.
fn an_inner_router_error_on_a_miss_fails_the_page_and_publishes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let p = page(dir.path(), "p.png");
    let store = dir.path().join("store");
    let inner = SharedDetector::new(mock() as Arc<dyn TextDetector>);
    let failing = MockBalloonRouter::failing();
    let mut o = options(dir.path(), "c1");
    o.profile.text_detector.balloon_router = BalloonRouterMode::Lenient;
    let srouter = StoreBackedRouter::new(&failing, DetectStore::new(&store), id("R"));
    let wrapped =
        StoreBackedProvider::new(&inner, DetectStore::new(&store), id("A"), key_config(&o));
    let out = pc_pipeline::process_image(&p, &o, &PipelineCtx::new(&wrapped).with_router(&srouter));
    failed_at_detect(&out);
    assert_eq!(failing.calls(), 1);
    assert!(entries(&store, "router").is_empty());
}

fn block(rect: Rect) -> pc_core::DetectedBlock {
    pc_core::DetectedBlock {
        rect,
        language: None,
        confidence: 0.9,
        mask_coverage: 1.0,
        classification: None,
    }
}

fn image_64(seed: u8) -> RgbImage {
    RgbImage::from_fn(64, 64, |x, y| Rgb([x as u8, y as u8, seed]))
}

#[test]
// R-SD8 (D3 router key). Router sha, device, one base pixel, and the base DIMENSIONS (same raw
// bytes, 2x8 vs 8x2) each miss alone; an unchanged call hits. Red if any one is left out of the
// router key.
fn each_router_key_component_changed_alone_forces_a_miss() {
    let dir = tempfile::tempdir().unwrap();
    let store = DetectStore::new(dir.path().join("store"));
    let m = MockBalloonRouter::new(vec![covering(BalloonClass::TextBubble, A)]);
    let call = |img: &RgbImage, identity: ModelIdentity| {
        StoreBackedRouter::new(&m, store.clone(), identity)
            .detect_balloons(img)
            .unwrap()
    };
    let img = image_64(1);
    call(&img, id("R"));
    assert_eq!(m.calls(), 1);
    call(&img, id("R"));
    assert_eq!(m.calls(), 1, "control: unchanged -> hit");
    call(&img, id("S"));
    assert_eq!(m.calls(), 2, "router sha");
    call(&img, id_on("R", "cuda"));
    assert_eq!(m.calls(), 3, "device");
    let mut px = img.clone();
    px.put_pixel(5, 5, Rgb([0, 0, 0]));
    call(&px, id("R"));
    assert_eq!(m.calls(), 4, "one base pixel");
    let tall = RgbImage::from_raw(2, 8, vec![7; 48]).unwrap();
    let wide = RgbImage::from_raw(8, 2, vec![7; 48]).unwrap();
    call(&tall, id("R"));
    assert_eq!(m.calls(), 5);
    call(&wide, id("R"));
    assert_eq!(m.calls(), 6, "same bytes, other dimensions");

    let pre = router_key_preimage(&img, &id("R"));
    let mut keys: Vec<_> = pre.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "base_height",
            "base_sha256",
            "base_width",
            "device",
            "router_sha256",
            "store_format"
        ]
    );
}

#[test]
// R-SD8 (D4). Stored detections are bit-identical f32 and give the SAME `classify_blocks` kinds
// as the miss. Awkward values: 0.1, 1/3, 16383.999, 0.3 (the text_free gate, inclusive), and
// x2 = the f32 just below 5.0, which puts block (0,0,10,10) at tf = 0.49999995 (kept, Balloon);
// a store that rounded it to 5.0 would give tf = 0.5 and FreeText. Red if the store is lossy.
fn stored_router_detections_are_bit_identical_and_classify_identically() {
    let below_five = f32::from_bits(5.0f32.to_bits() - 1);
    let script = vec![
        BalloonDetection {
            class: BalloonClass::TextFree,
            x1: 0.0,
            y1: 0.0,
            x2: below_five,
            y2: 10.0,
            score: 0.3,
        },
        BalloonDetection {
            class: BalloonClass::TextBubble,
            x1: 0.1,
            y1: 1.0 / 3.0,
            x2: 16383.999,
            y2: 20.000_002,
            score: 0.499_999_97,
        },
        BalloonDetection {
            class: BalloonClass::Bubble,
            x1: 1.0e-7,
            y1: 2.5,
            x2: 3.0e3,
            y2: 4.1,
            score: 1.0,
        },
    ];
    let dir = tempfile::tempdir().unwrap();
    let store = DetectStore::new(dir.path().join("store"));
    let m = MockBalloonRouter::new(script.clone());
    let router = StoreBackedRouter::new(&m, store, id("R"));
    let img = image_64(9);
    let miss = router.detect_balloons(&img).unwrap();
    let hit = router.detect_balloons(&img).unwrap();
    assert_eq!(m.calls(), 1, "premise: the second call hit");
    let bits = |v: &[BalloonDetection]| {
        v.iter()
            .map(|d| (d.class, [d.x1, d.y1, d.x2, d.y2, d.score].map(f32::to_bits)))
            .collect::<Vec<_>>()
    };
    assert_eq!(bits(&hit), bits(&script));
    assert_eq!(bits(&miss), bits(&script));

    let blocks = || {
        vec![
            block(Rect::new(0, 0, 10, 10)),
            block(Rect::new(0, 0, 20, 20)),
        ]
    };
    let (mut a, mut b) = (blocks(), blocks());
    classify_blocks(&mut a, &miss);
    classify_blocks(&mut b, &hit);
    assert_eq!(a, b);
    let kind0 = a[0].classification.unwrap().kind;
    assert_eq!(kind0, pc_core::BlockKind::Balloon, "tf 0.49999995 keeps");
}

#[test]
// R-SD5 (router half). A corrupt router entry (garbage detections.json) is a miss and is
// replaced; an out-of-range class label and a non-finite coordinate (1e39 -> f32 inf) are also
// refused, not served.
fn a_corrupt_router_entry_is_a_miss_and_is_replaced() {
    for garbage in [
        &b"[{\"class\":"[..],
        &b"[{\"class\":7,\"x1\":0,\"y1\":0,\"x2\":1,\"y2\":1,\"score\":1}]"[..],
        // SD-1 review F3: 1e39 is outside f32, serde reads it as inf -> refused, not served.
        &b"[{\"class\":1,\"x1\":1e39,\"y1\":0,\"x2\":1,\"y2\":1,\"score\":1}]"[..],
    ] {
        let dir = tempfile::tempdir().unwrap();
        let store_root = dir.path().join("store");
        let m = MockBalloonRouter::new(vec![covering(BalloonClass::TextBubble, A)]);
        let router = StoreBackedRouter::new(&m, DetectStore::new(&store_root), id("R"));
        let img = image_64(3);
        router.detect_balloons(&img).unwrap();
        let e = entries(&store_root, "router");
        std::fs::write(e[0].join("detections.json"), garbage).unwrap();
        let again = router.detect_balloons(&img).unwrap();
        assert_eq!(m.calls(), 2, "corrupt -> miss");
        assert_eq!(again, vec![covering(BalloonClass::TextBubble, A)]);
        router.detect_balloons(&img).unwrap();
        assert_eq!(m.calls(), 2, "replaced -> hit");
        assert!(stray_tmp(&store_root).is_empty());
    }
}
