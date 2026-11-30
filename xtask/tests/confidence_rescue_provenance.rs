//! Confidence rescue (spec §16.56, PENDING ratification; maintainer decision 2026-11-30):
//! the recorder side. Drafted in the architect's plan (§3.4, task T1); `profile_non_default`
//! is hand-enumerated per field, so a new `TextDetectorConfig` field is silently omitted from
//! recorded provenance unless it gets its own arm (cookbook rule 14: enumerate the readers).

// Included by path, like `recording_mode_pin.rs`; this file uses only two of the module's
// items, so the rest would otherwise be dead code under `-D warnings`.
#[allow(dead_code)]
#[path = "../src/recording_config.rs"]
mod recording_config;

use recording_config::{profile_non_default, recording_detector_config};

// Recorders inherit the shipped default, so fixtures need no re-record (rule 12).
#[test]
fn the_recording_config_keeps_the_rescue_off() {
    assert_eq!(recording_detector_config().confidence_rescue_threshold, 0.0);
    assert!(!profile_non_default(&recording_detector_config())
        .contains_key("text_detector.confidence_rescue_threshold"));
}

// The hand-enumerated diff must report the new field when it differs (rule 14 reader).
#[test]
fn profile_non_default_reports_a_set_rescue_threshold() {
    let mut config = recording_detector_config();
    config.confidence_rescue_threshold = 0.7;
    assert_eq!(
        profile_non_default(&config).get("text_detector.confidence_rescue_threshold"),
        Some(&serde_json::json!(0.7))
    );
}
