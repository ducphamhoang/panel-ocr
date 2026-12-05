//! Task T1 (BR-1 / RT-1) -- the `[text_detector] balloon_router` profile key (spec §16.59,
//! PENDING ratification; maintainer rulings 2026-12-05: key `[text_detector] balloon_router =
//! "off" | "lenient"`, default off; the recommended profile with the router is a NEW `_v02`
//! file landing in task T5, `_v01` byte-identical; manga stays on `_v01`).
//!
//! FROZEN once committed. Expected values are literals, never read back from
//! `Profile::default()` or `DEFAULT_PROFILE_TOML` (cookbook rules 7 and 13). Mirrors CR-1
//! (`cr1_confidence_rescue_config.rs`) and LO-5a (`lo5_ocr_engine_config.rs`).
//!
//! Adapted from the engineer's draft `br1_balloon_router_config.rs` per the Fable ruling
//! (section 11, T1): the three `_v02`-profile tests of the draft are NOT here (the profile file
//! lands in T5, with its own tests); the rejected-value list is widened with the architect's
//! (RT-1 test 5); the config enum is `BalloonRouterMode` (the name the T1 brief fixes).

use pc_config::{BalloonRouterMode, Profile, ProfileDocument, DEFAULT_PROFILE_TOML};
use std::path::PathBuf;

const KEY: &str = "balloon_router";
const FIELD: &str = "text_detector.balloon_router";

const V01_RECOMMENDED: &str =
    "20261127_panel-ocr_profile_recommended-tight-fill-and-small-text_v01.toml";
const AGED_PRINT: &str = "20261130_panel-ocr_profile_aged-print-minimal-fill_v01.toml";
const DEPRECATED_SMALL_TEXT: &str =
    "20261126_panel-ocr_profile_small-text-and-punct-bubbles_v01.toml";

fn profiles_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../profiles")
}

fn shipped(name: &str) -> ProfileDocument {
    // The real files users pass to `--profile-path` (cookbook rule 12), not copies.
    let path = profiles_dir().join(name);
    ProfileDocument::load(&path)
        .unwrap_or_else(|error| panic!("{} must load: {error}", path.display()))
}

fn text_detector_keys() -> &'static [&'static str] {
    Profile::TABLES
        .iter()
        .find(|(table, _)| *table == "text_detector")
        .expect("[text_detector] must be in the key registry")
        .1
}

// --------------------------------------------------------------------- default

#[test]
// R1 (default off): both the whole profile and the section struct default to `Off`.
// Red if the default flips to `Lenient`.
fn balloon_router_defaults_to_off() {
    assert_eq!(
        Profile::default().text_detector.balloon_router,
        BalloonRouterMode::Off
    );
    assert_eq!(
        pc_config::TextDetectorConfig::default().balloon_router,
        BalloonRouterMode::Off
    );
}

#[test]
// R1 + §6's registry rule: REGISTERED in [text_detector] right after
// `confidence_rescue_threshold` (registry and default document both), PRESENT in the shipped
// default document as the TOML string "off" (read from `toml_edit`, independent of serde),
// no WARN. `table_registry_matches_default_document` stays green if BOTH surfaces omit the
// key, hence the literal key name and position. Red if either surface omits or moves it, or
// if the default document ships another value.
fn the_router_key_is_registered_after_the_rescue_key_and_ships_as_the_string_off() {
    let keys = text_detector_keys();
    let rescue = keys
        .iter()
        .position(|key| *key == "confidence_rescue_threshold")
        .expect("the rescue key is registered");
    assert_eq!(keys.get(rescue + 1), Some(&KEY), "registry: {keys:?}");

    let doc = ProfileDocument::parse(DEFAULT_PROFILE_TOML).unwrap();
    let order: Vec<&str> = doc.document()["text_detector"]
        .as_table()
        .expect("[text_detector] is a table in the default document")
        .iter()
        .map(|(key, _)| key)
        .collect();
    let rescue = order
        .iter()
        .position(|key| *key == "confidence_rescue_threshold")
        .expect("the rescue key is in the default document");
    assert_eq!(
        order.get(rescue + 1),
        Some(&KEY),
        "default document: {order:?}"
    );
    assert_eq!(doc.document()["text_detector"][KEY].as_str(), Some("off"));
    assert_eq!(
        doc.profile().text_detector.balloon_router,
        BalloonRouterMode::Off
    );
    assert_eq!(doc.warnings(), &[]);
}

