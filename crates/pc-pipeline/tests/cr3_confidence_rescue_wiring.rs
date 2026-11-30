//! Task CR-3 -- pipeline wiring of `[text_detector] confidence_rescue_threshold` (spec §16.56,
//! PENDING ratification). `single::process_image` builds the stage's `DetectInput`; this gate
//! proves the PROFILE's value reaches the detect stage, observed at the artifact the stage
//! produces (`#raw.json`), not at the `DetectInput` the pipeline builds (cookbook rule 12).
//!
//! FROZEN once committed.

mod common;

use pc_core::{Output, Rect};
use pc_detect::{MockDetector, RawBlock};
use pc_pipeline::cache::CachePaths;
use pc_pipeline::{PipelineCtx, SharedDetector};
use std::path::Path;
use std::sync::Arc;

/// 40x40 on a 64x64 page: 1600 px, above `box_min_size` (400), so nothing downstream of
/// detection can be what removes it from the checkpoint.
const BLOCK: Rect = Rect {
    x1: 8,
    y1: 8,
    x2: 48,
    y2: 48,
};

/// One block at confidence 0.9 over an all-zero detector mask: coverage 0.0 < 0.1, so the
/// fixed coverage filter alone drops it and only the rescue can keep it.
fn uncovered_confident_detector() -> SharedDetector {
    SharedDetector::new(Arc::new(
        MockDetector::new()
            .with_blocks(vec![RawBlock {
                rect: BLOCK,
                class_index: 1,
                confidence: 0.9,
            }])
            .with_mask_fill(0),
    ))
}

/// Runs one page with `threshold` written into the profile (`None` = leave the profile's
/// default untouched) and returns the rects in the `#raw.json` detect checkpoint.
fn checkpointed_rects(root: &Path, threshold: Option<f64>) -> Vec<Rect> {
    let inputs = root.join("in");
    std::fs::create_dir_all(&inputs).unwrap();
    let page = common::write_page(&inputs, "page01.png", (64, 64));
    let cache = root.join("cache");
    let mut options = common::options(&cache, &root.join("out"));
    options.profile.general.preferred_file_type = ".png".to_string();
    if let Some(threshold) = threshold {
        options.profile.text_detector.confidence_rescue_threshold = threshold;
    }

    let provider = uncovered_confident_detector();
    // The outcome is deliberately not asserted: whether a page with one rescued block then
    // completes or is skipped belongs to later stages. The subject is what detection kept.
    let _ = pc_pipeline::process_image(&page, &options, &PipelineCtx::new(&provider));

    let entry = CachePaths::discover(&cache, &page)
        .unwrap()
        .expect("a disk-mode run leaves a cache entry");
    let raw = pc_pipeline::checkpoint::read_page_raw(&entry.for_output(Output::RawJson))
        .expect("the detect checkpoint is written in disk mode");
    raw.blocks.iter().map(|block| block.rect).collect()
}

#[test]
// Requirement R1 at the pipeline: with the profile default, the uncovered 0.9 block is NOT in
// the detect checkpoint. This is the control that makes the next test mean something.
fn with_the_default_profile_the_uncovered_block_is_not_checkpointed() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(checkpointed_rects(dir.path(), None), Vec::<Rect>::new());
}

#[test]
// Requirement R10 (pipeline wiring): setting the profile's
// `text_detector.confidence_rescue_threshold = 0.7` puts the uncovered 0.9 block into the
// detect checkpoint. Fails if `single.rs` builds `DetectInput.config` from anything other than
// the profile's `[text_detector]` (e.g. `TextDetectorConfig::default()`).
fn the_profile_rescue_threshold_reaches_the_detect_stage() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(checkpointed_rects(dir.path(), Some(0.7)), vec![BLOCK]);
}
