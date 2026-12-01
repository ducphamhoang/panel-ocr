//! Task LO-5a -- the `[preprocessor] ocr_engine` profile key, ratified by spec §16.57
//! (maintainer product decision, 2026-12-01). Item 2 decides the key: strict values
//! `"manga_ocr"` and `"latin"`, default `"manga_ocr"`; any other value, including upstream's
//! `auto`, `manga-ocr` and `tesseract`, fails the config load naming `preprocessor.ocr_engine`;
//! an unknown key is still only a warning; no command-line flag; `ocr_language` does not choose
//! the engine. Item 9 leaves open whether `clean` uses the engine, so nothing here asserts
//! anything about `clean`.
//!
//! FROZEN once committed (CLAUDE.md step 2). Expected values are literals, never read back from
//! `Profile::default()` or `DEFAULT_PROFILE_TOML` (cookbook rules 7 and 13). Mirrors the CR-1
//! precedent (`cr1_confidence_rescue_config.rs`).

use pc_config::{OcrEngine, OcrLanguageSetting, Profile, ProfileDocument, DEFAULT_PROFILE_TOML};
use std::path::PathBuf;

const KEY: &str = "ocr_engine";
/// §16.57 item 2: the load error names the fully qualified key, not only the bare key name.
const FIELD: &str = "preprocessor.ocr_engine";

/// Every profile shipped under `profiles/` today. Literal list (anti-vacuity: 3), so a deleted
/// or renamed file fails the read instead of silently shrinking the check.
const SHIPPED_PROFILES: [&str; 3] = [
    "20261126_panel-ocr_profile_small-text-and-punct-bubbles_v01.toml",
    "20261127_panel-ocr_profile_recommended-tight-fill-and-small-text_v01.toml",
    "20261130_panel-ocr_profile_aged-print-minimal-fill_v01.toml",
];

fn shipped_profile(name: &str) -> PathBuf {
    // Gate the real files users pass to `--profile-path` (cookbook rule 12), not copies.
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../profiles")
        .join(name)
}

fn preprocessor_keys() -> &'static [&'static str] {
    Profile::TABLES
        .iter()
        .find(|(table, _)| *table == "preprocessor")
        .expect("[preprocessor] must be in the key registry")
        .1
}

// --------------------------------------------------------------------- default

#[test]
// §16.57 item 2 ("default `\"manga_ocr\"`"): the programmatic default is manga-ocr, both on the
// whole profile and on the section struct. Fails if the default flips to Latin.
fn ocr_engine_defaults_to_manga_ocr() {
    assert_eq!(
        Profile::default().preprocessor.ocr_engine,
        OcrEngine::MangaOcr
    );
    assert_eq!(
        pc_config::PreprocessorConfig::default().ocr_engine,
        OcrEngine::MangaOcr
    );
}

#[test]
// §16.57 item 2 + §6's registry rule: the key is REGISTERED in [preprocessor], PRESENT in the
// shipped default document as the TOML string "manga_ocr" (read from the `toml_edit` document,
// independent of serde), resolves to manga-ocr and loads with no WARN.
// `table_registry_matches_default_document` stays green if BOTH surfaces omit the key, hence
// the literal key name and the literal count (14 pre-existing keys + this one).
fn the_engine_key_is_registered_and_ships_as_the_string_manga_ocr() {
    let keys = preprocessor_keys();
    assert!(
        keys.contains(&KEY),
        "`{KEY}` must be a known [preprocessor] key: {keys:?}"
    );
    assert_eq!(keys.len(), 15, "[preprocessor] registry: {keys:?}");

    let doc = ProfileDocument::parse(DEFAULT_PROFILE_TOML).unwrap();
    assert_eq!(
        doc.document()["preprocessor"][KEY].as_str(),
        Some("manga_ocr"),
        "the shipped default must spell the key as the string \"manga_ocr\""
    );
    assert_eq!(doc.profile().preprocessor.ocr_engine, OcrEngine::MangaOcr);
    assert_eq!(doc.warnings(), &[]);
}

#[test]
// §16.57 item 2 placement decision (WORKSTATE 2026-12-01): the key sits immediately after
// `ocr_language`, in `Profile::TABLES` AND in the shipped default document's key order.
// Fails if either surface puts it anywhere else.
fn the_engine_key_comes_right_after_ocr_language_in_the_registry_and_the_default_document() {
    let keys = preprocessor_keys();
    let language = keys
        .iter()
        .position(|key| *key == "ocr_language")
        .expect("ocr_language is registered");
    assert_eq!(keys.get(language + 1), Some(&KEY), "registry: {keys:?}");

    let doc = ProfileDocument::parse(DEFAULT_PROFILE_TOML).unwrap();
    let order: Vec<&str> = doc.document()["preprocessor"]
        .as_table()
        .expect("[preprocessor] is a table in the default document")
        .iter()
        .map(|(key, _)| key)
        .collect();
    let language = order
        .iter()
        .position(|key| *key == "ocr_language")
        .expect("ocr_language is in the default document");
    assert_eq!(
        order.get(language + 1),
        Some(&KEY),
        "default document: {order:?}"
    );
}

