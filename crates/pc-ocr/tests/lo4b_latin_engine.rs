//! Task LO-4b -- the ONNX-backed Latin OCR engine, `pc_ocr::latin::engine`, tested WITHOUT the real
//! models (spec §16.57 items 1, 2 and 3). Runs in the `onnx` tier.
//!
//! The two real sessions are replaced by tiny ONNX models in `tests/data/lo4b/`, written by hand
//! (protobuf wire format, `oracle/lo4b_onnx_writer.py`) and checked with onnxruntime by
//! `oracle/lo4b_toy_models.py`, which prints the sha256 pinned below. Each variant changes ONE
//! thing of `det_ok.onnx` / `rec_ok.onnx` (an input or output name, the class dimension, the map
//! size, a non-finite value, a fixed input width), so a construction refusal or a per-box error can
//! only come from that one change.
//!
//! * `det_ok.onnx`: `x` [N,3,H,W] -> mean over channels -> times -3 -> Sigmoid -> `fetch_name_0`
//!   [N,1,H,W] (dark pixels read as "text").
//! * `rec_ok.onnx`: `x` [N,3,48,W] -> mean over the height -> [N,W,3] -> MatMul/Add -> `fetch_name_0`
//!   [N,W,838]: one time step per input column, scored by a nearest-prototype classifier on the
//!   column's mean value per channel (prototypes `PROTO_*` below): blank, 'L', 'a', 't', 'i'.
//!
//! The end-to-end texts are literals printed by `oracle/lo4b_toy_cases.py`: the REFERENCE pipeline
//! of §16.57 item 1 (`detect()` and `rec_text()` of `order/ocr_order.py`, the post-processing, O1,
//! line crop and join of the frozen v01 `ref.py`, i.e. item 7's differences applied) with the SAME
//! toy models run by onnxruntime 1.32.0 in Python. Nothing is derived from the code under test
//! (cookbook rule 7). The producer asserts the margins that make an exact comparison across two
//! onnxruntime builds safe (no map value within 1e-4 of the 0.3 threshold, no box score within
//! 1e-3 of 0.6, every recogniser time step won by at least 1e-2).
//!
//! FROZEN once committed (CLAUDE.md step 2).
#![cfg(feature = "onnx")]

use image::{DynamicImage, Rgb, RgbImage};
use pc_core::device::Device;
use pc_core::StageError;
use pc_ocr::latin::compose::{LineDetector, LineRecognizer};
use pc_ocr::latin::engine::{
    LatinDetectorSession, LatinOcrEngine, LatinRecognizerSession, LATIN_INPUT_NAME,
    LATIN_OUTPUT_NAME,
};
use pc_ocr::OcrEngine;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::Arc;

// ------------------------------------------------------------------ fixtures

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/lo4b")
        .join(name)
}

/// sha256 of every toy model as printed by `oracle/lo4b_toy_models.py` (evidence:
/// `lo4b_toy_models.out`). A test only runs against the bytes the producer wrote and checked.
const TOY_SHA256: &[(&str, &str)] = &[
    (
        "det_ok.onnx",
        "179010f34b4f39be3bed1decee8f90cf883e5ca7c72fb055eeca278f8274d74c",
    ),
    (
        "det_bad_input_name.onnx",
        "ec57f79922140400eb9c082c1f3567654e06e53f89fb09a9a92ad8e86487a56c",
    ),
    (
        "det_bad_output_name.onnx",
        "8a2db0f0c35a5b83d089a894f9f74a58192f4e9ceef661a02a3dc538c938749c",
    ),
    (
        "det_half_map.onnx",
        "f8a243daa624192040ddfb2afba0b18c19ff06dc3f2d4f948fac0dd2a305200d",
    ),
    (
        "det_inf_map.onnx",
        "81365c0ea7d7f3c124e09b4382b14f4f6cabb8d1a6b2530a06c2d80653a7ea2f",
    ),
    (
        "det_size64_only.onnx",
        "675596063398b184d60932a7bb38dd48eb872f9fb433ce7cc26d69f4f5430fc8",
    ),
    (
        "rec_ok.onnx",
        "69f644241af0e3cb33b8429d3d9bb2ada7d3850df1d6863676be909f47a41f62",
    ),
    (
        "rec_bad_input_name.onnx",
        "7986b16391d7e9a7416e4429260fefe962465f41616b61a0e26c30aeb58b2daa",
    ),
    (
        "rec_bad_output_name.onnx",
        "aaedee3aadfab911a47a90c7462fed9819b3941445c9c83a1324bb6d7680fe75",
    ),
    (
        "rec_837_classes.onnx",
        "54c9124fa324728e19a1fe66876f5b32b1c918ce581bace8d8345dc64b4cb06f",
    ),
    (
        "rec_symbolic_classes.onnx",
        "246de282094bcedc1f886d5791b7751b1a1f99f8d7704016db947c569834f73a",
    ),
    (
        "rec_width16_only.onnx",
        "74aad6cc59a0b1458ce1d9aafdff952f0e1ccf7e05bbeb1a0870be83fa7ddc88",
    ),
    (
        "rec_inf_scores.onnx",
        "32c72b16cccaef53113ee2e8c0106f90065a5e658fb71d7074a2123a99d6100c",
    ),
];

