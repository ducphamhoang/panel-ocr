//! Task CR-1 -- the `[text_detector] confidence_rescue_threshold` profile key (spec §16.56,
//! PENDING ratification; maintainer decision 2026-11-30: "keep a block when
//! `coverage >= min_mask_coverage` OR `confidence >= rescue_threshold`; default OFF").
//!
//! FROZEN once committed (CLAUDE.md step 2). Expected values are literals, never read back
//! from `Profile::default()` or `DEFAULT_PROFILE_TOML` (cookbook rules 7 and 13).

use pc_config::{ConfigError, Profile, ProfileDocument, DEFAULT_PROFILE_TOML};
use std::path::PathBuf;

const KEY: &str = "confidence_rescue_threshold";
const FIELD: &str = "text_detector.confidence_rescue_threshold";

/// The shipped profile that turns rescue ON, at 0.7. (Maintainer decision 2026-11-30, after the
/// end-to-end run of log section 38: the aged-print profile names the key but sets 0.0 = off.)
const RESCUE_ON_PROFILES: [&str; 1] =
    ["20261127_panel-ocr_profile_recommended-tight-fill-and-small-text_v01.toml"];
/// The aged-print profile: names the key explicitly at 0.0 (rescue off), by maintainer decision.
const AGED_PRINT_PROFILE: &str = "20261130_panel-ocr_profile_aged-print-minimal-fill_v01.toml";
/// The deprecated profile the decision leaves "as is".
const DEPRECATED_PROFILE: &str = "20261126_panel-ocr_profile_small-text-and-punct-bubbles_v01.toml";

fn shipped_profile(name: &str) -> PathBuf {
    // `profiles/` is the artifact users are told to pass to `--profile-path` (README); gate
    // the real file, not a copy of its text (cookbook rule 12).
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../profiles")
        .join(name)
}

fn assert_load_fails_naming_the_rescue_key(text: &str) {
    match ProfileDocument::parse(text) {
        Err(ConfigError::Invalid { field, .. }) => assert_eq!(field, FIELD, "for {text:?}"),
        other => {
            panic!("expected ConfigError::Invalid naming `{FIELD}` for {text:?}, got {other:?}")
        }
    }
}

// --------------------------------------------------------------------- default

#[test]
// Requirement R1 (default OFF): the programmatic default is the literal 0.0 sentinel.
// Fails if the default becomes 0.7 (or anything else).
fn text_detector_confidence_rescue_threshold_defaults_to_the_0_0_off_sentinel() {
    assert_eq!(
        Profile::default().text_detector.confidence_rescue_threshold,
        0.0
    );
}

#[test]
// Requirement R1 + §6's registry rule (`table_registry_matches_default_document`): the key is
// REGISTERED, PRESENT in the shipped default document as a TOML float 0.0, and produces no
// WARN. The key name is a literal here on purpose -- the registry-vs-document comparison stays
// green if BOTH surfaces omit it (the precedent is
// `the_general_device_key_is_registered_and_ships_as_cpu`). The value is read from the
// `toml_edit` document, independent of the serde layer.
fn the_rescue_key_is_registered_and_ships_as_float_0_0_in_the_default_document() {
    let (_, keys) = Profile::TABLES
        .iter()
        .find(|(table, _)| *table == "text_detector")
        .expect("[text_detector] must be in the key registry");
    assert!(
        keys.contains(&KEY),
        "`{KEY}` must be a known [text_detector] key: {keys:?}"
    );
    // Anti-vacuity literal: five pre-existing keys plus this one, and `balloon_router`
    // (§16.59), nothing else. 6 -> 7 amended per §16.59 (pending ratification).
    assert_eq!(keys.len(), 7, "[text_detector] registry: {keys:?}");

    let doc = ProfileDocument::parse(DEFAULT_PROFILE_TOML).unwrap();
    assert_eq!(
        doc.document()["text_detector"][KEY].as_float(),
        Some(0.0),
        "the shipped default must spell the key as the float literal 0.0"
    );
    assert_eq!(doc.profile().text_detector.confidence_rescue_threshold, 0.0);
    assert_eq!(doc.warnings(), &[]);
}