#[test]
// R1, the key-absent half: every profile written before this change resolves to `Off` and
// does not WARN, with the table present and with it absent. Red if absence is read as
// `Lenient` or the key is unregistered (an unknown-key WARN would not fire here, but the
// default would be the only source of the value).
fn a_profile_without_the_key_resolves_to_off_without_warnings() {
    for text in [
        "[text_detector]\nmask_refine_mode = \"simple\"\n",
        "[text_detector]\n",
        "",
    ] {
        let doc = ProfileDocument::parse(text).unwrap_or_else(|e| panic!("{text:?}: {e}"));
        assert_eq!(
            doc.profile().text_detector.balloon_router,
            BalloonRouterMode::Off,
            "{text:?}"
        );
        assert_eq!(doc.warnings(), &[], "{text:?}");
    }
}

// ------------------------------------------------------------------ values

#[test]
// R2: exactly two accepted spellings, "off" and "lenient", each loading as its own variant
// with no WARN (a WARN would mean the key is not in the registry). Red if either fails to
// load or loads as the other variant.
fn off_and_lenient_load_as_their_variants() {
    for (literal, expected) in [
        ("\"off\"", BalloonRouterMode::Off),
        ("\"lenient\"", BalloonRouterMode::Lenient),
    ] {
        let doc = ProfileDocument::parse(&format!("[text_detector]\n{KEY} = {literal}\n"))
            .unwrap_or_else(|e| panic!("{literal}: {e}"));
        assert_eq!(
            doc.profile().text_detector.balloon_router,
            expected,
            "{literal}"
        );
        assert_eq!(doc.warnings(), &[], "{literal}");
    }
}

#[test]
// R2: every other value fails the LOAD naming the key -- in particular "strict" (P1, which
// failed the decision aid and is deliberately not offered), case variants, padded strings, the
// proposal's policy labels, booleans, numbers and an array. Red if any of them loads (an
// alias, a case-insensitive or trimming parse, or a bool shorthand), or if the error does not
// name `text_detector.balloon_router`.
fn every_other_router_value_fails_the_load_naming_the_key() {
    let quoted = [
        "strict", "on", "true", "Lenient", "LENIENT", "Off", "p1", "p2", "P2", "lenient ",
        " lenient", "off ", "",
    ];
    let mut literals: Vec<String> = quoted.iter().map(|v| format!("\"{v}\"")).collect();
    literals.extend(["true", "false", "0", "1", "0.5", "[\"lenient\"]"].map(String::from));
    assert_eq!(literals.len(), 19, "anti-vacuity: the rejected spellings");
    for literal in &literals {
        let text = format!("[text_detector]\n{KEY} = {literal}\n");
        match ProfileDocument::parse(&text) {
            Ok(doc) => panic!(
                "`{KEY} = {literal}` must not load, but resolved to {:?}",
                doc.profile().text_detector.balloon_router
            ),
            Err(error) => {
                let message = error.to_string();
                assert!(message.contains(FIELD), "`{KEY} = {literal}`: {message}");
            }
        }
    }
}

#[test]
// R2 (round trip): setting `Lenient` on the default document and saving writes exactly one
// `balloon_router = "lenient"` line, which re-parses to `Lenient` with no WARN. Red if
// `set_profile` does not iterate the new key or serializes another spelling.
fn lenient_round_trips_through_set_profile_and_saves_the_snake_case_string() {
    let mut doc = ProfileDocument::new_default();
    let mut profile = doc.profile().clone();
    profile.text_detector.balloon_router = BalloonRouterMode::Lenient;
    doc.set_profile(&profile).unwrap();
    assert_eq!(
        doc.document()["text_detector"][KEY].as_str(),
        Some("lenient")
    );
    let saved = doc.to_toml_string();
    let lines: Vec<&str> = saved
        .lines()
        .filter(|line| line.trim_start().starts_with(KEY))
        .collect();
    assert_eq!(lines.len(), 1, "exactly one `{KEY}` line:\n{saved}");
    assert!(lines[0].contains("= \"lenient\""), "{:?}", lines[0]);
    let restored = ProfileDocument::parse(&saved).unwrap();
    assert_eq!(
        restored.profile().text_detector.balloon_router,
        BalloonRouterMode::Lenient
    );
    assert_eq!(restored.warnings(), &[]);
}

// ------------------------------------------------------------- shipped profiles

#[test]
// R1 ("every existing profile is unchanged"; brief: "`aged-print` stays off"; maintainer:
// manga stays on `_v01`): none of the three pre-existing files names the key, so each
// resolves to `Off`. Red if any of them is edited to name the router.
fn the_three_pre_existing_profiles_do_not_name_the_key_and_resolve_to_off() {
    for name in [DEPRECATED_SMALL_TEXT, V01_RECOMMENDED, AGED_PRINT] {
        let doc = shipped(name);
        let table = doc.document()["text_detector"]
            .as_table()
            .unwrap_or_else(|| panic!("[text_detector] is a table in {name}"));
        assert!(!table.contains_key(KEY), "{name} must not name `{KEY}`");
        assert_eq!(
            doc.profile().text_detector.balloon_router,
            BalloonRouterMode::Off,
            "{name}"
        );
    }
}