/// The path of a toy model, after checking its sha256 against [`TOY_SHA256`].
fn toy(name: &str) -> PathBuf {
    let path = data(name);
    let want = TOY_SHA256
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("no pinned digest for {name}"))
        .1;
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let got: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(got, want, "{} is not the producer's file", path.display());
    path
}

fn ok_engine() -> LatinOcrEngine {
    LatinOcrEngine::from_paths(&toy("det_ok.onnx"), &toy("rec_ok.onnx")).expect("toy engine builds")
}

fn model_message(result: Result<LatinOcrEngine, StageError>) -> String {
    match result {
        Err(StageError::Model(message)) => message,
        Err(other) => panic!("expected a run-fatal StageError::Model, got {other:?}"),
        Ok(_) => panic!("expected a run-fatal StageError::Model, the engine was built"),
    }
}

/// `oracle/lo4b_case_list.py`'s `draw()`, line for line: a white crop; per line `(x, y, word)` one
/// 10 x 14 block per letter, 14 px apart, on a black rule 3 px tall under the whole line.
fn draw(w: u32, h: u32, lines: &[(u32, u32, &str)]) -> RgbImage {
    let mut img = RgbImage::from_pixel(w, h, Rgb([255, 255, 255]));
    for &(x, y, word) in lines {
        let mut cx = x;
        for c in word.chars() {
            let colour = match c {
                'K' => Rgb([0, 0, 0]),
                'R' => Rgb([255, 0, 0]),
                'G' => Rgb([0, 255, 0]),
                'B' => Rgb([0, 0, 255]),
                other => panic!("no colour for {other}"),
            };
            for yy in y..y + 14 {
                for xx in cx..cx + 10 {
                    img.put_pixel(xx, yy, colour);
                }
            }
            cx += 14;
        }
        for yy in y + 14..y + 17 {
            for xx in x..cx - 4 {
                img.put_pixel(xx, yy, Rgb([0, 0, 0]));
            }
        }
    }
    img
}

/// `oracle/lo4b_case_list.py`'s `TOY_CASES` with the texts printed by `oracle/lo4b_toy_cases.py`
/// (evidence: `lo4b_toy_cases.out`).
struct ToyCase {
    label: &'static str,
    size: (u32, u32),
    lines: &'static [(u32, u32, &'static str)],
    text: &'static str,
}

const TOY_CASES: &[ToyCase] = &[
    ToyCase {
        label: "one_line",
        size: (100, 34),
        lines: &[(12, 9, "KRGB")],
        text: "Lati",
    },
    ToyCase {
        label: "two_lines",
        size: (120, 76),
        lines: &[(8, 8, "KRGGB"), (20, 46, "BKR")],
        text: "Latti iLa",
    },
    ToyCase {
        label: "three_lines",
        size: (150, 116),
        lines: &[(60, 84, "GG"), (10, 10, "RKBR"), (30, 46, "KKK")],
        text: "aLia LLL tt",
    },
];

