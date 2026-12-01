//! Task LO-1 -- the PP-OCRv5 Latin character set and CTC greedy decode (spec §16.57 items 1
//! and 3; experiment log §10 "official dictionary 836 lines", §3 "CTC greedy decode").
//! Reference: `docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/order/ocr_order.py`,
//! `rec_text()` (the measured oracle named by §16.57 item 1).
//!
//! FROZEN once committed (CLAUDE.md step 2). Every expected value is a literal:
//!   * the dictionary sha256 was measured with coreutils `sha256sum` on the file fetched from
//!     PaddleOCR `main` (`ppocr/utils/dict/ppocrv5_latin_dict.txt`, 2616 bytes, LF, 836 lines),
//!     never with our own `sha2` over our own constant (cookbook rules 7 and 13);
//!   * that file equals, entry for entry, the `PostProcess.character_dict` list (836 entries) of
//!     the official recogniser's `inference.yml` (`PaddlePaddle/latin_PP-OCRv5_mobile_rec`,
//!     sha256 of that yml `0bbe9845...5c84`), compared 2026-12-01 by a Python script that parsed
//!     the list independently of the Rust loader (the LO-0a check);
//!   * the class indices were read off that file by a Python one-liner using the reference's own
//!     construction `["<blank>"] + dict + [" "]`, independent of the Rust loader.

use pc_core::StageError;
use pc_ocr::latin::charset::{LatinCharset, LATIN_DICT_TXT, LATIN_NUM_CLASSES};
use pc_ocr::latin::ctc::greedy_decode;
use sha2::{Digest, Sha256};

const N: usize = 838; // anti-vacuity literal: 1 blank + 836 dictionary lines + 1 space
const BLANK: usize = 0;
const DIGIT_0: usize = 1;
const UPPER_A: usize = 11;
const LOWER_A: usize = 37;
const SPACE: usize = 837;

/// One CTC time step: `peak` on `class`, a small floor everywhere else (softmax-like rows).
fn row(class: usize) -> Vec<f32> {
    let mut r = vec![0.0001_f32; N];
    r[class] = 0.9;
    r
}

fn rows(classes: &[usize]) -> Vec<f32> {
    classes.iter().flat_map(|&c| row(c)).collect()
}

// ------------------------------------------------------------------ the asset

