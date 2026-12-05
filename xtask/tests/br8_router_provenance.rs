//! Task T1 (BR-8) -- `xtask`'s recorder side of `[text_detector] balloon_router` (spec §16.59,
//! PENDING ratification). `profile_non_default` is hand-enumerated per field, so a new
//! `TextDetectorConfig` field is silently omitted from recorded provenance unless it gets its own
//! arm (cookbook rule 14). Mirrors `confidence_rescue_provenance.rs`.
//!
//! FROZEN once committed.

// Included by path, like `recording_mode_pin.rs`; this file uses only two of the module's
// items, so the rest would otherwise be dead code under `-D warnings`.
#[allow(dead_code)]
#[path = "../src/recording_config.rs"]
mod recording_config;

use pc_config::BalloonRouterMode;
use recording_config::{profile_non_default, recording_detector_config};

#[test]
// Recorders inherit the shipped default (off), so no committed fixture is re-recorded
// (cookbook rule 12) and the field is absent from the diff. A control: it is green with or
// without the arm below, and red only if the recording config turns the router on or reports
// an unchanged field.
fn the_recording_config_keeps_the_router_off() {
    assert_eq!(
        recording_detector_config().balloon_router,
        BalloonRouterMode::Off
    );
    assert!(!profile_non_default(&recording_detector_config())
        .contains_key("text_detector.balloon_router"));
}

#[test]
// The hand-enumerated diff reports the field, in its TOML spelling, when it differs. Red if
// `profile_non_default` has no arm for it, or writes another spelling than "lenient".
fn profile_non_default_reports_a_lenient_router() {
    let mut config = recording_detector_config();
    config.balloon_router = BalloonRouterMode::Lenient;
    assert_eq!(
        profile_non_default(&config).get("text_detector.balloon_router"),
        Some(&serde_json::json!("lenient"))
    );
}
