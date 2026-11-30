//! Task CR-2 -- §8.3 step 6's false-positive filter with the optional confidence rescue
//! (spec §16.56, PENDING ratification; maintainer decision 2026-11-30): a block is kept when
//! `mask_coverage >= min_mask_coverage` OR, with rescue on, `confidence >= threshold`.
//! `confidence_rescue_threshold = 0.0` is OFF.
//!
//! FROZEN once committed. Every expected rect, confidence and coverage below is a literal
//! fixed by the synthetic fixture, never read back from the stage under test.
//!
//! Fixture (64x64, mask from `common::synthetic_raw_mask`: 255 over `COVERED_RECT`
//! `[8,8,24,24)`, 0 elsewhere), in detector order:
//!
//! | block | rect            | coverage | confidence | default | rescue 0.7 |
//! |-------|-----------------|----------|------------|---------|------------|
//! | HIGH  | `[40,40,56,56)` | 0.0      | 0.95       | dropped | KEPT       |
//! | LOW   | `[40,8,56,24)`  | 0.0      | 0.5        | dropped | dropped    |
//! | COV   | `[8,8,24,24)`   | 1.0      | 0.45       | kept    | kept       |
//!
//! Coverage 0.0 in BOTH modes: neither rect touches the saturated area or its 3px Simple
//! dilation (which ends at x = 27), and the Annotation operand is the unrefined mask, zero
//! there by construction. COV's confidence (0.45) is below every rescue threshold used here,
//! so COV survives on coverage alone.

mod common;

use common::{memory_input, synthetic_page, synthetic_raw_mask, COVERED_RECT, REPLAY_SIZE};
use pc_config::MaskRefineMode;
use pc_core::Rect;
use pc_detect::{DetectInput, MockDetector, RawBlock};

const HIGH_RECT: Rect = Rect {
    x1: 40,
    y1: 40,
    x2: 56,
    y2: 56,
};
const LOW_RECT: Rect = Rect {
    x1: 40,
    y1: 8,
    x2: 56,
    y2: 24,
};

fn three_blocks() -> Vec<RawBlock> {
    vec![
        RawBlock {
            rect: HIGH_RECT,
            class_index: 0,
            confidence: 0.95,
        },
        RawBlock {
            rect: LOW_RECT,
            class_index: 0,
            confidence: 0.5,
        },
        RawBlock {
            rect: COVERED_RECT,
            class_index: 1,
            confidence: 0.45,
        },
    ]
}

fn input(mode: MaskRefineMode, threshold: Option<f64>) -> DetectInput {
    let mut input = memory_input(synthetic_page(REPLAY_SIZE.0, REPLAY_SIZE.1));
    input.config.mask_refine_mode = mode;
    // `None` = inherit `TextDetectorConfig::default()` untouched, so the default-OFF test
    // exercises the real default rather than a value this file chose.
    if let Some(threshold) = threshold {
        input.config.confidence_rescue_threshold = threshold;
    }
    input
}

fn run(blocks: Vec<RawBlock>, input: DetectInput) -> pc_detect::DetectOutput {
    let detector = MockDetector::new()
        .with_blocks(blocks)
        .with_mask(synthetic_raw_mask());
    pc_detect::run(input, &detector).expect("detection succeeds")
}

fn kept_rects(output: &pc_detect::DetectOutput) -> Vec<Rect> {
    output.page.blocks.iter().map(|block| block.rect).collect()
}

const BOTH_MODES: [MaskRefineMode; 2] = [MaskRefineMode::Simple, MaskRefineMode::Annotation];

#[test]
// Requirement R1 (default OFF): with the shipped `TextDetectorConfig::default()`, a
// zero-coverage block is dropped even at confidence 0.95 -- identity, not a count, so a
// swap of which block survives also fails.
fn default_config_drops_a_zero_coverage_block_even_at_confidence_0_95() {
    for mode in BOTH_MODES {
        let output = run(three_blocks(), input(mode, None));
        assert_eq!(kept_rects(&output), vec![COVERED_RECT], "{mode:?}");
        assert_eq!(output.analytics.blocks_detected, 3, "{mode:?}");
        assert_eq!(output.analytics.blocks_kept, 1, "{mode:?}");
    }
}

#[test]
// Requirement R2 (the sentinel): an EXPLICIT 0.0 means OFF, not "keep every block whose
// confidence is >= 0". Fails if the implementation drops the `> 0.0` guard.
fn an_explicit_threshold_of_0_0_is_off_and_rescues_nothing() {
    for mode in BOTH_MODES {
        let output = run(three_blocks(), input(mode, Some(0.0)));
        assert_eq!(kept_rects(&output), vec![COVERED_RECT], "{mode:?}");
    }
}

#[test]
// Requirement R3 (ON keeps it), in BOTH refine modes so an OR wired into only one
// `coverage_mask` branch fails: at threshold 0.7 the zero-coverage 0.95 block is kept, in
// detector order ahead of COV, and is reported with its REAL coverage 0.0 and confidence
// 0.95 -- rescue must not fake a passing coverage value.
fn rescue_at_0_7_keeps_the_zero_coverage_0_95_block_with_its_real_coverage() {
    for mode in BOTH_MODES {
        let output = run(three_blocks(), input(mode, Some(0.7)));
        assert_eq!(
            kept_rects(&output),
            vec![HIGH_RECT, COVERED_RECT],
            "{mode:?}"
        );
        let rescued = &output.page.blocks[0];
        assert_eq!(rescued.mask_coverage, 0.0, "{mode:?}");
        assert_eq!(rescued.confidence, 0.95, "{mode:?}");
        assert_eq!(output.analytics.blocks_detected, 3, "{mode:?}");
        assert_eq!(output.analytics.blocks_kept, 2, "{mode:?}");
    }
}