fn toy_crop(case: &ToyCase) -> DynamicImage {
    DynamicImage::ImageRgb8(draw(case.size.0, case.size.1, case.lines))
}

fn one_line_crop() -> DynamicImage {
    toy_crop(&TOY_CASES[0])
}

// ------------------------------------------------------------------ the toy pipeline end to end

/// §16.57 item 1 (the engine returns the recognised line texts joined into one string, as the
/// reference `run_variant(rgb, "O1")` does) through REAL `ort` sessions: the detector tensor goes
/// in as NCHW [1,3,H,W], the map comes back row-major at the detector input's size, each line is
/// read in O1 order, the recogniser's [1,T,838] rows are decoded. Measured (`mutations.txt`): a
/// recogniser input built as [1,3,W,48], classes read from the time dimension, a grey crop, or the
/// detector scale 1.0 each change at least one of these texts; a detector input built as [1,3,W,H]
/// makes `recognize` return an error through the wrapper's `[1,1,H,W]` shape check (it does NOT
/// change the text: with that check also removed the toy texts are unchanged, only the opt-in
/// real-weights tests catch it by value).
#[test]
fn the_engine_reads_each_toy_crop_as_the_reference_pipeline_does() {
    let engine = ok_engine();
    for case in TOY_CASES {
        let text = engine
            .recognize(&toy_crop(case))
            .unwrap_or_else(|e| panic!("{}: {e:?}", case.label));
        assert_eq!(text, case.text, "{}", case.label);
    }
}

/// §16.57 item 3, "Not an error: zero detected lines returns empty text" -- through the real
/// sessions (the producer's `blank` case: 0 kept boxes, text '').
#[test]
fn a_blank_crop_reads_as_empty_text_not_an_error() {
    let engine = ok_engine();
    let blank = DynamicImage::ImageRgb8(RgbImage::from_pixel(80, 40, Rgb([255, 255, 255])));
    assert_eq!(
        engine
            .recognize(&blank)
            .expect("a blank crop is not an error"),
        ""
    );
}

// ------------------------------------------------------------------ the two session wrappers

/// The detector wrapper (reference `detect()`'s `DET.run`): `input` is NCHW [1,3,height,width] and
/// the reply is the row-major [height,width] map. Expected values come from the toy's definition
/// (sigmoid(-3 * channel mean), evaluated here in f64), not from the code under test. The channel
/// mean takes 18 distinct values over the 24 pixels, so a channel-last read ([H,W,3]) changes the
/// map. An input SHAPE of [1,3,W,H] over the same buffer does not change this toy's values (a
/// per-position channel mean of an unchanged buffer); it fails here only through the wrapper's
/// own check that the reply is [1,1,H,W] (PLAN.md section 4), and its value-level pin is the
/// opt-in real-weights file.
#[test]
fn the_detector_session_takes_nchw_input_and_returns_the_row_major_map() {
    let det = LatinDetectorSession::from_path(&toy("det_ok.onnx")).expect("toy detector builds");
    let (w, h) = (6_usize, 4_usize);
    let value = |c: usize, y: usize, x: usize| 0.1 * c as f32 + 0.3 * y as f32 - 0.2 * x as f32;
    let mut input = Vec::with_capacity(3 * h * w);
    for c in 0..3 {
        for y in 0..h {
            for x in 0..w {
                input.push(value(c, y, x));
            }
        }
    }
    let map = det
        .probability_map(&input, w as u32, h as u32)
        .expect("the toy detector runs");
    assert_eq!(map.len(), w * h);
    for y in 0..h {
        for x in 0..w {
            let mean = (0..3).map(|c| value(c, y, x) as f64).sum::<f64>() / 3.0;
            let want = 1.0 / (1.0 + (3.0 * mean).exp());
            let got = map[y * w + x] as f64;
            assert!(
                (got - want).abs() < 1e-5,
                "map[{y}][{x}] = {got}, expected {want}"
            );
        }
    }
}

