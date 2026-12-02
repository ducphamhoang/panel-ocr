//! Task LO-4b -- `pc_ocr::latin::engine::LatinOcrFactory` (spec §16.57 item 2: "`ocr_language` ...
//! does not choose the engine; a selected Latin engine reads every box"). Kept in its own file
//! because whether the factory type belongs to LO-4b or to the CLI-wiring task is a design decision
//! (PLAN.md D7): if it moves, this file moves with it, unchanged. Runs in the `onnx` tier with the
//! toy models of `lo4b_latin_engine.rs`.
//!
//! FROZEN once committed (CLAUDE.md step 2).
#![cfg(feature = "onnx")]

use image::{DynamicImage, Rgb, RgbImage};
use pc_core::Language;
use pc_ocr::latin::engine::{LatinOcrEngine, LatinOcrFactory};
use pc_ocr::{OcrEngine, OcrEngineFactory};
use std::path::Path;

fn data(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/lo4b")
        .join(name)
}

/// The `one_line` toy crop of `lo4b_latin_engine.rs` (black, red, green, blue blocks on a rule),
/// whose reference text is "Lati" (`lo4b_toy_cases.out`).
fn one_line_crop() -> DynamicImage {
    let mut img = RgbImage::from_pixel(100, 34, Rgb([255, 255, 255]));
    let colours = [
        Rgb([0, 0, 0]),
        Rgb([255, 0, 0]),
        Rgb([0, 255, 0]),
        Rgb([0, 0, 255]),
    ];
    for (k, colour) in colours.into_iter().enumerate() {
        let x0 = 12 + 14 * k as u32;
        for y in 9..23 {
            for x in x0..x0 + 10 {
                img.put_pixel(x, y, colour);
            }
        }
    }
    for y in 23..26 {
        for x in 12..12 + 14 * 4 - 4 {
            img.put_pixel(x, y, Rgb([0, 0, 0]));
        }
    }
    DynamicImage::ImageRgb8(img)
}

/// The route after `route` in a walk over the unknown language (`None`) and every
/// `pc_core::Language` value. The `match` has no wildcard arm, so a new `Language` variant stops
/// this file compiling until it gets an arm here (and with it a place in the walk); that is what
/// keeps "every language" in the test name true.
fn next_route(route: Option<Language>) -> Option<Option<Language>> {
    match route {
        None => Some(Some(Language::Japanese)),
        Some(Language::Japanese) => Some(Some(Language::English)),
        Some(Language::English) => None,
    }
}

/// `None` followed by every `Language`, from [`next_route`].
fn every_route() -> Vec<Option<Language>> {
    let mut routes = vec![None];
    while let Some(next) = next_route(*routes.last().unwrap()) {
        routes.push(next);
    }
    routes
}

/// Every language the pipeline can route, and the unknown language, get the one Latin engine (the
/// same object, by address), and it reads the toy crop. The language list comes from the
/// exhaustive [`next_route`]; the hard-coded 3 is the anti-vacuity count (unknown + 2 variants)
/// and must change with the enum. Unlike `lo4b_latin_engine.rs`, this file does NOT hash the toy
/// model files it opens (no sha256 check against the producer's digests).
#[test]
fn the_latin_factory_routes_every_language_and_the_unknown_one_to_its_engine() {
    let engine = LatinOcrEngine::from_paths(&data("det_ok.onnx"), &data("rec_ok.onnx"))
        .expect("toy engine builds");
    let factory = LatinOcrFactory::new(engine);
    let routes = every_route();
    assert_eq!(routes.len(), 3, "{routes:?}");
    let engines: Vec<&dyn OcrEngine> = routes
        .iter()
        .map(|lang| {
            factory
                .engine_for(*lang)
                .unwrap_or_else(|| panic!("{lang:?} has no engine"))
        })
        .collect();
    for e in &engines[1..] {
        assert!(std::ptr::addr_eq(
            *e as *const dyn OcrEngine,
            engines[0] as *const dyn OcrEngine
        ));
    }
    assert_eq!(engines[0].recognize(&one_line_crop()).unwrap(), "Lati");
}
