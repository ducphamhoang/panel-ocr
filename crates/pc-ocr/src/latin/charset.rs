//! The PP-OCRv5 Latin character set (spec §16.57 item 1: 838 classes -- blank, 836 dictionary
//! entries, space).
//!
//! The dictionary is vendored byte for byte from PaddleOCR `main`,
//! `ppocr/utils/dict/ppocrv5_latin_dict.txt` (Apache-2.0; 2616 bytes, LF line endings, 836 lines,
//! sha256 `ccbcc457...1aff`, pinned by `tests/lo1_latin_ctc.rs`), which equals the
//! `PostProcess.character_dict` of the official recogniser's `inference.yml`. `.gitattributes`
//! marks it `-text` so a checkout never rewrites its line endings.
//!
//! The class table is built exactly like the reference's
//! `CHARSET = ["<blank>"] + ch + [" "]`, where `ch` is the file split on `"\n"` with one trailing
//! empty element dropped. Duplicate entries (the file lists 64 characters twice) keep their own
//! class index: the table is a `Vec`, never a set or map.

use std::sync::OnceLock;

/// The vendored dictionary file, verbatim.
pub const LATIN_DICT_TXT: &str = include_str!("../../assets/ppocrv5_latin_dict.txt");

/// Number of recogniser classes: the CTC blank, the 836 dictionary lines, the appended space.
pub const LATIN_NUM_CLASSES: usize = 838;

/// The class-index -> symbol table.
pub struct LatinCharset {
    /// `symbols[0]` is the blank placeholder and is never emitted (see [`LatinCharset::symbol`]).
    symbols: Vec<&'static str>,
}

impl LatinCharset {
    /// The table built from [`LATIN_DICT_TXT`], constructed once.
    pub fn embedded() -> &'static LatinCharset {
        static EMBEDDED: OnceLock<LatinCharset> = OnceLock::new();
        EMBEDDED.get_or_init(|| {
            let lines = LATIN_DICT_TXT
                .strip_suffix('\n')
                .unwrap_or(LATIN_DICT_TXT)
                .split('\n');
            let symbols: Vec<&'static str> = std::iter::once("")
                .chain(lines)
                .chain(std::iter::once(" "))
                .collect();
            // The asset is compiled in and hash-pinned by a test, so this can only fire if the
            // vendored file is replaced; it is not reachable from any input.
            assert_eq!(
                symbols.len(),
                LATIN_NUM_CLASSES,
                "vendored Latin dictionary"
            );
            LatinCharset { symbols }
        })
    }

    /// Number of classes (always [`LATIN_NUM_CLASSES`]).
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.symbols.len()
    }

    /// The text a class emits: `None` for the blank (class 0) and for an out-of-range index.
    pub fn symbol(&self, class: usize) -> Option<&'static str> {
        if class == 0 {
            return None;
        }
        self.symbols.get(class).copied()
    }
}