#[test]
// Requirement R1, the key-absent half: a profile that never names the key (every profile
// written before this change) resolves to OFF and does not WARN.
fn a_profile_without_the_key_resolves_to_rescue_off() {
    let doc = ProfileDocument::parse("[text_detector]\nmask_refine_mode = \"simple\"\n").unwrap();
    assert_eq!(doc.profile().text_detector.confidence_rescue_threshold, 0.0);
    assert_eq!(doc.warnings(), &[]);
}

// ------------------------------------------------------------------ validation

#[test]
// Requirement R5 (range): a confidence threshold outside [0.0, 1.0], or non-finite, fails the
// LOAD (spec §6: "fail config load, not per-image") and names the key. TOML 1.0 spells `nan`
// and `inf` natively, so those are reachable from a real file, not only from Rust.
fn out_of_range_rescue_thresholds_fail_the_load_naming_the_key() {
    for literal in ["-0.1", "-0.0001", "1.0001", "2.0", "nan", "inf", "-inf"] {
        assert_load_fails_naming_the_rescue_key(&format!("[text_detector]\n{KEY} = {literal}\n"));
    }
}

#[test]
// Requirement R5, the accepting half -- both closed ends and the shipped value. Without this,
// a validator that rejected everything would pass the test above.
fn in_range_rescue_thresholds_load_with_their_value() {
    for (literal, expected) in [("0.0", 0.0), ("0.4", 0.4), ("0.7", 0.7), ("1.0", 1.0)] {
        let doc = ProfileDocument::parse(&format!("[text_detector]\n{KEY} = {literal}\n"))
            .unwrap_or_else(|error| panic!("{literal} must load: {error}"));
        assert_eq!(
            doc.profile().text_detector.confidence_rescue_threshold,
            expected,
            "for {literal}"
        );
        assert_eq!(doc.warnings(), &[], "for {literal}");
    }
}

#[test]
// Other literal spellings a user may write (added after the independent review, which found them
// accepted but unpinned): a TOML integer loads as the float, and `-0.0` loads and is OFF, because
// the filter's guard is `threshold > 0.0`, which negative zero does not satisfy.
fn integer_exponent_and_negative_zero_spellings_load_as_expected() {
    for (literal, expected) in [("1", 1.0), ("0", 0.0), ("7e-1", 0.7), ("-0.0", 0.0)] {
        let doc = ProfileDocument::parse(&format!("[text_detector]\n{KEY} = {literal}\n"))
            .unwrap_or_else(|error| panic!("{literal} must load: {error}"));
        let value = doc.profile().text_detector.confidence_rescue_threshold;
        assert_eq!(value, expected, "for {literal}");
        assert_eq!(doc.warnings(), &[], "for {literal}");
    }
    let negative_zero = ProfileDocument::parse(&format!("[text_detector]\n{KEY} = -0.0\n"))
        .expect("-0.0 loads")
        .profile()
        .text_detector
        .confidence_rescue_threshold;
    assert!(
        negative_zero.is_sign_negative() && negative_zero <= 0.0,
        "-0.0 must stay a negative zero and must not count as a rescue threshold"
    );
}

#[test]
// Requirement R5 at the typed layer: `validate_all` reports the key for a profile built in
// Rust (the path `ProfileDocument::from_profile`/`set_profile` take), not only for TOML text.
fn validate_rejects_an_out_of_range_rescue_threshold_built_in_rust() {
    let mut profile = Profile::default();
    profile.text_detector.confidence_rescue_threshold = 1.5;
    let errors = profile.validate_all();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        matches!(&errors[0], ConfigError::Invalid { field, .. } if field == FIELD),
        "{errors:?}"
    );
}

// ------------------------------------------------------------------ round trip