#[test]
// Requirement (§16.57 item 1: "836 dictionary entries"; log §10): the shipped dictionary is the
// official one, byte for byte. Fails if the asset is the 502-line community dictionary, re-saved
// with CRLF, or trimmed.
fn the_vendored_dictionary_is_the_pinned_official_file_byte_for_byte() {
    let digest: String = Sha256::digest(LATIN_DICT_TXT.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(
        digest,
        "ccbcc45730b3fbbd9050c5bc74db6a99067141ef1035e3d14889a84a6b9b1aff"
    );
}

#[test]
// Requirement (§16.57 item 1: "838 classes: blank, 836 dictionary entries, space"). Fails if the
// loader drops the appended space, keeps a trailing empty line, or dedupes.
fn the_charset_has_838_classes() {
    assert_eq!(LATIN_NUM_CLASSES, 838);
    assert_eq!(LatinCharset::embedded().len(), 838);
}

#[test]
// Requirement (reference `CHARSET = ["<blank>"] + ch + [" "]`): class i maps to dictionary line
// i-1, class 0 emits nothing, the last class is a space. Fails on an off-by-one (no blank slot)
// or on a missing trailing space class.
fn charset_maps_pinned_indices_to_the_official_dictionary_order() {
    let cs = LatinCharset::embedded();
    assert_eq!(cs.symbol(BLANK), None, "the blank class emits nothing");
    assert_eq!(cs.symbol(DIGIT_0), Some("0"));
    assert_eq!(cs.symbol(UPPER_A), Some("A"));
    assert_eq!(cs.symbol(LOWER_A), Some("a"));
    assert_eq!(cs.symbol(476), Some("."));
    assert_eq!(cs.symbol(538), Some("¿"));
    assert_eq!(cs.symbol(836), Some("☺"), "last dictionary line");
    assert_eq!(cs.symbol(SPACE), Some(" "), "the appended space class");
    assert_eq!(cs.symbol(838), None, "out of range");
}

#[test]
// Requirement (same construction, no dedupe): the official file lists 64 characters twice (e.g.
// "ñ" at classes 112 and 749); both indices must keep their own slot. A HashSet/HashMap-built
// charset shifts every later index and fails here (and in the count test).
fn duplicate_dictionary_entries_keep_their_own_indices() {
    let cs = LatinCharset::embedded();
    assert_eq!(cs.symbol(112), Some("ñ"));
    assert_eq!(cs.symbol(749), Some("ñ"));
    assert_eq!(cs.symbol(104), Some("é"));
    assert_eq!(cs.symbol(741), Some("é"));
}

// ------------------------------------------------------------------ the decode

#[test]
// Requirement (reference loop: emit when `i != prev and i != 0`, `prev = i` every step):
// repeats collapse, blanks are dropped, and a blank BETWEEN two equal classes splits them.
// Fails if repeats are not collapsed ("AAAaa0"), if blanks do not reset `prev` ("Aa0"), or if
// blanks are emitted.
fn greedy_decode_collapses_repeats_drops_blanks_and_splits_on_blank() {
    let scores = rows(&[
        UPPER_A, UPPER_A, BLANK, UPPER_A, LOWER_A, LOWER_A, BLANK, BLANK, DIGIT_0,
    ]);
    assert_eq!(greedy_decode(&scores, N).unwrap(), "AAa0");
}

#[test]
// Requirement (reference uses numpy `argmax`, which returns the FIRST maximum): on a tie the
// lower class index wins. `Iterator::max_by` returns the LAST maximum and fails here ("a").
fn argmax_ties_pick_the_lowest_class_index_like_numpy() {
    let mut r = vec![0.0_f32; N];
    r[UPPER_A] = 0.5;
    r[LOWER_A] = 0.5;
    assert_eq!(greedy_decode(&r, N).unwrap(), "A");
}

#[test]
// Same numpy rule, against the blank: a tie between blank (0) and "A" picks the blank, so the
// step emits nothing.
fn a_tie_with_the_blank_class_emits_nothing() {
    let mut r = vec![0.0_f32; N];
    r[BLANK] = 0.5;
    r[UPPER_A] = 0.5;
    assert_eq!(greedy_decode(&r, N).unwrap(), "");
}

#[test]
// Requirement (the appended class 837 is a real space): word breaks survive decoding.
fn the_space_class_decodes_to_a_space_between_words() {
    let scores = rows(&[UPPER_A, SPACE, LOWER_A]);
    assert_eq!(greedy_decode(&scores, N).unwrap(), "A a");
}

#[test]
// Edge: zero time steps is a valid, empty read (not an error).
fn zero_time_steps_decode_to_the_empty_string() {
    assert_eq!(greedy_decode(&[], N).unwrap(), "");
}

#[test]
// Requirement (§16.57 item 3: a recogniser class dimension other than 838 is refused; log §10
// finding 2 + G8 -- the community recogniser has 504). The session-load check is run-fatal and
// belongs to the engine task; THIS test pins only that the decoder itself never indexes a
// 504-wide row: it returns `Inference` naming 838.
fn a_class_count_other_than_838_is_an_inference_error() {
    let scores = vec![0.0_f32; 504 * 3];
    match greedy_decode(&scores, 504) {
        Err(StageError::Inference(message)) => assert!(message.contains("838"), "{message}"),
        other => panic!("expected StageError::Inference naming 838, got {other:?}"),
    }
}

#[test]
// Requirement (§16.57 item 3: "a decode buffer of the wrong size" is per box and fail-open, never
// a panic): a buffer that is not a whole number of rows is an `Inference` error.
fn a_buffer_that_is_not_whole_rows_is_an_inference_error() {
    let scores = vec![0.0_f32; N * 2 + 1];
    assert!(matches!(
        greedy_decode(&scores, N),
        Err(StageError::Inference(_))
    ));
}

#[test]
// Requirement (§16.57 item 3: "a non-finite value in the ... recogniser output" is a per-box
// error; not reference behaviour -- numpy's argmax returns the index of the first NaN, or the
// +inf): NaN, +inf and -inf are each an `Inference` error, wherever they sit in the output. NaN
// and -inf are placed where they are NOT the row maximum, so an implementation that only checks
// the winning score, or that lets `>` comparisons silently skip NaN, still returns Ok and fails;
// +inf is placed where it WOULD win the row, so an implementation that decodes it fails too.
fn a_non_finite_score_is_an_inference_error_not_a_character() {
    for (position, bad) in [
        (N + 5, f32::NAN),
        (N + LOWER_A + 1, f32::NEG_INFINITY),
        (UPPER_A + 1, f32::INFINITY),
    ] {
        let mut scores = rows(&[UPPER_A, LOWER_A]);
        scores[position] = bad;
        let got = greedy_decode(&scores, N);
        assert!(
            matches!(got, Err(StageError::Inference(_))),
            "{bad} at {position}: expected StageError::Inference, got {got:?}"
        );
    }
}
