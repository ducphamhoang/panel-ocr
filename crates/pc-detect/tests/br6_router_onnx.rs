//! Task T3 (BR-6 / RT-4) -- the ONNX-backed balloon-router session `pc_detect::router_onnx`
//! (spec §16.59, pending ratification: R5 input/output binding, R8/R19 construction refusals are
//! run-fatal, ruling 6(a) an inference error is per image), against hand-written toy graphs in
//! `tests/data/br6/`.
//!
//! The graphs are written by `tests/oracle/br6_router_toy_models.py` (protobuf by hand with the
//! lo4b writer's primitives, no trained weights), which loads and RUNS every one of them in
//! onnxruntime 1.32.0 on the inputs used below and asserts the outputs, then prints the sha256
//! pinned in [`TOY_SHA256`]. Every expected value here is a property of the graph as written and
//! checked by that producer, never derived from the code under test (cookbook rule 7).
//!
//! CI: these run in the `onnx` tier, not `#[ignore]` -- maintainer ruling 2026-12-05 extending
//! §16.58's B1 permission to the router's toy graphs (ratification item for §16.59).
//!
//! * `router_ok.onnx` (the BR-6 draft graph): `labels` = `[[2, 1]]`; `boxes` = both queries
//!   `[0, 0, s0, s1]` where `s = orig_target_sizes[0]`; `scores` = `[[mean(images), 0.9]]`
//!   (mean over every value, taken in f64 inside the graph).
//! * `router_channels.onnx` (RT-4's graph): `labels` = `[[1, 0]]`; `boxes` =
//!   `[[0.125, 0.25, 0.5, 0.75], [0.5, 0.5, 1.0, 1.0]] * [s0, s1, s0, s1]`; `scores` =
//!   `[[mean(images[:, 0]), mean(images[:, 2])]]`.
//! * one-change variants of `router_ok.onnx`: a renamed `images`, a renamed
//!   `orig_target_sizes`, a renamed `labels`, and `images` declared fixed `[1,3,64,64]`.
//!
//! FROZEN once committed. `onnx` tier only.

#![cfg(feature = "onnx")]

use image::{Rgb, RgbImage};
use pc_core::device::DevicePolicy;
use pc_core::StageError;
use pc_detect::router::{BalloonClass, BalloonRouter};
use pc_detect::router_onnx::OnnxBalloonRouter;
use sha2::{Digest, Sha256};
use std::path::PathBuf;

fn graph(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/br6")
        .join(name)
}

/// sha256 of every toy graph as printed by `oracle/br6_router_toy_models.py` (onnxruntime 1.32.0).
const TOY_SHA256: &[(&str, &str)] = &[
    (
        "router_ok.onnx",
        "0238dcdc46f60f238a0b0c24923f9a20a28d0bc8f1519bbe1a9e7505b05e31e3",
    ),
    (
        "router_channels.onnx",
        "f1e8306dfbf02a190c8d48af8c5417752fd24b29afd528ac8b184abbb76b32fd",
    ),
    (
        "router_bad_input_name.onnx",
        "d3359a66c4dd163c2671620341ecdfc2e50f5d13dc34bb7668458051827dfc40",
    ),
    (
        "router_bad_size_input_name.onnx",
        "9bd54fe851279bec7b8c02aae042b6671b41ca1718dcd33663a1391215b3f5da",
    ),
    (
        "router_bad_output_name.onnx",
        "1797893ea2af86b4547038ff4f4dfdd9479e02e8b0cec6bd8ce78dd0da34cc9b",
    ),
    (
        "router_fixed_size.onnx",
        "d235ee451aa783984525934e342976e68d085a95e26d981b51ec944207217a31",
    ),
];

fn open(name: &str) -> OnnxBalloonRouter {
    OnnxBalloonRouter::from_path_with_policy(&graph(name), &DevicePolicy::cpu())
        .unwrap_or_else(|error| panic!("{name}: the toy graph has the pinned signature: {error:?}"))
}

fn refusal(name: &str) -> String {
    match OnnxBalloonRouter::from_path_with_policy(&graph(name), &DevicePolicy::cpu()) {
        Err(StageError::Model(message)) => message,
        Err(other) => panic!("{name}: expected a run-fatal Model error, got {other:?}"),
        Ok(_) => panic!("{name}: must be refused at construction"),
    }
}

