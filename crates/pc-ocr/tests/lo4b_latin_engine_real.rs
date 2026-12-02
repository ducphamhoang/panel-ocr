//! Task LO-4b -- OPT-IN real-weights tests of the Latin OCR engine (spec §16.57 items 1, 3 and 4).
//! Every test is `#[ignore]`: run them with
//!
//! ```text
//! PANEL_OCR_LATIN_DETECTOR=/path/PP-OCRv3_mobile_det.onnx \
//! PANEL_OCR_LATIN_RECOGNIZER=/path/latin_PP-OCRv5_mobile_rec.onnx \
//! cargo test -p pc-ocr --features onnx --test lo4b_latin_engine_real -- --ignored
//! ```
//!
//! The model files come from the environment, never from the repository (§16.57 item 5: no
//! recorded fixture group); each test checks their sha256 against the two digests of the upload
//! bundle and FAILS (does not silently pass) when a variable is unset, so a run with `--ignored`
//! cannot be green without having run (cookbook rule 6).
//!
//! The crops are four synthetic PNGs in `tests/data/lo4b/` (rendered by
//! `oracle/lo4b_make_crops.py`; pixel digests pinned below). Every expected value is printed by
//! `oracle/lo4b_real_cases.py`: the reference of §16.57 item 1 (`detect()`, `run_variant(rgb, "O1")`
//! and `rec_text()` of `order/ocr_order.py`, the post-processing of the frozen v01 `ref.py`) with the
//! real models run by onnxruntime 1.32.0 in Python; the producer also asserts that the verbatim
//! `run_variant(rgb, "O1")` (none of item 7's differences) gives the same text on every crop.
//!
//! Tolerance, and why texts are compared exactly: the Rust tests run onnxruntime through `ort`
//! 2.0.0-rc.12, a different build from the Python one, so float outputs may differ in the last
//! bits. The producer asserts (1) the kept boxes do not change when the map is perturbed by uniform
//! noise of +-1e-3 (8 seeds), and (2) on every time step the best recogniser class beats the second
//! by at least 1e-3 (measured minimum 0.1003). The map test below allows 1e-4 per sampled value, ten
//! times inside (1); a drift that large would fail that test first, with a clear message, instead of
//! surfacing as a different text.
//!
//! FROZEN once committed (CLAUDE.md step 2).
#![cfg(feature = "onnx")]

use image::{DynamicImage, Rgb, RgbImage};
use pc_ocr::latin::compose::{LineDetector, LineRecognizer};
use pc_ocr::latin::ctc::greedy_decode;
use pc_ocr::latin::engine::LatinOcrEngine;
use pc_ocr::latin::params::FROZEN_DB_PARAMS;
use pc_ocr::latin::preprocess::{det_tensor, rec_tensor};
use pc_ocr::OcrEngine;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

const DETECTOR_ENV: &str = "PANEL_OCR_LATIN_DETECTOR";
const RECOGNIZER_ENV: &str = "PANEL_OCR_LATIN_RECOGNIZER";
/// sha256 of the upload bundle's files (spec §16.57 item 4; `hf_upload/SHA256SUMS`).
const DETECTOR_SHA256: &str = "803077781e618a57491d288d7c19454aeb2025b04f4f51dfa78a8811d6b33512";
const RECOGNIZER_SHA256: &str = "81296a50560c324fc698ec3885551124fbaada5bff2f967b4a0993b01a163c5c";

/// Absolute tolerance on a sampled detector-map value (see the module comment).
const MAP_TOLERANCE: f64 = 1e-4;

fn hex_sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn model(env: &str, sha: &str) -> PathBuf {
    let path = std::env::var_os(env).unwrap_or_else(|| {
        panic!(
            "{env} is not set: this opt-in test needs the real model file (see the module comment)"
        )
    });
    let path = PathBuf::from(path);
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(
        hex_sha(&bytes),
        sha,
        "{} is not the pinned model",
        path.display()
    );
    path
}

fn engine() -> LatinOcrEngine {
    LatinOcrEngine::from_paths(
        &model(DETECTOR_ENV, DETECTOR_SHA256),
        &model(RECOGNIZER_ENV, RECOGNIZER_SHA256),
    )
    .expect("the pinned real models build an engine")
}

