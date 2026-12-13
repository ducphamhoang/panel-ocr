//! Task DK-1 -- the balloon/free-text `kind` as part of the detect result (`DetectedBlock`,
//! persisted in `#raw.json`). Requirements: plan R1 (kind lives in the detect result), R2
//! (runs that do not ask for kind are byte-identical; old `#raw.json` still loads), and the
//! maintainer's decision of 2026-12-13 that `kind` is TWO-valued (`balloon` | `free_text`, no
//! `unknown`), replacing the plan's R3. Ratification pending (plan section 6, E-list).
//!
//! Expected JSON is written by hand from the field order of `DetectedBlock` (rect, language,
//! confidence, mask_coverage, classification) and serde_json's float formatting; it is never
//! read back from the code under test (cookbook rules 7 and 13).
//!
//! FROZEN once committed.

use pc_core::{BlockClassification, BlockKind, DetectedBlock, Language, PageDataRaw, Rect};
use std::path::PathBuf;

fn recorded_raw_json() -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
        "../../tests/fixtures/recorded/detector/ja_Pepper-and-Carrot_by-David-Revoy_E01P01#raw.json",
    );
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn block(classification: Option<BlockClassification>) -> DetectedBlock {
    DetectedBlock {
        rect: Rect::new(1, 2, 3, 4),
        language: Some(Language::English),
        confidence: 0.5,
        mask_coverage: 0.25,
        classification,
    }
}

#[test]
// R2 (old `#raw.json` still loads; the recorded fixture is never rewritten, CLAUDE.md
// recorded-fixture rule): the committed E01P01 `#raw.json`, which predates the field, parses
// as `PageDataRaw`, all 3 of its blocks (anti-vacuity literal, counted in the fixture
// 2026-12-13) have no classification, and re-serialising those blocks emits no
// `classification` key. Red if the field is required (parse fails), defaults to `Some`, or is
// written when `None`.
fn the_recorded_raw_json_loads_with_no_classification_and_reserialises_without_the_key() {
    let text = recorded_raw_json();
    assert!(
        !text.contains("classification"),
        "premise: the committed fixture predates the field"
    );
    let page: PageDataRaw = serde_json::from_str(&text).expect("the fixture still parses");
    assert_eq!(page.blocks.len(), 3);
    assert!(page.blocks.iter().all(|b| b.classification.is_none()));
    let blocks = serde_json::to_string_pretty(&page.blocks).unwrap();
    assert!(!blocks.contains("classification"), "{blocks}");
}

#[test]
// R2 (byte-identity of the recorded detect artifact): the committed E01P01 `#raw.json`
// deserialised and re-serialised with `to_string_pretty` (the writer `checkpoint::write_json`
// uses) is byte-identical to the file, modulo the file's own trailing newline. Oracle: the
// committed file itself, not the code under test. Red if any key is added (`"classification":
// null`), dropped, renamed or reordered, or a number's formatting changes.
fn the_recorded_raw_json_reserialises_byte_identically() {
    let text = recorded_raw_json();
    let page: PageDataRaw = serde_json::from_str(&text).expect("the fixture still parses");
    let again = serde_json::to_string_pretty(&page).unwrap();
    assert_eq!(again.trim_end(), text.trim_end());
}

#[test]
// R2 (byte-identity for every run that does not ask for kind): an unclassified block
// serialises to exactly the four keys it had before the field existed, in the same order.
// Literal JSON. Red if `None` is written (`"classification":null`) or the order moves.
fn an_unclassified_block_serialises_exactly_as_before_the_field_existed() {
    assert_eq!(
        serde_json::to_string(&block(None)).unwrap(),
        r#"{"rect":{"x1":1,"y1":2,"x2":3,"y2":4},"language":"english","confidence":0.5,"mask_coverage":0.25}"#
    );
}

#[test]
// R1 (kind persisted in the detect result, with the two coverages that decided it): a
// classified block serialises with one trailing `classification` object holding `kind`
// (snake_case), `tb` and `tf`; and it parses back equal. Literal JSON. Red on a renamed key, a
// lost score, a non-snake_case kind, or a kind that does not parse back. The scores used (0.0
// and 1.0) reload exactly under any float parser, so this does NOT show that arbitrary `tb`/`tf`
// values round-trip bit-exactly (they do not, without serde_json's `float_roundtrip`; review
// finding F1, recorded as a known limitation).
fn a_classified_block_serialises_kind_and_both_scores_and_round_trips() {
    let classified = block(Some(BlockClassification {
        kind: BlockKind::FreeText,
        tb: 0.0,
        tf: 1.0,
    }));
    let json = serde_json::to_string(&classified).unwrap();
    assert_eq!(
        json,
        r#"{"rect":{"x1":1,"y1":2,"x2":3,"y2":4},"language":"english","confidence":0.5,"mask_coverage":0.25,"classification":{"kind":"free_text","tb":0.0,"tf":1.0}}"#
    );
    let back: DetectedBlock = serde_json::from_str(&json).unwrap();
    assert_eq!(back, classified);
}

#[test]
// Maintainer decision 1 (kind is two-valued, one spelling everywhere): the serde names and
// `as_str` (the CSV spelling) agree for both kinds, by literal; the exhaustive `match` stops
// compiling if a third variant is added; and the plan's former third spelling `"unknown"` is
// rejected on parse. Red if the CSV and `#raw.json` spell a kind differently, a kind is
// missing, or an `Unknown` variant comes back.
fn kind_has_exactly_two_values_with_one_spelling_in_json_and_in_the_csv() {
    for (kind, name) in [
        (BlockKind::Balloon, "balloon"),
        (BlockKind::FreeText, "free_text"),
    ] {
        // Exhaustiveness guard: no wildcard arm, so a third variant is a compile error here.
        match kind {
            BlockKind::Balloon | BlockKind::FreeText => {}
        }
        assert_eq!(kind.as_str(), name);
        assert_eq!(serde_json::to_string(&kind).unwrap(), format!("\"{name}\""));
        assert_eq!(
            serde_json::from_str::<BlockKind>(&format!("\"{name}\"")).unwrap(),
            kind
        );
    }
    assert!(serde_json::from_str::<BlockKind>("\"unknown\"").is_err());
}
