//! Task T5 (BR-1's profile half / RT-6 item 8) -- the shipped recommended profile WITH the balloon
//! router (spec §16.59, PENDING ratification; maintainer rulings 2026-12-05: Q1 "the
//! recommended-with-router profile is a NEW file `_v02`, `_v01` stays byte-identical"; Fable
//! ruling 2: the profile lands in the LAST code task; naming YYYYMMDD_[domain]_[topic]_[detail]_vNN
//! with the detail unchanged and the version bumped).
//!
//! Adapted from the engineer's draft `br1_balloon_router_config.rs` (its three `_v02` tests and
//! the bidirectional directory test, which T1 deliberately left out) to the ruled file name, plus
//! a line-level check of "`_v01` byte-for-byte except the router key" and a round trip.
//!
//! The pre-existing files are gated elsewhere and are not the subject here: `cr1` (rescue values),
//! `lo5` (OCR engine, literal list of three) and `br1` (none names the router key). Those literal
//! lists only fail when a LISTED file disappears; a new file passes them unseen, which is why the
//! directory test below is bidirectional (cookbook rule 13).
//!
//! FROZEN once committed. Expected values are literals (cookbook rules 7 and 13); the files read
//! are the real ones users pass to `--profile-path` (rule 12).

use pc_config::{BalloonRouterMode, ProfileDocument};
use std::collections::BTreeSet;
use std::path::PathBuf;

const KEY: &str = "balloon_router";

const V01_RECOMMENDED: &str =
    "20261127_panel-ocr_profile_recommended-tight-fill-and-small-text_v01.toml";
const V02_RECOMMENDED: &str =
    "20261205_panel-ocr_profile_recommended-tight-fill-and-small-text_v02.toml";
const AGED_PRINT: &str = "20261130_panel-ocr_profile_aged-print-minimal-fill_v01.toml";
const DEPRECATED_SMALL_TEXT: &str =
    "20261126_panel-ocr_profile_small-text-and-punct-bubbles_v01.toml";

fn profiles_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../profiles")
}

fn shipped(name: &str) -> ProfileDocument {
    let path = profiles_dir().join(name);
    ProfileDocument::load(&path)
        .unwrap_or_else(|error| panic!("{} must load: {error}", path.display()))
}

fn text(name: &str) -> String {
    std::fs::read_to_string(profiles_dir().join(name)).unwrap()
}

/// Every line that is neither blank nor a whole-line comment, in file order.
fn setting_lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| {
            let trimmed = line.trim_start();
            !trimmed.is_empty() && !trimmed.starts_with('#')
        })
        .map(str::to_string)
        .collect()
}

#[test]
// Cookbook rule 13 (bidirectional): `profiles/` holds exactly these four files. Red if a file is
// added, renamed or removed without this list changing -- including the `_v02` file going
// missing or landing under another name.
fn the_profiles_directory_holds_exactly_the_four_shipped_files() {
    let on_disk: BTreeSet<String> = std::fs::read_dir(profiles_dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    let expected: BTreeSet<String> = [
        DEPRECATED_SMALL_TEXT,
        V01_RECOMMENDED,
        AGED_PRINT,
        V02_RECOMMENDED,
    ]
    .map(String::from)
    .into();
    assert_eq!(on_disk, expected);
}

#[test]
// Maintainer decision 2 via Q1: the `_v02` recommended profile turns the router on -- the file
// itself spells the string "lenient" (read from the TOML document, independent of serde), it
// loads as `Lenient` with no WARN (so the key is registered) and validates. Red if the file
// omits the key, spells another value, or fails validation.
fn the_v02_recommended_profile_turns_the_router_on() {
    let doc = shipped(V02_RECOMMENDED);
    assert_eq!(
        doc.document()["text_detector"][KEY].as_str(),
        Some("lenient")
    );
    assert_eq!(
        doc.profile().text_detector.balloon_router,
        BalloonRouterMode::Lenient
    );
    assert_eq!(doc.warnings(), &[]);
    doc.profile()
        .validate()
        .expect("the shipped file validates");
}

#[test]
// Q1: `_v02` is `_v01` plus the router and nothing else, as RESOLVED settings -- with the router
// reset to `Off` the two profiles are equal in every table (so the rescue at 0.7, the fill radii
// and the manga-ocr default all carry over). Red if `_v02` drifts from `_v01` in any other key.
fn the_v02_recommended_profile_differs_from_v01_only_in_the_router_key() {
    let mut v02 = shipped(V02_RECOMMENDED).profile().clone();
    assert_eq!(
        v02.text_detector.balloon_router,
        BalloonRouterMode::Lenient,
        "premise"
    );
    v02.text_detector.balloon_router = BalloonRouterMode::Off;
    assert_eq!(&v02, shipped(V01_RECOMMENDED).profile());
}

#[test]
// Q1 / T5 brief ("the `_v01` file byte-for-byte except `balloon_router = \"lenient\"` with a
// comment"), as TEXT: every setting line of `_v01` (each non-blank, non-comment line, inline
// comments included) is in `_v02` unchanged and in order, and the only added setting line is the
// router key, placed directly after `confidence_rescue_threshold` in `[text_detector]` (the
// registry order). Only whole-line comments may differ. Red on any edited value or inline
// comment, a moved line, a second added key, or the router line elsewhere.
fn the_v02_file_is_the_v01_file_plus_one_router_line_and_comments() {
    let v01 = setting_lines(&text(V01_RECOMMENDED));
    let v02 = setting_lines(&text(V02_RECOMMENDED));
    assert_eq!(v02.len(), v01.len() + 1, "exactly one added setting line");
    let at = v02
        .iter()
        .position(|line| line.starts_with(KEY))
        .expect("the router line");
    assert!(
        v01[at - 1].starts_with("confidence_rescue_threshold"),
        "the router line follows the rescue line, got after {:?}",
        v01[at - 1]
    );
    let router_line = &v02[at];
    let value = router_line
        .split('#')
        .next()
        .unwrap()
        .split_once('=')
        .expect("key = value")
        .1
        .trim();
    assert_eq!(value, "\"lenient\"", "{router_line:?}");
    let mut without = v02.clone();
    without.remove(at);
    assert_eq!(without, v01);
}

#[test]
// The `_v02` profile round-trips through the document writer (`profile show` / `set_profile`
// path): the re-serialised text re-parses to the same profile with no WARN, the router still
// `Lenient`. Red if the writer drops or respells the key for this file.
fn the_v02_recommended_profile_round_trips_through_the_writer() {
    let original = shipped(V02_RECOMMENDED).profile().clone();
    let saved = ProfileDocument::from_profile(&original).to_toml_string();
    let restored = ProfileDocument::parse(&saved).unwrap();
    assert_eq!(restored.profile(), &original);
    assert_eq!(
        restored.profile().text_detector.balloon_router,
        BalloonRouterMode::Lenient
    );
    assert_eq!(restored.warnings(), &[]);
}
