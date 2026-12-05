//! Task T3 (RT-4 item 4) -- the balloon-router session leaves the calling thread's MXCSR exactly
//! as it found it (spec §16.52 item 3(b), "no `ort` call may leave the calling thread's MXCSR
//! changed"; Fable ruling 5: the router session gets no flush-to-zero and no denormal guard).
//!
//! A single-test binary ON PURPOSE: ONNX Runtime applies `set_denormal_as_zero` to the calling
//! thread only through a process-wide `call_once` consumed by whichever session initialises first
//! (§16.52 item 1), so the router must be the first session in the process for this to observe
//! anything. Do not add a second test to this file.
//!
//! What is compared is MXCSR's CONTROL part (bits 6-15: DAZ, the exception masks, rounding
//! control, FTZ), not the six sticky exception STATUS flags (bits 0-5), which any inexact float
//! operation sets and nothing in the invariant is about: measured while writing this test, session
//! construction moves the raw word 0x1f80 -> 0x1fa0, i.e. only bit 5 (precision exception, PE).
//!
//! Mutation that turns it red: `.with_flush_to_zero()` on the router's session builder.
//!
//! Uses the toy graph `tests/data/br6/router_ok.onnx` (digest pinned in `br6_router_onnx.rs`).
//! FROZEN once committed. `onnx` tier, x86_64 only.

#![cfg(all(feature = "onnx", target_arch = "x86_64"))]

use image::{Rgb, RgbImage};
use pc_core::device::DevicePolicy;
use pc_detect::router::BalloonRouter;
use pc_detect::router_onnx::OnnxBalloonRouter;
use pc_ort::denormal::read_mxcsr_for_test;
use std::path::PathBuf;

/// MXCSR bits 0-5: the sticky exception status flags (Intel SDM Vol.1 §10.2.3).
const STATUS_FLAGS: u32 = 0x3f;

fn control_word() -> u32 {
    read_mxcsr_for_test() & !STATUS_FLAGS
}

#[test]
fn building_and_running_the_router_leaves_the_calling_threads_mxcsr_unchanged() {
    let before = control_word();
    let model = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/br6/router_ok.onnx");
    let router = OnnxBalloonRouter::from_path_with_policy(&model, &DevicePolicy::cpu())
        .expect("the toy graph has the pinned signature");
    let after_build = control_word();
    let detections = router
        .detect_balloons(&RgbImage::from_pixel(30, 20, Rgb([51, 102, 153])))
        .expect("the toy graph runs");
    let after_run = control_word();
    assert_eq!(detections.len(), 2, "premise: the session really ran");
    assert_eq!(
        after_build, before,
        "MXCSR control bits changed by session construction: {before:#x} -> {after_build:#x}"
    );
    assert_eq!(
        after_run, before,
        "MXCSR control bits changed by inference: {before:#x} -> {after_run:#x}"
    );
}