#[test]
// Requirement R6 (TOML round trip): setting 0.7 on the shipped default document and saving
// writes the literal float 0.7 -- not an f32 widening such as 0.699999988079071 -- and the
// re-parsed profile carries 0.7. Fails if the field is stored as `f32` (toml_edit serializes
// f32 by widening to f64) or if `set_profile` does not iterate the new key.
fn the_rescue_threshold_round_trips_through_set_profile_and_saves_as_the_literal_0_7() {
    let mut doc = ProfileDocument::new_default();
    let mut profile = doc.profile().clone();
    profile.text_detector.confidence_rescue_threshold = 0.7;
    doc.set_profile(&profile).unwrap();

    assert_eq!(doc.document()["text_detector"][KEY].as_float(), Some(0.7));
    let saved = doc.to_toml_string();
    assert!(
        saved
            .lines()
            .any(|line| line.trim_start().starts_with(KEY) && line.contains("= 0.7")),
        "saved text must carry `{KEY} = 0.7`:\n{saved}"
    );

    let restored = ProfileDocument::parse(&saved).unwrap();
    assert_eq!(
        restored.profile().text_detector.confidence_rescue_threshold,
        0.7
    );
    assert_eq!(restored.warnings(), &[]);
}

// ------------------------------------------------------------- shipped profiles

#[test]
// Requirement R7: the recommended profile turns rescue ON at exactly 0.7, as a TOML float in
// the file itself (read from the document, independent of serde), load with no WARN (so the
// key is registered), and change nothing else in [text_detector] relative to the default.
fn the_recommended_profile_turns_rescue_on_at_0_7() {
    for name in RESCUE_ON_PROFILES {
        let path = shipped_profile(name);
        let doc = ProfileDocument::load(&path)
            .unwrap_or_else(|error| panic!("{} must load: {error}", path.display()));
        assert_eq!(
            doc.document()["text_detector"][KEY].as_float(),
            Some(0.7),
            "{name}"
        );
        assert_eq!(
            doc.profile().text_detector.confidence_rescue_threshold,
            0.7,
            "{name}"
        );
        assert_eq!(doc.warnings(), &[], "{name}");

        let mut expected = Profile::default().text_detector;
        expected.confidence_rescue_threshold = 0.7;
        assert_eq!(doc.profile().text_detector, expected, "{name}");
    }
}

#[test]
// Maintainer decision 2026-11-30 (log section 38): the aged-print profile names the key explicitly
// at 0.0, so rescue is OFF there and the file says so; every other detector setting is the default.
fn the_aged_print_profile_names_the_key_at_0_0_so_rescue_is_off() {
    let path = shipped_profile(AGED_PRINT_PROFILE);
    let doc = ProfileDocument::load(&path)
        .unwrap_or_else(|error| panic!("{} must load: {error}", path.display()));
    assert_eq!(doc.document()["text_detector"][KEY].as_float(), Some(0.0));
    assert_eq!(doc.profile().text_detector.confidence_rescue_threshold, 0.0);
    assert_eq!(doc.warnings(), &[]);
    assert_eq!(
        doc.profile().text_detector,
        Profile::default().text_detector
    );
}

#[test]
// Requirement R8: the deprecated small-text profile is left as is -- the file does not name the
// key -- and therefore resolves to rescue OFF.
fn the_deprecated_small_text_profile_does_not_name_the_key_and_resolves_to_off() {
    let path = shipped_profile(DEPRECATED_PROFILE);
    let doc = ProfileDocument::load(&path)
        .unwrap_or_else(|error| panic!("{} must load: {error}", path.display()));
    let table = doc.document()["text_detector"]
        .as_table()
        .expect("[text_detector] is a table in the deprecated profile");
    assert!(
        !table.contains_key(KEY),
        "the deprecated profile must not be edited to name `{KEY}`"
    );
    assert_eq!(doc.profile().text_detector.confidence_rescue_threshold, 0.0);
}
