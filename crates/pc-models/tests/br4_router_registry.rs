//! Task T1 (BR-4 / RT-2) -- the balloon router's registry entry (spec §16.59, PENDING
//! ratification; maintainer decision 1: "Point the registry URL straight at that upstream
//! Hugging Face commit; do NOT mirror it"; Fable ruling section 9 item 2: the entry is LAST, after
//! both Latin entries). Literals are the maintainer's: commit
//! 16e8a622f91fabc6b5b65c96d32d1183f8843546, sha256 065744e9...bd195. The partition of `ALL`
//! itself lives in the amended `d1_resolve.rs`.
//!
//! FROZEN once committed. No network.

use pc_models::{Requirement, BALLOON_TEXT_ROUTER};
use std::collections::BTreeSet;

#[test]
// Decision 1: the URL is the upstream repository at the pinned commit -- not `main`, not a
// project mirror, and upstream's own file name `detector.onnx`. Red if it points at a mirror,
// at a branch, or at another file.
fn the_router_entry_points_at_the_upstream_commit_not_a_mirror() {
    assert_eq!(
        BALLOON_TEXT_ROUTER.url,
        "https://huggingface.co/ogkalu/comic-text-and-bubble-detector/resolve/16e8a622f91fabc6b5b65c96d32d1183f8843546/detector.onnx"
    );
}

#[test]
// Decision 1 digest, the registry name, and the LOCAL cache file name. The local name is not
// the upstream `detector.onnx`: the managed cache is one flat directory keyed by `file_name`,
// and a generic `detector.onnx` is a collision waiting for the next detector. Red on a
// transcription error in any of the three.
fn the_router_entry_pins_the_digest_the_name_and_a_distinct_cache_file() {
    assert_eq!(
        BALLOON_TEXT_ROUTER.sha256,
        "065744e91c0594ad8663aa8b870ce3fb27222942eded5a3cc388ce23421bd195"
    );
    assert_eq!(BALLOON_TEXT_ROUTER.name, "balloon-text-router");
    assert_eq!(
        BALLOON_TEXT_ROUTER.file_name,
        "comic-text-and-bubble-detector.onnx"
    );
}

#[test]
// Amended 2026-12-14 (maintainer decision "Router thành required."; brief
// `router-required-autodownload_v01`): this was
// `the_router_is_optional_and_a_plain_download_set_is_unchanged`, which pinned `Optional` and the
// four-name plain download set. The new requirement makes the router `Required`, so a plain
// `models download` fetches it too (five names) and nothing names it as skipped. Red if the entry
// is demoted back to `Optional` or missing from `ALL`.
fn the_router_is_required_and_joins_the_plain_download_set() {
    assert_eq!(BALLOON_TEXT_ROUTER.requirement, Requirement::Required);
    let selected: BTreeSet<&str> = pc_models::selected(false).iter().map(|s| s.name).collect();
    assert_eq!(
        selected,
        BTreeSet::from([
            "comic-text-detector",
            "manga-ocr-encoder",
            "manga-ocr-decoder",
            "lama-manga-inpainter",
            "balloon-text-router",
        ])
    );
    assert!(!pc_models::skipped(false)
        .iter()
        .any(|spec| spec.name == "balloon-text-router"));
}

#[test]
// Fable ruling section 9 item 2: `models download --include-optional` is fail-fast in `ALL`
// order (`pc-cli` `run_models`, `?` inside the loop over `selected()`), and the router's file
// lives in a third-party repository that may delete it. So the router entry is the LAST entry of
// `ALL`, after both Latin entries: an upstream 404 must never stop Latin users getting their
// files. Asserted as the literal order of the whole registry (names), not only "router last",
// so a reorder elsewhere is visible too. Red if the router is placed anywhere but last.
fn the_router_entry_is_last_in_the_registry_after_both_latin_entries() {
    let order: Vec<&str> = pc_models::ALL.iter().map(|spec| spec.name).collect();
    assert_eq!(
        order,
        vec![
            "comic-text-detector",
            "manga-ocr-encoder",
            "manga-ocr-decoder",
            "lama-manga-inpainter",
            "latin-ocr-detector",
            "latin-ocr-recognizer",
            "balloon-text-router",
        ]
    );
    let with_flag: Vec<&str> = pc_models::selected(true)
        .iter()
        .map(|spec| spec.name)
        .collect();
    assert_eq!(with_flag.last(), Some(&"balloon-text-router"));
}