/// Toy prototypes, mean value per input channel (`oracle/lo4b_toy_models.py` `PROTO`, channel
/// order as the recogniser receives it) and their classes in `["<blank>"] + dict + [" "]`.
const PROTO_CLASSES: &[([f32; 3], usize)] = &[
    ([0.85, 0.85, 0.85], 0),  // blank
    ([0.0, 0.0, 0.0], 22),    // 'L'
    ([0.0, -0.05, 0.65], 37), // 'a'
    ([0.0, 0.65, 0.0], 56),   // 't'
    ([0.65, -0.05, 0.0], 45), // 'i'
];

/// The recogniser wrapper (reference `rec_text()`'s `REC.run`): `input` is NCHW [1,3,48,width];
/// the reply is the row-major [T,classes] buffer and `classes`. With the toy, T equals the width and
/// column k is classified by its own prototype, so the argmax sequence pins both the layout of the
/// input and the row-major reading of the output.
#[test]
fn the_recogniser_session_takes_nchw_input_and_returns_one_838_class_row_per_time_step() {
    let rec =
        LatinRecognizerSession::from_path(&toy("rec_ok.onnx")).expect("toy recogniser builds");
    let width = PROTO_CLASSES.len();
    let mut input = vec![0.0_f32; 3 * 48 * width];
    for c in 0..3 {
        for y in 0..48 {
            for (x, (proto, _)) in PROTO_CLASSES.iter().enumerate() {
                input[(c * 48 + y) * width + x] = proto[c];
            }
        }
    }
    let (scores, classes) = rec
        .class_scores(&input, width as u32)
        .expect("the toy recogniser runs");
    assert_eq!(classes, 838);
    assert_eq!(scores.len(), width * 838);
    let argmax: Vec<usize> = scores
        .chunks(838)
        .map(|row| {
            row.iter()
                .enumerate()
                .fold((0, f32::NEG_INFINITY), |best, (i, &v)| {
                    if v > best.1 {
                        (i, v)
                    } else {
                        best
                    }
                })
                .0
        })
        .collect();
    let want: Vec<usize> = PROTO_CLASSES.iter().map(|&(_, class)| class).collect();
    assert_eq!(argmax, want);
}

/// The engine reports the I/O metadata of the files it opened (the mechanism of
/// `crate::onnx::TensorMeta`); values as onnxruntime reports them for the toy files
/// (`lo4b_toy_models.out`), symbolic dimensions as -1.
#[test]
fn the_engine_reports_the_io_metadata_of_both_toy_models() {
    let engine = ok_engine();
    let brief = |metas: &[pc_ocr::onnx::TensorMeta]| -> Vec<(String, Vec<i64>, String)> {
        metas
            .iter()
            .map(|m| (m.name.clone(), m.shape.clone(), m.element_type.clone()))
            .collect()
    };
    let t = |name: &str, shape: &[i64]| vec![(name.to_string(), shape.to_vec(), "f32".to_string())];
    assert_eq!(brief(engine.detector().inputs()), t("x", &[-1, 3, -1, -1]));
    assert_eq!(
        brief(engine.detector().outputs()),
        t("fetch_name_0", &[-1, 1, -1, -1])
    );
    assert_eq!(
        brief(engine.recognizer().inputs()),
        t("x", &[-1, 3, 48, -1])
    );
    assert_eq!(
        brief(engine.recognizer().outputs()),
        t("fetch_name_0", &[-1, -1, 838])
    );
    assert_eq!((LATIN_INPUT_NAME, LATIN_OUTPUT_NAME), ("x", "fetch_name_0"));
}

// ------------------------------------------------------------------ run-fatal at construction

/// §16.57 item 3: "a model file missing" is run-fatal at construction. That the error names the
/// missing detector file and not the (present) recogniser is this plan's choice (PLAN.md D12), not
/// spec text.
#[test]
fn a_missing_detector_file_is_run_fatal_and_names_that_file() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("PP-OCRv3_mobile_det.onnx");
    let rec = toy("rec_ok.onnx");
    let message = model_message(LatinOcrEngine::from_paths(&missing, &rec));
    assert!(
        message.contains(&missing.display().to_string()),
        "{message}"
    );
    assert!(!message.contains(&rec.display().to_string()), "{message}");
}