#[test]
// §16.57 item 2 + §6 (a missing key takes its default): a profile that never names the key --
// every profile written before this change -- resolves to manga-ocr and does not WARN. Both
// shapes: the table present with other keys, and the table absent entirely.
fn a_profile_without_the_key_resolves_to_manga_ocr_without_warnings() {
    for text in [
        "[preprocessor]\nocr_language = \"jpn\"\n",
        "[preprocessor]\n",
        "[general]\nmax_threads = 0\n",
        "",
    ] {
        let doc = ProfileDocument::parse(text)
            .unwrap_or_else(|error| panic!("{text:?} must load: {error}"));
        assert_eq!(
            doc.profile().preprocessor.ocr_engine,
            OcrEngine::MangaOcr,
            "for {text:?}"
        );
        assert_eq!(doc.warnings(), &[], "for {text:?}");
    }
}

// ------------------------------------------------------------------- values

#[test]
// §16.57 item 2, the accepting half: exactly the two documented strings load, each to its OWN
// variant (identity, so a swap of the two serde names fails), with no WARN. Without this, a
// parser that rejected everything would pass the rejection test below.
fn the_two_documented_values_load_to_their_own_engine() {
    for (literal, expected) in [
        ("manga_ocr", OcrEngine::MangaOcr),
        ("latin", OcrEngine::Latin),
    ] {
        let doc = ProfileDocument::parse(&format!("[preprocessor]\n{KEY} = \"{literal}\"\n"))
            .unwrap_or_else(|error| panic!("\"{literal}\" must load: {error}"));
        assert_eq!(
            doc.profile().preprocessor.ocr_engine,
            expected,
            "for \"{literal}\""
        );
        assert_eq!(doc.warnings(), &[], "for \"{literal}\"");
    }
}

#[test]
// §16.57 items 1-2 ("selected by `ocr_engine = \"latin\"`"): selecting Latin changes the engine
// field and nothing else in the whole profile, compared against an otherwise identical document
// without the key (the expected profile is that document's plus the literal variant).
fn latin_changes_only_the_engine_field() {
    let with = ProfileDocument::parse("[preprocessor]\nocr_engine = \"latin\"\n").unwrap();
    let without = ProfileDocument::parse("[preprocessor]\n").unwrap();
    assert_eq!(with.warnings(), &[]);
    assert_eq!(with.profile().preprocessor.ocr_engine, OcrEngine::Latin);
    let mut expected = without.profile().clone();
    expected.preprocessor.ocr_engine = OcrEngine::Latin;
    assert_eq!(with.profile(), &expected);
}

#[test]
// §16.57 item 2: "Any other value, including upstream's `auto`, `manga-ocr` and `tesseract`,
// fails the config load naming `preprocessor.ocr_engine`". Covers the reserved upstream values,
// upstream's kebab spelling, wrong case, near-misses, the empty string and non-string TOML
// types. The assertion is on the fully qualified name, so an error that names only the bare
// `ocr_engine` (or another table's key) fails.
fn every_undocumented_engine_value_fails_the_load_naming_preprocessor_ocr_engine() {
    let quoted = [
        "auto",
        "tesseract",
        "manga-ocr",
        "Latin",
        "LATIN",
        "Manga_OCR",
        "MANGA_OCR",
        "mangaocr",
        "manga",
        " latin",
        "latin ",
        "",
    ];
    let mut literals: Vec<String> = quoted.iter().map(|value| format!("\"{value}\"")).collect();
    // Non-string TOML values: integer, boolean, float, array, inline table.
    literals.extend(
        [
            "0",
            "1",
            "true",
            "false",
            "1.0",
            "[\"latin\"]",
            "{ latin = true }",
        ]
        .map(String::from),
    );
    assert_eq!(literals.len(), 19, "anti-vacuity: the rejected spellings");

    for literal in &literals {
        let text = format!("[preprocessor]\n{KEY} = {literal}\n");
        let err = match ProfileDocument::parse(&text) {
            Ok(doc) => panic!(
                "`{KEY} = {literal}` must not load, but resolved to {:?} with warnings {:?}",
                doc.profile().preprocessor.ocr_engine,
                doc.warnings()
            ),
            Err(err) => err,
        };
        let msg = err.to_string();
        assert!(
            msg.contains(FIELD),
            "`{KEY} = {literal}`: the error must name `{FIELD}`: {msg}"
        );
    }
}