#[test]
// Premise of every other test: the files on disk are the bytes the producer wrote, loaded and ran
// in onnxruntime. Red if a graph is regenerated or edited without re-pinning, or a file is missing.
fn the_toy_graphs_are_the_bytes_the_producer_checked() {
    for (name, expected) in TOY_SHA256 {
        let bytes = std::fs::read(graph(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        let digest = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        assert_eq!(&digest, expected, "{name}");
    }
    assert_eq!(TOY_SHA256.len(), 6, "anti-vacuity: six toy graphs");
}

#[test]
// R5 through a real session: a 30x20 uniform (51,102,153) page. Query 0 must decode to
// text_free with box (0,0,30,20) -- width first -- and score = mean of the input tensor =
// (0.2 + 0.4 + 0.6) / 3 = 0.4 (ImageNet mean/std would give about 0.29, 0.66 and 1.83 per
// plane, not 0.4); query 1 to text_bubble, same box, 0.9. Red on [H,W] order, on mean/std
// normalisation, on a shifted label map, or on wrong input/output binding.
fn the_toy_router_reports_width_then_height_and_sees_the_unnormalised_input() {
    let router = open("router_ok.onnx");
    let page = RgbImage::from_pixel(30, 20, Rgb([51, 102, 153]));
    let detections = router.detect_balloons(&page).unwrap();
    assert_eq!(detections.len(), 2);
    let first = detections[0];
    assert_eq!(first.class, BalloonClass::TextFree);
    assert_eq!(
        (first.x1, first.y1, first.x2, first.y2),
        (0.0, 0.0, 30.0, 20.0)
    );
    // 1e-4: the graph takes the mean in f64 (the producer measured 0.4000000059604645); every
    // wrong reading is >= 0.1 away.
    assert!((first.score - 0.4).abs() < 1e-4, "{}", first.score);
    let second = detections[1];
    assert_eq!(second.class, BalloonClass::TextBubble);
    assert_eq!(
        (second.x1, second.y1, second.x2, second.y2),
        (0.0, 0.0, 30.0, 20.0)
    );
    assert_eq!(second.score, 0.9);
}

#[test]
// R5 (RT-4 item 1): a 200x100 page. The graph scales binary-exact fractions by
// `orig_target_sizes`, so `[W, H]` = [200, 100] gives (25,25,100,75) and (100,50,200,100);
// `[H, W]` would give (12.5,50,50,150) and (50,100,100,200). Also pins label 0 = bubble through
// the session.
fn the_router_maps_boxes_through_orig_target_sizes_as_width_then_height() {
    let router = open("router_channels.onnx");
    let page = RgbImage::from_pixel(200, 100, Rgb([255, 0, 0]));
    let detections = router.detect_balloons(&page).unwrap();
    let boxes = detections
        .iter()
        .map(|d| (d.class, d.x1, d.y1, d.x2, d.y2))
        .collect::<Vec<_>>();
    assert_eq!(
        boxes,
        vec![
            (BalloonClass::TextBubble, 25.0, 25.0, 100.0, 75.0),
            (BalloonClass::Bubble, 100.0, 50.0, 200.0, 100.0),
        ]
    );
}

#[test]
// R5 (RT-4 item 2): a pure red page. The graph's scores are the mean of input plane 0 and of
// plane 2, so planar RGB / 255 gives (1.0, 0.0); BGR order gives (0.0, 1.0); no / 255 gives
// (255.0, 0.0).
fn the_router_feeds_rgb_scaled_by_1_over_255() {
    let router = open("router_channels.onnx");
    let page = RgbImage::from_pixel(200, 100, Rgb([255, 0, 0]));
    let scores = router
        .detect_balloons(&page)
        .unwrap()
        .iter()
        .map(|d| d.score)
        .collect::<Vec<_>>();
    assert_eq!(scores.len(), 2);
    assert!((scores[0] - 1.0).abs() < 1e-6, "{scores:?}");
    assert!(scores[1].abs() < 1e-6, "{scores:?}");
}

#[test]
// R19 (run-fatal at construction, cookbook rule 4): a graph whose image input is not named
// `images` is refused naming the expected name and the file. Red if construction accepts it
// (the failure would then surface per page, or the wrong tensor would be bound).
fn a_graph_with_another_input_name_is_refused_at_construction() {
    let message = refusal("router_bad_input_name.onnx");
    assert!(message.contains("`images`"), "{message}");
    assert!(message.contains("router_bad_input_name.onnx"), "{message}");
}

#[test]
// R19: the same for the second input, `orig_target_sizes` (red if only `images` is checked).
fn a_graph_with_another_size_input_name_is_refused_at_construction() {
    let message = refusal("router_bad_size_input_name.onnx");
    assert!(message.contains("`orig_target_sizes`"), "{message}");
    assert!(
        message.contains("router_bad_size_input_name.onnx"),
        "{message}"
    );
}

#[test]
// R19: the same for the outputs: anything but exactly `labels`, `boxes`, `scores`.
fn a_graph_with_another_output_name_is_refused_at_construction() {
    let message = refusal("router_bad_output_name.onnx");
    assert!(message.contains("`labels`"), "{message}");
    assert!(message.contains("router_bad_output_name.onnx"), "{message}");
}

#[test]
// R19 (RT-4 item 3): a missing file is run-fatal `Model` naming the path, refused before any ONNX
// Runtime use.
fn a_missing_file_is_a_model_error_naming_the_path() {
    let message = refusal("no_such_router.onnx");
    assert!(message.contains("no_such_router.onnx"), "{message}");
}

#[test]
// Ruling 6(a): an ONNX Runtime run failure is a per-image `StageError::Inference`, never a
// run-fatal `Model` error. The graph declares `images` fixed at 64x64, so construction succeeds
// and onnxruntime refuses the 640x640 tensor at run time (the producer measured that refusal).
fn an_onnx_runtime_run_failure_is_a_per_image_inference_error() {
    let router = open("router_fixed_size.onnx");
    let page = RgbImage::from_pixel(30, 20, Rgb([0, 0, 0]));
    match router.detect_balloons(&page) {
        Err(StageError::Inference(message)) => {
            assert!(message.contains("balloon router"), "{message}")
        }
        other => panic!("expected a per-image Inference error, got {other:?}"),
    }
}