/// §16.57 item 3: "a model file missing", the recogniser side (message content: PLAN.md D12).
#[test]
fn a_missing_recogniser_file_is_run_fatal_and_names_that_file() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("latin_PP-OCRv5_mobile_rec.onnx");
    let det = toy("det_ok.onnx");
    let message = model_message(LatinOcrEngine::from_paths(&det, &missing));
    assert!(
        message.contains(&missing.display().to_string()),
        "{message}"
    );
    assert!(!message.contains(&det.display().to_string()), "{message}");
}

/// §16.57 item 3: "an ONNX load failure" is run-fatal at construction (detector side; that the
/// message names the file is PLAN.md D12, not spec text).
#[test]
fn a_detector_file_that_is_not_onnx_is_run_fatal_and_names_that_file() {
    let dir = tempfile::tempdir().unwrap();
    let garbage = dir.path().join("det.onnx");
    std::fs::write(&garbage, b"not an ONNX graph").unwrap();
    let message = model_message(LatinOcrEngine::from_paths(&garbage, &toy("rec_ok.onnx")));
    assert!(
        message.contains(&garbage.display().to_string()),
        "{message}"
    );
}

/// §16.57 item 3: "an ONNX load failure", recogniser side (message content: PLAN.md D12).
#[test]
fn a_recogniser_file_that_is_not_onnx_is_run_fatal_and_names_that_file() {
    let dir = tempfile::tempdir().unwrap();
    let garbage = dir.path().join("rec.onnx");
    std::fs::write(&garbage, b"not an ONNX graph").unwrap();
    let message = model_message(LatinOcrEngine::from_paths(&toy("det_ok.onnx"), &garbage));
    assert!(
        message.contains(&garbage.display().to_string()),
        "{message}"
    );
}

/// §16.57 item 3: "wrong input or output names" are run-fatal at construction. The toy differs from
/// `det_ok.onnx` only by its input name (`images`). That the message names the file and the name
/// found is this plan's choice (PLAN.md D12), not spec text; the same holds for the three tests
/// below.
#[test]
fn a_detector_input_not_named_x_is_run_fatal() {
    let det = toy("det_bad_input_name.onnx");
    let message = model_message(LatinOcrEngine::from_paths(&det, &toy("rec_ok.onnx")));
    assert!(message.contains(&det.display().to_string()), "{message}");
    assert!(message.contains("images"), "{message}");
}

/// §16.57 item 3, wrong output name on the detector (`maps` instead of `fetch_name_0`).
#[test]
fn a_detector_output_not_named_fetch_name_0_is_run_fatal() {
    let det = toy("det_bad_output_name.onnx");
    let message = model_message(LatinOcrEngine::from_paths(&det, &toy("rec_ok.onnx")));
    assert!(message.contains(&det.display().to_string()), "{message}");
    assert!(message.contains("maps"), "{message}");
}

/// §16.57 item 3, wrong input name on the recogniser (`pixel_values` instead of `x`).
#[test]
fn a_recogniser_input_not_named_x_is_run_fatal() {
    let rec = toy("rec_bad_input_name.onnx");
    let message = model_message(LatinOcrEngine::from_paths(&toy("det_ok.onnx"), &rec));
    assert!(message.contains(&rec.display().to_string()), "{message}");
    assert!(message.contains("pixel_values"), "{message}");
}

/// §16.57 item 3, wrong output name on the recogniser (`logits` instead of `fetch_name_0`).
#[test]
fn a_recogniser_output_not_named_fetch_name_0_is_run_fatal() {
    let rec = toy("rec_bad_output_name.onnx");
    let message = model_message(LatinOcrEngine::from_paths(&toy("det_ok.onnx"), &rec));
    assert!(message.contains(&rec.display().to_string()), "{message}");
    assert!(message.contains("logits"), "{message}");
}

