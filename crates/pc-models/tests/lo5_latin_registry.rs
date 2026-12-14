//! Task LO-7 (the registry task) -- the two Latin OCR registry entries (spec §16.57 items 4 and
//! 10; §16.58 item 5). The file name is the one §16.57 item 10 gives it: "`lo5_latin_registry`
//! keeps only the URL, digest, file-name and revision pins and a test that the default download
//! set is unchanged". The partition itself (Optional set by name, `ALL.len() == 6`, the six-name
//! `selected(true)`, `skipped`) is pinned in `d1_resolve.rs`, as item 10 rules, and what the
//! entries change in `models download` / `verify` / `path` in `pc-cli`'s
//! `lo7_latin_registry_cli.rs`; neither is repeated here.
//!
//! Every expected value is a literal from outside the code under test: the file names are the
//! upload bundle's (§16.57 item 4); the registry names are the ones §16.57 item 10 fixes; the
//! repository and commit are the maintainer's message recorded in §16.58 item 5; the digests are
//! the upload bundle's `SHA256SUMS`, equal to the `x-linked-etag` values §16.58 item 5 records
//! and to `sha256sum` of the local files (`evidence/literals.txt`).
//!
//! No test in this file touches the network or the user's real cache directory.
//!
//! FROZEN once committed (CLAUDE.md step 2).

use pc_models::{LATIN_OCR_DETECTOR, LATIN_OCR_RECOGNIZER};
use std::collections::BTreeSet;

/// §16.58 item 5: the Hugging Face repository and the commit the maintainer named.
const REVISION_SEGMENT: &str =
    "/ducphamhoang/panel-ocr-latin-ocr-onnx/resolve/82e9c99be7284ba7842613f96f5dce9ea411b561/";

/// §16.57 item 4 (file name), item 10 (registry name), §16.58 item 5 (repository, commit,
/// digest). Red on a typo in any of the four strings, on the two entries swapped, or on a URL
/// that names a branch (`main`) instead of the reported commit.
#[test]
fn latin_ocr_detector_spec_matches_the_pinned_hugging_face_artifact() {
    assert_eq!(LATIN_OCR_DETECTOR.name, "latin-ocr-detector");
    assert_eq!(LATIN_OCR_DETECTOR.file_name, "PP-OCRv3_mobile_det.onnx");
    assert_eq!(
        LATIN_OCR_DETECTOR.url,
        "https://huggingface.co/ducphamhoang/panel-ocr-latin-ocr-onnx/resolve/82e9c99be7284ba7842613f96f5dce9ea411b561/PP-OCRv3_mobile_det.onnx"
    );
    assert_eq!(
        LATIN_OCR_DETECTOR.sha256,
        "803077781e618a57491d288d7c19454aeb2025b04f4f51dfa78a8811d6b33512"
    );
    // The revision is what makes the URL reproducible: a branch URL would silently start
    // serving different bytes and the digest above would become a mystery failure.
    assert!(
        LATIN_OCR_DETECTOR.url.contains(REVISION_SEGMENT),
        "the URL must pin the reported commit: {}",
        LATIN_OCR_DETECTOR.url
    );
}

/// Same clauses, the recogniser.
#[test]
fn latin_ocr_recognizer_spec_matches_the_pinned_hugging_face_artifact() {
    assert_eq!(LATIN_OCR_RECOGNIZER.name, "latin-ocr-recognizer");
    assert_eq!(
        LATIN_OCR_RECOGNIZER.file_name,
        "latin_PP-OCRv5_mobile_rec.onnx"
    );
    assert_eq!(
        LATIN_OCR_RECOGNIZER.url,
        "https://huggingface.co/ducphamhoang/panel-ocr-latin-ocr-onnx/resolve/82e9c99be7284ba7842613f96f5dce9ea411b561/latin_PP-OCRv5_mobile_rec.onnx"
    );
    assert_eq!(
        LATIN_OCR_RECOGNIZER.sha256,
        "81296a50560c324fc698ec3885551124fbaada5bff2f967b4a0993b01a163c5c"
    );
    assert!(
        LATIN_OCR_RECOGNIZER.url.contains(REVISION_SEGMENT),
        "the URL must pin the reported commit: {}",
        LATIN_OCR_RECOGNIZER.url
    );
}

/// §16.57 item 10: "a test that the default download set is unchanged"; §16.57 item 4: "The
/// optionality argument of §16.38 item 19 is unaffected, since a default run needs neither file."
/// A plain `models download` selects exactly the `Required` registry entries, by name AND by the
/// file each writes, and neither Latin entry. Red if either Latin entry is `Required` (it would
/// join the default set) or if adding them disturbed a required entry.
///
/// **Amended 2026-12-14** (maintainer decision "Router thành required."; brief
/// `router-required-autodownload_v01`): renamed from
/// `a_plain_models_download_still_selects_exactly_the_four_required_models`; the balloon router is
/// now `Required`, so the literal default set gains `balloon-text-router` /
/// `comic-text-and-bubble-detector.onnx`. Its Latin subject is unchanged: still red if either Latin
/// entry joins the default set.
///
/// Scope of the name: this pins the LIBRARY function `pc_models::selected(false)`, not the
/// `panel-ocr models download` command. Which set the binary's install loop passes to
/// `ensure_available` is not observed by any hermetic test (no fetcher seam in `run_models`,
/// PLAN D7): a plain `download` that installed `pc_models::ALL` stays green here (probe N9; PLAN
/// L1).
#[test]
fn a_plain_models_download_selects_exactly_the_five_required_models() {
    let selected = pc_models::selected(false);
    let names: BTreeSet<&str> = selected.iter().map(|spec| spec.name).collect();
    let files: BTreeSet<&str> = selected.iter().map(|spec| spec.file_name).collect();
    assert_eq!(
        names,
        BTreeSet::from([
            "comic-text-detector",
            "manga-ocr-encoder",
            "manga-ocr-decoder",
            "lama-manga-inpainter",
            "balloon-text-router",
        ])
    );
    assert_eq!(
        files,
        BTreeSet::from([
            "comictextdetector.pt.onnx",
            "encoder_model.onnx",
            "decoder_model.onnx",
            "lama-manga.onnx",
            "comic-text-and-bubble-detector.onnx",
        ])
    );
}