/// One reference line: (line crop rectangle x, y, w, h; recogniser time steps; line text).
type Line = ((u32, u32, u32, u32), usize, &'static str);

/// One committed crop with everything `oracle/lo4b_real_cases.py` printed for it
/// (evidence: `lo4b_real_cases.out`).
struct RealCase {
    file: &'static str,
    pixels_sha256: &'static str,
    size: (u32, u32),
    det: (u32, u32),
    /// (flat index into the row-major map, reference value: an f32 printed exactly as an f64)
    map_samples: &'static [(usize, f64)],
    lines: &'static [Line],
    text: &'static str,
}

const CASES: &[RealCase] = &[
    RealCase {
        file: "real_one_line.png",
        pixels_sha256: "7dcdf9d6886cbb79386d68a9885b2c5e77a371ee28533b0fa5db249aaa75efed",
        size: (167, 49),
        det: (384, 160),
        map_samples: &[
            (0, 0.0),
            (7919, 0.0),
            (15838, 0.0),
            (23757, 0.0),
            (31676, 1.0),
            (39595, 0.0),
            (47514, 0.0),
            (55433, 0.0),
            (31553, 0.07290512323379517),
            (36218, 0.2456454038619995),
            (30140, 0.44421786069869995),
            (35263, 0.595859944820404),
            (36280, 0.7773689031600952),
            (36278, 0.8684337139129639),
            (30169, 0.9159663915634155),
            (30152, 0.9496618509292603),
        ],
        lines: &[((7, 13, 154, 29), 32, "Hello, world!")],
        text: "Hello, world!",
    },
    RealCase {
        file: "real_two_lines.png",
        pixels_sha256: "638d8dd2ca0171c3afe91b8d5907363ab32ee2d66b574ae23e48d55e44d19959",
        size: (209, 80),
        det: (480, 224),
        map_samples: &[
            (0, 0.0),
            (21359, 0.0),
            (29278, 0.0),
            (50637, 0.0),
            (58556, 0.0),
            (79915, 0.0),
            (87834, 0.0),
            (95753, 0.0),
            (69831, 0.050351887941360474),
            (40732, 0.09205120801925659),
            (45469, 0.19195446372032166),
            (45303, 0.3475381135940552),
            (76054, 0.6368707418441772),
            (39490, 0.8035130500793457),
            (45203, 0.9036248922348022),
            (75985, 0.9491063356399536),
        ],
        lines: &[
            ((9, 16, 191, 24), 48, "WHERE ARE YOU"),
            ((9, 47, 155, 25), 37, "GOING NOW?"),
        ],
        text: "WHERE ARE YOU GOING NOW?",
    },
    RealCase {
        file: "real_three_lines.png",
        pixels_sha256: "6ee4351755973094bf5fe5440de8fc9770da94c733693ed4526a2b481ebbb63b",
        size: (204, 110),
        det: (480, 288),
        map_samples: &[
            (0, 0.0),
            (25199, 0.0),
            (50398, 0.0),
            (58317, 0.0),
            (83516, 0.0),
            (91435, 0.0),
            (116634, 0.0),
            (124553, 0.0),
            (41475, 0.05102565884590149),
            (65913, 0.09660980105400085),
            (68013, 0.1658964455127716),
            (74232, 0.2795926332473755),
            (41516, 0.46058496832847595),
            (42597, 0.7084231376647949),
            (42598, 0.866479754447937),
            (75765, 0.9499797224998474),
        ],
        lines: &[
            ((6, 8, 180, 31), 35, "Ça va très bien,"),
            ((5, 40, 192, 33), 35, "merci beaucoup."),
            ((6, 72, 84, 29), 17, "Et toi?"),
        ],
        text: "Ça va très bien, merci beaucoup. Et toi?",
    },
    RealCase {
        file: "real_spanish.png",
        pixels_sha256: "6f3cadb27eac258bb6fd978ada70417ff2b2a73c9fe4eba1d173684d18579052",
        size: (223, 88),
        det: (512, 256),
        map_samples: &[
            (0, 0.0),
            (24303, 0.0),
            (48606, 0.0),
            (56525, 0.0),
            (80828, 0.0),
            (88747, 1.0),
            (113050, 0.0),
            (120969, 0.0),
            (42726, 0.05113619565963745),
            (90731, 0.1147698163986206),
            (42742, 0.25938737392425537),
            (42738, 0.43242913484573364),
            (52632, 0.6610794067382812),
            (42413, 0.8193540573120117),
            (80576, 0.9143552184104919),
            (42824, 0.9495835900306702),
        ],
        lines: &[
            ((8, 10, 206, 35), 35, "¿Qué pasó aquí?"),
            ((8, 46, 112, 32), 21, "No lo sé."),
        ],
        text: "¿Qué pasó aquí? No lo sé.",
    },
];

/// The committed crop, after checking its decoded RGB pixels against the producer's digest.
fn crop(case: &RealCase) -> RgbImage {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/lo4b")
        .join(case.file);
    let rgb = image::open(&path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .to_rgb8();
    assert_eq!(rgb.dimensions(), case.size, "{}", case.file);
    assert_eq!(hex_sha(rgb.as_raw()), case.pixels_sha256, "{}", case.file);
    rgb
}

/// The real sessions carry the I/O metadata that the construction checks of §16.57 item 3 assume
/// (input `x`, output `fetch_name_0`, 838 classes), as onnxruntime reports it for the upload
/// bundle's files (symbolic dimensions as -1).
#[test]
#[ignore = "opt-in: needs the real Latin models in PANEL_OCR_LATIN_DETECTOR / PANEL_OCR_LATIN_RECOGNIZER"]
fn the_real_models_report_the_expected_io_metadata() {
    let engine = engine();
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
}

/// The real detector session, given the reference detector input of each crop (`det_tensor`,
/// pinned bit-for-bit by LO-3), returns a map of the detector input's size whose sampled values
/// are within [`MAP_TOLERANCE`] of the Python reference's.
#[test]
#[ignore = "opt-in: needs the real Latin models in PANEL_OCR_LATIN_DETECTOR / PANEL_OCR_LATIN_RECOGNIZER"]
fn the_real_detector_map_matches_the_reference_at_sampled_pixels() {
    let engine = engine();
    for case in CASES {
        let det = det_tensor(&crop(case), &FROZEN_DB_PARAMS).expect("detector input");
        assert_eq!((det.width, det.height), case.det, "{}", case.file);
        let map = engine
            .detector()
            .probability_map(&det.data, det.width, det.height)
            .unwrap_or_else(|e| panic!("{}: {e:?}", case.file));
        assert_eq!(
            map.len(),
            (case.det.0 * case.det.1) as usize,
            "{}",
            case.file
        );
        for &(index, want) in case.map_samples {
            let got = f64::from(map[index]);
            assert!(
                (got - want).abs() <= MAP_TOLERANCE,
                "{} map[{index}] = {got}, reference {want}",
                case.file
            );
        }
    }
}

/// The real recogniser session, given the reference recogniser input of each reference line
/// rectangle (`rec_tensor`), returns 838-class rows, as many time steps as the reference, and the
/// same greedy-decoded line text.
#[test]
#[ignore = "opt-in: needs the real Latin models in PANEL_OCR_LATIN_DETECTOR / PANEL_OCR_LATIN_RECOGNIZER"]
fn the_real_recogniser_reads_each_reference_line_as_the_reference_does() {
    let engine = engine();
    let mut lines = 0;
    for case in CASES {
        let rgb = crop(case);
        for &((x, y, w, h), steps, want) in case.lines {
            let line = image::imageops::crop_imm(&rgb, x, y, w, h).to_image();
            let input = rec_tensor(&line).expect("recogniser input");
            let (scores, classes) = engine
                .recognizer()
                .class_scores(&input.data, input.width)
                .unwrap_or_else(|e| panic!("{} {want:?}: {e:?}", case.file));
            assert_eq!(classes, 838, "{} {want:?}", case.file);
            assert_eq!(scores.len(), steps * 838, "{} {want:?}", case.file);
            assert_eq!(
                greedy_decode(&scores, classes).unwrap(),
                want,
                "{}",
                case.file
            );
            lines += 1;
        }
    }
    assert_eq!(lines, 8);
}

/// §16.57 item 1 end to end with the real models: the engine's text of each crop equals the
/// reference's `run_variant(rgb, "O1")` text.
#[test]
#[ignore = "opt-in: needs the real Latin models in PANEL_OCR_LATIN_DETECTOR / PANEL_OCR_LATIN_RECOGNIZER"]
fn the_real_engine_reads_each_crop_as_the_reference_does() {
    let engine = engine();
    for case in CASES {
        let text = engine
            .recognize(&DynamicImage::ImageRgb8(crop(case)))
            .unwrap_or_else(|e| panic!("{}: {e:?}", case.file));
        assert_eq!(text, case.text, "{}", case.file);
    }
}

/// §16.57 item 3, "zero detected lines returns empty text", with the real detector: a white crop.
#[test]
#[ignore = "opt-in: needs the real Latin models in PANEL_OCR_LATIN_DETECTOR / PANEL_OCR_LATIN_RECOGNIZER"]
fn the_real_engine_reads_a_white_crop_as_empty_text() {
    let engine = engine();
    let white = DynamicImage::ImageRgb8(RgbImage::from_pixel(160, 48, Rgb([255, 255, 255])));
    assert_eq!(engine.recognize(&white).expect("not an error"), "");
}