/// §16.57 item 3: "a recogniser class dimension other than 838" is run-fatal at construction, not
/// discovered per box. The toy is `rec_ok.onnx` with 837 classes. That the message names the file
/// and the class count found is this plan's choice (PLAN.md D12), not spec text. The toy's file
/// name itself contains "837", so the count is looked for in the message with the path removed.
#[test]
fn a_recogniser_with_837_classes_is_run_fatal() {
    let rec = toy("rec_837_classes.onnx");
    let message = model_message(LatinOcrEngine::from_paths(&toy("det_ok.onnx"), &rec));
    let path = rec.display().to_string();
    assert!(message.contains(&path), "{message}");
    let without_path = message.replace(&path, "");
    assert!(without_path.contains("837"), "{message}");
}

/// §16.57 item 3, read as: a class dimension that the session cannot state as 838 is "other than
/// 838". That reading is this plan's choice (PLAN.md decision D3; contested, see there), not spec
/// text: the spec does not say what a symbolic dimension is. The toy's class dimension is symbolic
/// in the session metadata (onnxruntime reports -1; `lo4b_toy_models.out`). Message content: D12.
#[test]
fn a_recogniser_whose_class_dimension_is_symbolic_is_run_fatal() {
    let rec = toy("rec_symbolic_classes.onnx");
    let message = model_message(LatinOcrEngine::from_paths(&toy("det_ok.onnx"), &rec));
    assert!(message.contains(&rec.display().to_string()), "{message}");
}