#[test]
// Requirement R4a: rescue is an OR, not a replacement -- a block below BOTH thresholds
// (coverage 0.0 < 0.1, confidence 0.5 < 0.7) is still dropped with rescue on.
fn rescue_on_still_drops_a_block_below_both_thresholds() {
    for mode in BOTH_MODES {
        let output = run(three_blocks(), input(mode, Some(0.7)));
        assert!(
            !kept_rects(&output).contains(&LOW_RECT),
            "{mode:?}: {:?}",
            kept_rects(&output)
        );
    }
}

#[test]
// Requirement R4b: a block at or above the 0.1 coverage threshold is kept regardless of its
// confidence -- COV has confidence 0.45, below the rescue threshold, and survives with rescue
// off, at 0.7, and at the strictest legal value 1.0. Fails if rescue-on turns the rule into
// an AND or into a confidence-only gate.
fn a_covered_block_is_kept_regardless_of_confidence_with_rescue_off_or_on() {
    for mode in BOTH_MODES {
        for threshold in [None, Some(0.7), Some(1.0)] {
            let output = run(three_blocks(), input(mode, threshold));
            assert!(
                kept_rects(&output).contains(&COVERED_RECT),
                "{mode:?} threshold {threshold:?}: {:?}",
                kept_rects(&output)
            );
        }
    }
}

#[test]
// Requirement R9 (boundary, `>=` not `>`, compared in the detector's own f32 domain): at
// threshold 0.7 a zero-coverage block whose confidence is EXACTLY 0.7_f32 is kept, and one at
// 0.699_f32 is dropped.
//
// Each half can fail on its own: `>` drops the 0.7 block; a comparison widened to f64
// (`f64::from(conf) >= 0.7`) also drops it, because 0.7_f32 widens to 0.699999988...; a
// threshold rounded down or a `>= threshold - eps` keeps the 0.699 block.
fn rescue_threshold_is_inclusive_at_exactly_0_7_in_f32() {
    let blocks = vec![
        RawBlock {
            rect: HIGH_RECT,
            class_index: 0,
            confidence: 0.7,
        },
        RawBlock {
            rect: LOW_RECT,
            class_index: 0,
            confidence: 0.699,
        },
    ];
    for mode in BOTH_MODES {
        let output = run(blocks.clone(), input(mode, Some(0.7)));
        assert_eq!(kept_rects(&output), vec![HIGH_RECT], "{mode:?}");
    }
}

#[test]
// Requirement R9, the top end: threshold 1.0 (legal per R5) rescues a block at confidence 1.0
// and nothing below it -- the inclusive comparison holds at the closed upper bound, so 1.0 is
// a usable "only certain blocks" setting rather than a second OFF value.
fn rescue_threshold_1_0_keeps_only_a_confidence_1_0_block() {
    let blocks = vec![
        RawBlock {
            rect: HIGH_RECT,
            class_index: 0,
            confidence: 1.0,
        },
        RawBlock {
            rect: LOW_RECT,
            class_index: 0,
            confidence: 0.999,
        },
    ];
    let output = run(blocks, input(MaskRefineMode::Simple, Some(1.0)));
    assert_eq!(kept_rects(&output), vec![HIGH_RECT]);
}

#[test]
// Requirement R6 (DetectInput serde): `DetectInput` carries the threshold inside its `config`
// and it survives a JSON round trip (§3: "a checkpoint records exactly which settings produced
// it").
fn detect_input_round_trips_the_rescue_threshold_through_json() {
    let scratch = tempfile::TempDir::new().expect("temp dir");
    let source_path = scratch.path().join("source.png");
    synthetic_page(8, 8)
        .save(&source_path)
        .expect("write source");
    let mut original = input(MaskRefineMode::Simple, Some(0.7));
    original.source = pc_core::ImageHandle::from_path(&source_path);

    let json = serde_json::to_string(&original).expect("DetectInput is Serialize");
    let restored: DetectInput = serde_json::from_str(&json).expect("DetectInput is Deserialize");
    assert_eq!(restored.config.confidence_rescue_threshold, 0.7);
    assert_eq!(restored.config, original.config);
}

#[test]
// Requirement R6, backward compatibility: a `DetectInput` serialized BEFORE this key existed
// (its `config` object lacks `confidence_rescue_threshold`) still deserializes, with rescue
// OFF. The key is removed from real serializer output rather than hand-writing the JSON, so
// the test tracks every other field's real shape.
fn a_detect_input_json_without_the_rescue_key_deserializes_with_rescue_off() {
    let scratch = tempfile::TempDir::new().expect("temp dir");
    let source_path = scratch.path().join("source.png");
    synthetic_page(8, 8)
        .save(&source_path)
        .expect("write source");
    let mut original = input(MaskRefineMode::Simple, Some(0.7));
    original.source = pc_core::ImageHandle::from_path(&source_path);

    let mut value = serde_json::to_value(&original).expect("DetectInput is Serialize");
    let removed = value["config"]
        .as_object_mut()
        .expect("config serializes as an object")
        .remove("confidence_rescue_threshold");
    assert_eq!(
        removed,
        Some(serde_json::json!(0.7)),
        "the key must have been present under this exact name before removal"
    );

    let restored: DetectInput =
        serde_json::from_value(value).expect("a pre-rescue DetectInput still deserializes");
    assert_eq!(restored.config.confidence_rescue_threshold, 0.0);
}
