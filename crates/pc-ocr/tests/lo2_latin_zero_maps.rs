//! Zero-size detector maps (spec §16.57 item 3: a detector map of the wrong shape is a per-box
//! error, never a panic).
//!
//! ADDITIVE to the frozen `lo2_latin_lines.rs`, added after the independent review of the LO-1/LO-2
//! implementation, which found the empty-map guard in `line_boxes` untested: with `width == 0` and
//! `height > 0` and empty data, `checked_mul` gives 0, which equals `data.len()`, so only the
//! explicit guard stands between that input and `chunks_exact(0)`, which panics. Not part of the
//! 2026-12-01 freeze.

use pc_core::StageError;
use pc_ocr::latin::db::{line_boxes, ProbMap};
use pc_ocr::latin::params::FROZEN_DB_PARAMS;

#[test]
fn a_map_with_zero_width_is_an_inference_error_not_a_panic() {
    let map = ProbMap {
        width: 0,
        height: 8,
        data: &[],
    };
    let result = line_boxes(&map, 32, 32, 0, 0, &FROZEN_DB_PARAMS);
    assert!(
        matches!(result, Err(StageError::Inference(_))),
        "{result:?}"
    );
}

#[test]
fn a_map_with_zero_height_is_an_inference_error_not_a_panic() {
    let map = ProbMap {
        width: 8,
        height: 0,
        data: &[],
    };
    let result = line_boxes(&map, 32, 32, 0, 0, &FROZEN_DB_PARAMS);
    assert!(
        matches!(result, Err(StageError::Inference(_))),
        "{result:?}"
    );
}

#[test]
fn a_map_with_both_sides_zero_is_an_inference_error_not_a_panic() {
    let map = ProbMap {
        width: 0,
        height: 0,
        data: &[],
    };
    let result = line_boxes(&map, 32, 32, 0, 0, &FROZEN_DB_PARAMS);
    assert!(
        matches!(result, Err(StageError::Inference(_))),
        "{result:?}"
    );
}