#[test]
// §16.57 item 2: "An unknown key is still only a warning (§6), but an unknown value of a known
// key is an error". The pair differs only in the key spelling: a misspelt key carrying a
// reserved value loads with exactly one UnknownKey warning and leaves the engine at manga-ocr.
fn an_unknown_key_warns_while_an_unknown_value_of_the_engine_key_fails() {
    let doc = ProfileDocument::parse("[preprocessor]\nocr_engines = \"auto\"\n")
        .expect("an unknown key is a warning, never a load failure");
    assert_eq!(doc.profile().preprocessor.ocr_engine, OcrEngine::MangaOcr);
    assert_eq!(
        doc.warnings(),
        &[pc_config::ConfigWarning::UnknownKey {
            table: "preprocessor".into(),
            key: "ocr_engines".into(),
        }]
    );

    assert!(
        ProfileDocument::parse("[preprocessor]\nocr_engine = \"auto\"\n").is_err(),
        "the same value under the known key must fail the load"
    );
}

#[test]
// §16.57 item 2: "`ocr_language` ... does not choose the engine". At the config layer that means
// every documented `ocr_language` value combines with either engine, loads without WARN, and
// each field keeps exactly the value written (Latin + "jpn" included).
fn ocr_language_and_ocr_engine_are_independent_keys() {
    let languages = [
        ("detect_box", OcrLanguageSetting::DetectBox),
        ("detect_page", OcrLanguageSetting::DetectPage),
        ("jpn", OcrLanguageSetting::Jpn),
        ("eng", OcrLanguageSetting::Eng),
    ];
    let engines = [
        ("manga_ocr", OcrEngine::MangaOcr),
        ("latin", OcrEngine::Latin),
    ];
    let mut combinations = 0;
    for (language_literal, language) in languages {
        for (engine_literal, engine) in engines {
            let text = format!(
                "[preprocessor]\nocr_language = \"{language_literal}\"\n{KEY} = \"{engine_literal}\"\n"
            );
            let doc = ProfileDocument::parse(&text)
                .unwrap_or_else(|error| panic!("{text:?} must load: {error}"));
            assert_eq!(doc.profile().preprocessor.ocr_engine, engine, "{text:?}");
            assert_eq!(
                doc.profile().preprocessor.ocr_language,
                language,
                "{text:?}"
            );
            assert_eq!(doc.warnings(), &[], "{text:?}");
            combinations += 1;
        }
    }
    assert_eq!(combinations, 8);
}

// ------------------------------------------------------------------ round trip

#[test]
// §6 round trip + §16.57 item 2: setting Latin on the shipped default document through
// `set_profile` writes the literal TOML string "latin" in place (no duplicate key, no other
// spelling), and the saved text re-parses to Latin with no WARN. Fails if `set_profile` does not
// iterate the key, or if serialisation uses a different spelling than parsing accepts.
fn latin_round_trips_through_set_profile_as_the_literal_string_latin() {
    let mut doc = ProfileDocument::new_default();
    let mut profile = doc.profile().clone();
    profile.preprocessor.ocr_engine = OcrEngine::Latin;
    doc.set_profile(&profile).unwrap();

    assert_eq!(doc.document()["preprocessor"][KEY].as_str(), Some("latin"));
    let saved = doc.to_toml_string();
    let engine_lines: Vec<&str> = saved
        .lines()
        .filter(|line| {
            line.trim_start()
                .strip_prefix(KEY)
                .is_some_and(|rest| rest.trim_start().starts_with('='))
        })
        .collect();
    assert_eq!(engine_lines.len(), 1, "exactly one `{KEY}` line:\n{saved}");
    assert!(
        engine_lines[0].contains("= \"latin\""),
        "saved text must carry `{KEY} = \"latin\"`: {:?}",
        engine_lines[0]
    );

    let restored = ProfileDocument::parse(&saved).unwrap();
    assert_eq!(restored.profile().preprocessor.ocr_engine, OcrEngine::Latin);
    assert_eq!(restored.warnings(), &[]);
}

// ------------------------------------------------------------- shipped profiles

#[test]
// §16.57 item 2 ("default `\"manga_ocr\"`") applied to the real shipped files: none of the three
// names the key, so each resolves to manga-ocr and loads without WARN. Fails if a shipped
// profile is edited to name or select an engine without a new decision.
fn every_shipped_profile_omits_the_key_and_resolves_to_manga_ocr() {
    for name in SHIPPED_PROFILES {
        let path = shipped_profile(name);
        let doc = ProfileDocument::load(&path)
            .unwrap_or_else(|error| panic!("{} must load: {error}", path.display()));
        let table = doc.document()["preprocessor"]
            .as_table()
            .unwrap_or_else(|| panic!("[preprocessor] is a table in {name}"));
        assert!(
            !table.contains_key(KEY),
            "{name} must not name `{KEY}` (no decision makes a shipped profile select an engine)"
        );
        assert_eq!(
            doc.profile().preprocessor.ocr_engine,
            OcrEngine::MangaOcr,
            "{name}"
        );
        assert_eq!(doc.warnings(), &[], "{name}");
    }
}