/// §16.57 item 3: "`device = \"cuda\"` with the Latin engine" is run-fatal at construction (no
/// silent fallback, §16.22 item 5(c)) -- with two valid models, so only the device can be the
/// reason. That the message names the device and the remedy, the exact text `device = "cpu"`, is
/// this plan's choice (PLAN.md D12), not spec text.
#[test]
fn device_cuda_is_run_fatal_even_with_two_valid_models() {
    let message = model_message(LatinOcrEngine::from_paths_for_device(
        &toy("det_ok.onnx"),
        &toy("rec_ok.onnx"),
        Device::Cuda,
    ));
    assert!(message.to_lowercase().contains("cuda"), "{message}");
    assert!(message.contains(r#"device = "cpu""#), "{message}");
}

/// The other half of the device rule: `device = "cpu"` builds (so the refusal above is about CUDA,
/// not a constructor that refuses every device).
#[test]
fn device_cpu_builds_an_engine_that_reads_the_toy_crop() {
    let engine = LatinOcrEngine::from_paths_for_device(
        &toy("det_ok.onnx"),
        &toy("rec_ok.onnx"),
        Device::Cpu,
    )
    .expect("cpu is the Latin engine's device");
    assert_eq!(engine.recognize(&one_line_crop()).unwrap(), "Lati");
}

// ------------------------------------------------------------------ per box at run time

fn inference_error(result: Result<String, StageError>) -> String {
    match result {
        Err(StageError::Inference(message)) => message,
        other => panic!("expected a per-box StageError::Inference, got {other:?}"),
    }
}

/// §16.57 item 3: "an empty or zero-size crop" is per box -- and per box means the engine is still
/// usable for the next box (fail-open, §9.3 step 7): the same engine then reads a crop correctly.
#[test]
fn a_zero_size_crop_is_a_per_box_error_and_the_engine_still_reads_the_next_box() {
    let engine = ok_engine();
    for (w, h) in [(0, 10), (10, 0), (0, 0)] {
        let empty = DynamicImage::ImageRgb8(RgbImage::new(w, h));
        inference_error(engine.recognize(&empty));
    }
    assert_eq!(engine.recognize(&one_line_crop()).unwrap(), "Lati");
}

/// §16.57 item 3: "an ORT run error" is per box, detector side. `det_size64_only.onnx` declares its
/// input as exactly [1,3,64,64], so onnxruntime refuses the one-line crop's 256 x 128 detector input
/// at run time (the producer asserts such a refusal); construction succeeded, so this is not
/// run-fatal.
#[test]
fn a_detector_run_error_is_a_per_box_inference_error() {
    let engine = LatinOcrEngine::from_paths(&toy("det_size64_only.onnx"), &toy("rec_ok.onnx"))
        .expect("names are valid, so construction succeeds");
    inference_error(engine.recognize(&one_line_crop()));
}

/// §16.57 item 3: "an ORT run error" is per box, recogniser side. `rec_width16_only.onnx` declares its input width as
/// exactly 16, so onnxruntime refuses the one-line crop's wider recogniser input at run time (the
/// producer asserts the refusal); construction succeeded, so this is not run-fatal.
#[test]
fn a_recogniser_run_error_is_a_per_box_inference_error() {
    let engine = LatinOcrEngine::from_paths(&toy("det_ok.onnx"), &toy("rec_width16_only.onnx"))
        .expect("names and class dimension are valid, so construction succeeds");
    inference_error(engine.recognize(&one_line_crop()));
}

/// §16.57 item 3: "a decode buffer of the wrong size" is per box. `det_half_map.onnx` returns a map
/// of half the asked width and height.
#[test]
fn a_detector_map_of_the_wrong_size_is_a_per_box_inference_error() {
    let engine = LatinOcrEngine::from_paths(&toy("det_half_map.onnx"), &toy("rec_ok.onnx"))
        .expect("names are valid, so construction succeeds");
    inference_error(engine.recognize(&one_line_crop()));
}

/// §16.57 item 3: "a non-finite value in the detector map" is per box (`det_inf_map.onnx` divides
/// the map by zero).
#[test]
fn a_non_finite_detector_map_is_a_per_box_inference_error() {
    let engine = LatinOcrEngine::from_paths(&toy("det_inf_map.onnx"), &toy("rec_ok.onnx"))
        .expect("names are valid, so construction succeeds");
    inference_error(engine.recognize(&one_line_crop()));
}

/// §16.57 item 3: "a non-finite value in the ... recogniser output" is per box
/// (`rec_inf_scores.onnx` has a +inf bias on class 5).
#[test]
fn a_non_finite_recogniser_score_is_a_per_box_inference_error() {
    let engine = LatinOcrEngine::from_paths(&toy("det_ok.onnx"), &toy("rec_inf_scores.onnx"))
        .expect("names and class dimension are valid, so construction succeeds");
    inference_error(engine.recognize(&one_line_crop()));
}

// ------------------------------------------------------------------ thread safety

fn assert_send_sync<T: Send + Sync>() {}

/// `OcrEngine: Send + Sync` (engine.rs: one engine is shared across the rayon image threads, §4.5).
/// Compile-time: the engine and both session wrappers are `Send + Sync`, and the engine is usable as
/// a shared `dyn OcrEngine`.
#[test]
fn the_engine_and_its_sessions_are_send_and_sync() {
    assert_send_sync::<LatinOcrEngine>();
    assert_send_sync::<LatinDetectorSession>();
    assert_send_sync::<LatinRecognizerSession>();
    let shared: Arc<dyn OcrEngine> = Arc::new(ok_engine());
    assert_eq!(shared.recognize(&one_line_crop()).unwrap(), "Lati");
}

/// The shared engine under concurrent use: 8 threads, each reading every toy crop 4 times through
/// one `Arc<dyn OcrEngine>`, all get the reference texts (the two `Mutex`-guarded sessions are
/// neither deadlocked nor mixed up between threads).
#[test]
fn eight_threads_sharing_one_engine_all_read_the_reference_texts() {
    let shared: Arc<dyn OcrEngine> = Arc::new(ok_engine());
    let handles: Vec<_> = (0..8)
        .map(|t| {
            let engine = Arc::clone(&shared);
            std::thread::spawn(move || {
                let mut results = Vec::new();
                for round in 0..4 {
                    // threads start at different cases so different sessions are busy at once
                    for k in 0..TOY_CASES.len() {
                        let case = &TOY_CASES[(k + t + round) % TOY_CASES.len()];
                        results.push((case.label, engine.recognize(&toy_crop(case)).unwrap()));
                    }
                }
                results
            })
        })
        .collect();
    let mut checked = 0;
    for handle in handles {
        for (label, text) in handle.join().expect("no thread panicked") {
            let want = TOY_CASES.iter().find(|c| c.label == label).unwrap().text;
            assert_eq!(text, want, "{label}");
            checked += 1;
        }
    }
    assert_eq!(checked, 8 * 4 * 3);
}
