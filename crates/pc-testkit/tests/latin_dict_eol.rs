//! spec §16.57 item 1 -- the vendored PP-OCRv5 Latin dictionary keeps its end-of-line protection.
//!
//! ADDITIVE companion to `eol_normalisation.rs` (which is not edited: §16.57 item 5). The
//! dictionary `crates/pc-ocr/assets/ppocrv5_latin_dict.txt` is compiled in with `include_str!` and
//! its sha256 is pinned in `crates/pc-ocr/tests/lo1_latin_ctc.rs`; on a Git-for-Windows checkout
//! with `core.autocrlf=true` and no `-text` attribute its LF line endings become CRLF, the digest
//! test fails, and -- worse -- every class symbol would carry a trailing `\r`. Same hazard and the
//! same remedy as the vendored manga-ocr vocabulary
//! (`the_vendored_vocab_file_keeps_its_end_of_line_protection`).
//!
//! Like that gate, this asks `git check-attr` -- the real consumer of `.gitattributes`, not a
//! hand-rolled glob matcher (cookbook rule 14c) -- and points at `.gitattributes`, the artifact that
//! carries the risk (cookbook rule 12). It does not prove the file's bytes are right; the digest test
//! does that.

use pc_testkit::paths;

const LATIN_DICT: &str = "crates/pc-ocr/assets/ppocrv5_latin_dict.txt";

/// Ask git what the `text` attribute resolves to for `relative`: `"unset"` for `-text`, `"set"`
/// for `text`, `"unspecified"` when no pattern matches.
fn text_attribute(relative: &str) -> String {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(paths::workspace_root())
        .args(["check-attr", "text", "--"])
        .arg(relative)
        .output()
        .expect("`git check-attr` must run: there is no fallback parser (cookbook rule 14c)");
    assert!(
        output.status.success(),
        "`git check-attr text -- {relative}` failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .rsplit(": ")
        .next()
        .unwrap_or_default()
        .to_owned()
}

#[test]
// Fails if the `.gitattributes` line for the dictionary is removed, narrowed so it no longer
// matches, or flipped to `text`.
fn the_vendored_latin_dictionary_is_declared_binary_for_end_of_line_purposes() {
    let state = text_attribute(LATIN_DICT);
    assert_eq!(
        state, "unset",
        "{LATIN_DICT} is a hash-pinned vendored file (§16.57 item 1) and must be `-text`; it \
         resolves to `text: {state}`"
    );
}

#[test]
// Anti-vacuity: the path the attribute is asked about must be the real, committed asset, so a
// renamed or moved dictionary cannot leave the gate above passing on a pattern that matches
// nothing. 2616 bytes is the measured size of the official file (lo1_latin_ctc.rs header).
fn the_gated_path_is_the_vendored_dictionary() {
    let bytes = std::fs::read(paths::workspace_root().join(LATIN_DICT))
        .expect("the vendored Latin dictionary is committed at this path");
    assert_eq!(bytes.len(), 2616);
    assert!(
        !bytes.contains(&b'\r'),
        "the vendored dictionary is LF only"
    );
}
