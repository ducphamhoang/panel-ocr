# LO-7 plan: the two Latin OCR registry entries (spec §16.57 items 4 and 10; §16.58 items 4 and 5)

Status: DRAFT for the Orchestrator's test review (CLAUDE.md step 2). Tests drafted, NOT frozen.
Written by one Senior Rust Engineer test-drafting call on 2026-12-03 against HEAD `77b3a36`
(branch `claude/zealous-keller-zg8la1`, brief `BRIEF_tests_reg.md`). Tier: Spec-sensitive (brief).
Nothing under `crates/` was touched; every run happened in a scratch copy (README, Evidence).
Revised the same day by a second Senior Rust Engineer call applying one independent review's
findings F1-F7 (brief `BRIEF_fix_tests_reg.md`; section 11).

## 1. Scope

In (implementation task, after the freeze):

- `crates/pc-models/src/lib.rs`: two `ModelSpec` constants, `LATIN_OCR_DETECTOR` and
  `LATIN_OCR_RECOGNIZER` (D1), both `Requirement::Optional`, appended to `ALL` (D3):

  | const | `name` (§16.57 item 10) | `file_name` (item 4) | sha256 (bundle; §16.58 item 5) |
  |---|---|---|---|
  | `LATIN_OCR_DETECTOR` | `latin-ocr-detector` | `PP-OCRv3_mobile_det.onnx` | `803077781e61…b33512` |
  | `LATIN_OCR_RECOGNIZER` | `latin-ocr-recognizer` | `latin_PP-OCRv5_mobile_rec.onnx` | `81296a50560c…163c5c` |

  URL: `https://huggingface.co/ducphamhoang/panel-ocr-latin-ocr-onnx/resolve/82e9c99be7284ba7842613f96f5dce9ea411b561/<file_name>`.
- `crates/pc-cli/src/models.rs`: `expected_size` gains `"PP-OCRv3_mobile_det.onnx" => 2_467_348`
  and `"latin_PP-OCRv5_mobile_rec.onnx" => 8_069_654` (§16.57 item 10); the doc comment of
  `models_download_optional_command` is corrected (section 7).
- `crates/pc-cli/src/ocr.rs`: the interim seam of §16.58 item 4 is removed: the two initialisers of
  `LATIN_DETECTOR_MODEL` / `LATIN_RECOGNIZER_MODEL` become field reads of the `pc_models`
  constants (D2), the interim sentence of the missing-file message and its comment are deleted,
  and the comments that call the files "not registry entries yet" are corrected (section 7).
- `crates/pc-cli/src/args.rs`: the user-visible `--help` of `models download --include-optional`
  and `models verify --include-optional`, which says "No model is currently optional ... nothing
  extra today" / "adds no row today" (found by this pass; false once the entries land; D8).
- Tests: `d1_resolve.rs` replaced by `F_lo7/d1_resolve.rs` (exit 2 under §16.57 item 10, section
  4); four new files copied byte for byte (README layout).

Out: any spec, WORKSTATE, README or CHANGELOG edit (section 7 gives the text owed; spec text is
transcribed on the integration line with a fresh reader, CLAUDE.md step 1a); a fallback/mirror URL
field (§16.58 item 8: a GitHub mirror is not decided); any change to `build_latin_factory`'s
order, checks or other messages; `pc-ocr`; a fetcher seam in `run_models` (D7).

Classification: ONE task, **simple** (four source files, about 60 changed lines, no new dependency,
no `ort` code, no behaviour change outside the registry and two messages/help strings). One
implementer call. It is not batchable with anything else open.

## 2. API the tests require

```rust
// pc_models
pub const LATIN_OCR_DETECTOR: ModelSpec;    // fields as in the table above, Requirement::Optional
pub const LATIN_OCR_RECOGNIZER: ModelSpec;
pub const ALL: &[&ModelSpec];               // the four existing entries + the two (6 in total)
// pc_cli (unchanged signatures, all still required by the frozen v05 tests)
pub struct ocr::LatinModelFile { pub file_name: &'static str, pub sha256: &'static str }
pub const ocr::LATIN_DETECTOR_MODEL: LatinModelFile;    // now field reads of pc_models
pub const ocr::LATIN_RECOGNIZER_MODEL: LatinModelFile;
pub fn ocr::build_latin_factory(&Path, Device, &LatinModelFile, &LatinModelFile) -> ...;
pub fn models::expected_size(&pc_models::ModelSpec) -> Option<u64>;
```

The scratch reference (`F_lo7/scratch_impl/reference_impl_SCRATCH_not_for_merge.diff`, produced
by `make_reference_SCRATCH.py`) passes everything; it is a starting point, not trusted code.

## 3. Decisions (recommendation in bold)

- **D1 Constant names `LATIN_OCR_DETECTOR` / `LATIN_OCR_RECOGNIZER`.** Not fixed by the spec
  (item 10 fixes only the `name` fields). They are the `name` fields in SCREAMING_SNAKE, the
  pattern of all four existing constants (`comic-text-detector` -> `COMIC_TEXT_DETECTOR`,
  `lama-manga-inpainter` -> `LAMA_MANGA_INPAINTER`). The frozen tests import them, so the choice
  is pinned at the freeze.
- **D2 Keep `LatinModelFile` and the two `LATIN_*_MODEL` constants; make the initialisers field
  reads** (`file_name: pc_models::LATIN_OCR_DETECTOR.file_name, sha256: ...sha256`). The brief
  says the seam "is replaced by the registry entries (field reads of the new pc_models consts or
  `resolve`)". Four frozen v05 tests name `LatinModelFile`, `LATIN_DETECTOR_MODEL` /
  `LATIN_RECOGNIZER_MODEL` or `build_latin_factory(.., &LatinModelFile, &LatinModelFile)`
  (`the_latin_model_constants_are_the_upload_bundle_names_and_digests`,
  `a_latin_file_with_the_expected_digest_that_is_not_onnx_is_refused_at_startup`,
  `the_latin_branch_builds_a_factory_that_reads_every_box_with_the_latin_engine`,
  `a_valid_onnx_file_with_an_unexpected_digest_is_refused_on_its_digest`), and no spec text
  authorises editing them. Switching `build_latin_factory` to `&ModelSpec` would break all four;
  rejected. What disappears is the *copy* (the literals), which is what §16.58 item 4 called the
  seam; the type stays as the injection point for toy files (v05 PLAN D2). The comment in
  `ocr.rs` written by LO-6 already prescribes exactly this ("The registry task replaces these two
  initialisers with the `pc_models` entries' fields").
- **D3 Append the two entries to `ALL` after `LAMA_MANGA_INPAINTER`.** Order is not specified;
  no test depends on it (mutant E1, green by design).
- **D4 `expected_size` keyed by file-name literals**, like its four existing arms. Consequence:
  the source pin walks every `.rs` file under `crates/pc-cli/src/` recursively; it forbids the two
  digests in every one of them, and the two file names as quoted literals in every one except
  `src/models.rs`, which holds `expected_size` (the exemption is that whole file). A seam moved into
  a new submodule (e.g. `src/ocr/latin_seam.rs`) is therefore caught (probe N1).
- **D5 File names.** `crates/pc-models/tests/lo5_latin_registry.rs` is the name §16.57 item 10
  gives ("`lo5_latin_registry` keeps only the URL, digest, file-name and revision pins and a test
  that the default download set is unchanged"), although the task is LO-7; it holds exactly that.
  The new pc-cli and opt-in files are `lo7_*`.
- **D6 The network gate reuses `PANEL_OCR_ALLOW_NETWORK`** (the variable of the existing
  `d1_install.rs` smoke test) but, as the brief asks and like the LO-4b/LO-6 opt-in tests (D9
  pattern), the tests are RED when it is unset, not skipped. Alternative: a new variable such as
  `PANEL_OCR_NETWORK_TESTS`. Recommendation: reuse (one variable means "this run may use the
  network"); the semantic difference (skip there, red here) is stated in both module comments.
- **D7 No fetcher seam is added to `run_models`.** `models download` constructs
  `ReqwestFetcher` inline (`crates/pc-cli/src/lib.rs`); `pc_models` has an injectable
  `ModelFetcher` but `pc-cli` does not expose one. The two `download` tests stay hermetic another
  way: `<cache>/models` is made a regular file, so the first `ensure_available` fails in
  `fs::create_dir_all` (`install`'s first statement) before `fetch` is called, and the
  "SKIPPED (optional)" lines, printed before the first installation, are observed on that failing
  run. A premise assertion checks the failure is not a transport error ("failed to fetch model").
  No dependency is added. Alternatives considered and not recommended: a fetcher parameter on
  `run_models` (scope creep, public API), a local HTTP server (a new dev-dependency), a dead
  `HTTPS_PROXY` (reqwest honours it, but whether it does on every CI OS was not checked).
- **D8 The `--include-optional` help text is in scope** (found by this pass, not by the brief).
  `args.rs:341-343` and `:353-355` are user-visible `--help` strings that become false the moment
  the entries land ("No model is currently optional ... so this fetches nothing extra today";
  "... so this adds no row today"). §14 item 7 / cookbook rule 1's corollary: a false statement
  shown to the user. The test pins only that the stale statements are gone (phrases), not the new
  wording. If the Orchestrator rules this out of scope, delete
  `the_include_optional_help_no_longer_says_that_no_model_is_optional` before the freeze.
- **D9 The missing-file message after the deletion** is, in the reference,
  "Latin OCR model file missing: `<path>`, `<path>`; run `<command>`". Only fragments are pinned
  (the paths, the command by v05; the absence of three interim phrases by this pass).

## 4. The `d1_resolve.rs` edits (§16.57 item 10, followed literally)

Authority: §16.57 item 10, the joint ruling (cookbook rule 8 exit 2), qualified by §16.58 item 5
(precondition met). Full replacement: `F_lo7/d1_resolve.rs`; diff against HEAD:
`F_lo7/d1_resolve_vs_HEAD.diff` (33 insertions, 22 deletions, one file).

| test | item 10 says | the replacement |
|---|---|---|
| `the_required_optional_partition_is_pinned_by_name` | keeps its name and Required set; Optional set = the two names; `ALL.len() == 6` anti-vacuity; per-constant `Optional` pin | exactly that; the Required set and its four per-constant pins are untouched; two `assert_eq!(LATIN_OCR_*.requirement, Requirement::Optional)` added; the Optional assertion message re-cited to §16.57 |
| `download_with_the_flag_selects_every_registry_entry` | keeps its name; literal six-name set; `selected(true).len() == 6` | exactly that |
| `the_skipped_set_is_empty_at_both_flag_settings_now_that_nothing_is_optional` | renamed (name false); `skipped(false)` exactly the two names, `skipped(true)` empty; "COVERAGE LOSS" comment deleted | renamed `the_skipped_set_is_the_two_latin_models_without_the_flag_and_empty_with_it`; exactly those two assertions; comment deleted |

Also changed: the `use pc_models::{..}` line (imports the two constants), one comment word
("the two constants" -> "the constants") and a module-comment paragraph recording the edit and its
authority. No other test in the file changed (the diff shows it).

Measured (scratch, `evidence/`): with the two entries as compile-only STUBS outside `ALL`, the
replacement is 23 passed / 3 failed (exactly the three tests above); with the reference, 26
passed. Item 10 recorded the engineer's 23 / 3 before and 26 after; reproduced. Under the breaks
item 10 lists (`evidence/mutations.txt`): the partition test is red under M3 "swap" and M2
"recogniser dropped from `ALL`" (also M1, M8); `download_with_the_flag_selects_every_registry_entry`
under M2 (also M8); the renamed skipped test under M4 "`is_selected` ignoring the requirement",
M2 and M3 (also M1, M8). Literals are never read back from `ALL`.

## 5. Existing tests that see the registry or the `models` output (brief hard point 2)

Found by `grep` over `crates/*/tests`, `crates/*/src` (unit tests) and `xtask/` for `ALL`,
`selected(`, `skipped(`, `expected_size`, `skipped_optional_notice`, `verify_row`,
`models_download_optional_command`, `include_optional`, `"models"`, `LAMA_MANGA_INPAINTER`, and
then RUN with the reference (section 8). No test at HEAD runs `models download|verify|path`
through the binary, so no pinned command output changes.

| test | changes? | why |
|---|---|---|
| `d1_resolve.rs`: the three of section 4 | **yes** | item 10 |
| `d1_resolve.rs`: `download_without_the_flag_selects_exactly_the_required_models` | no (green, measured) | still the four required names, `len() == 4` |
| `d1_resolve.rs`: `selected_and_skipped_partition_the_whole_registry_at_both_flag_settings`, `all_lists_every_model_the_cli_can_manage` (unique file names over 6), `every_declared_digest_is_lowercase_hex_of_the_right_length` (now also covers the two new digests), `an_absent_lama_artifact_now_fails_models_verify_...` | no (green) | properties, not counts |
| `l3_verify.rs`, `d1_install.rs` | no | synthetic `ModelSpec`s / `FAKE_SPEC` only |
| `x1_args.rs` L3 block (`models_download_takes_include_optional_and_defaults_it_off`, `models_verify_takes_...`, `models_path_rejects_include_optional`, `the_optional_download_hint_names_the_include_optional_flag`, `the_skipped_optional_notice_names_the_model_and_the_flag` (uses the LaMa spec), `the_verify_row_renders_each_status_...`) | no (green) | parser / formatters only. **Stale COMMENT, not an assertion:** `x1_args.rs:529-535` says "the optional side of the partition currently has no member"; frozen, left as is, flagged (section 9, A3) |
| `pc-cli/src/models.rs` unit test `expected_size_matches_the_recorded_detector_signature_and_ocr_pins` | no | the four old arms are untouched |
| `l5_inpainter_provider.rs`, `pc-cli/src/inpainter.rs` comments | no | LaMa only; `inpainter.rs:19-21` ("its one production caller is now the Latin OCR branch") stays true |
| `xtask/` | no (assertions); **one stale message, see section 7** | uses `COMIC_TEXT_DETECTOR`, `LAMA_MANGA_INPAINTER`, `sha256_hex`, `partial_path`; never `ALL`/`selected`/`skipped`. `xtask/src/mode_bench.rs:2329`, `:2350` and `:3468` tell the user to run `models download --include-optional` for `lama-manga.onnx` (text, owed edit in section 7) |
| **frozen v05 (LO-6), all 23 tests** | **no** (measured: dispatch 8/8 default, 13/13 onnx; cli 5/5 both tiers; real 3/3 with the variables set) | see below |

The v05 tests, by the brief's question "does its name/assertion still hold?":

- `the_latin_model_constants_are_the_upload_bundle_names_and_digests`: pins literals against
  `LATIN_*_MODEL`; with field reads the values are identical. **Name and assertions hold; the
  v05 README's claim is verified (green with the reference).** Its doc comment ("until the
  registry entries exist, pc-cli holds the names and digests in ONE place, these two constants")
  becomes historically worded; it is a comment in a frozen file, not the name or an assertion.
  The constants test now pins that the registry-fed constants equal the bundle's literals, which
  together with `lo5_latin_registry.rs` closes the loop.
- `both_missing_latin_files_are_named_with_the_include_optional_command`,
  `a_missing_latin_recogniser_is_named_even_when_the_detector_file_is_present`: the interim
  sentence was constrained only by negative assertions; deleting it keeps them green. Their
  names ("named with the include-optional command") become MORE true: the command now fetches
  the files.
- `ocr_with_a_latin_profile_stops_at_startup_on_the_latin_models` (cli): unchanged message
  fragments; holds.
- Every other v05 test (device, manga default, digests, toy graphs, source pins of the dispatch
  and the `DEVIATION(33)` marker, `clean`): untouched code paths; hold. The `DEVIATION(33)`
  marker must stay within the 5 lines above `build_factory_for_engine`; the reference keeps it.
- `lo6_latin_cli_real.rs` (opt-in): copies the real files under the bundle names; holds (3/3).

## 6. Network (brief hard point 3)

- `pc_models::install` / `ensure_available` take `&dyn ModelFetcher`; every `pc-models` test uses
  in-memory fakes (`tests/common/mod.rs`, URL on `.invalid`). `models download` in `pc-cli`
  constructs `ReqwestFetcher::new()` inline; there is no seam there (D7).
- `models verify` and `models path` never fetch (`pc_models::verify` takes no fetcher).
- The new CI tests: no network (registry pins are constants; `verify`/`path` are filesystem
  only; the two `download` tests fail before `fetch`, D7, and their premise assertion checks the
  failure is not a transport error). This is by construction and by that premise, not by a packet
  capture. The only network-capable tests are the two in `lo7_latin_download_real.rs`, `#[ignore]`
  and gated (section 8).
- No dependency is added. (`sha2` used by the opt-in test is already a normal dependency of
  `pc-models`, so integration tests can use it.)

## 7. Comment, doc and spec edits owed (brief hard point 4; text, none made here)

**Code comments / help (part of the implementation; the reference diff carries them):**

- `crates/pc-cli/src/models.rs:194-202`, doc of `models_download_optional_command`: replace
  "**No registry entry is `Optional` today; ... for two files that are not registry entries yet,
  so until the registry task the command does not fetch them (the missing-file message says so).
  ... It is kept, alongside the partition machinery §16.46 item 11(c) also keeps, for the Latin
  models' future `Optional` entries; `x1_args.rs` still pins its output.**" with: "**Its one
  production caller is the Latin OCR branch, `crate::ocr::build_latin_factory` (`onnx` builds
  only), whose missing-file refusal names it as §16.57 item 4 requires; its sha256-mismatch
  refusal names it too (LO-6 PLAN D5, a plan choice, not item 4).** The two Latin files are the
  registry's `Optional` entries (`pc_models::LATIN_OCR_DETECTOR`, `pc_models::LATIN_OCR_RECOGNIZER`,
  §16.57 items 4 and 10), so this command fetches them. §16.38 item 19(g) landed it for the LaMa
  weights, and §16.46 item 11(b) promoted those to `Requirement::Required` — the inpainter refusal
  names the plain `models download` instead. `x1_args.rs` pins its output."
- `crates/pc-cli/src/ocr.rs:46-49`, doc of `LatinModelFile`: drop "Deliberately not a
  `pc_models::ModelSpec`: the two files are not registry entries yet, and a `ModelSpec` outside
  `pc_models::ALL` is what ... reject (PLAN D1; the interim window ...)"; say instead it carries
  the two fields of a registry entry the Latin branch reads, kept as its own type because
  `build_latin_factory` takes it to inject toy files (PLAN D2).
- `crates/pc-cli/src/ocr.rs:56-58` (the "ONE place pc-cli holds ... The registry task replaces
  ..." comment) and the two `///` lines citing "the upload bundle's `SHA256SUMS`": replace by a
  statement that both constants read the registry entries `models download --include-optional`
  fetches (§16.57 items 4 and 10).
- `crates/pc-cli/src/ocr.rs:140-151`: delete the "interim sentence" comment and the sentence.
- `crates/pc-cli/src/args.rs:341-343` and `:353-355`: the `--include-optional` help (D8); the
  reference's wording is a suggestion.
- `xtask/src/mode_bench.rs:2329`, `:2350`, `:3468`: "lama-manga.onnx is absent; run `panel-ocr
  models download --include-optional`" (and at `:3466-3468` "the optional LaMa model is absent ...
  run `panel-ocr models download --include-optional`"). Already stale at HEAD (LaMa is
  `Required` since §16.46 item 11(b), so the plain `models download` fetches it); after LO-7 the
  flag also fetches the two Latin files (about 10.5 MB more), so the advice is wrong and wider
  than needed. Text only, no behaviour. Grep (2026-12-03, HEAD `77b3a36`): `:2329` is the reason
  string passed to `block_cell` in the test
  `a_blocked_cell_renders_as_blocked_without_removing_other_cells_rows`, and `:2350` is that same
  test's assertion echoing it back verbatim, so the string IS pinned by a test (its own data; the
  two lines must change together, and no other file mentions it); `:3466-3468` is a `println!` on
  the skip path of the `onnx` test `a_real_lama_session_inpaints_an_eligible_page_and_reports_the_tiles_it_inferred`
  and is asserted by nothing. The rule given for this item: edit where a test pins the string
  (`:2329` and `:2350` together, to the plain `panel-ocr models download`), note only otherwise
  (`:3466-3468`). Both sites are inside test functions of a non-LO file; whether editing a test body
  there needs the frozen-test procedure is the Orchestrator's call (not checked here: no record
  found naming these tests frozen).
- `crates/pc-cli/src/inpainter.rs:14-21`: **no edit needed** (re-read: its statement that the
  helper's one production caller is the Latin branch stays true). `crates/pc-models/src/lib.rs`
  `ALL`'s doc ("this stays the complete registry") becomes true again; no edit needed.

**Spec (integration line, Orchestrator, fresh reader; text suggestions, scope quoted):**

- §16.57 item 4's QUALIFIED line says "The registry entries have not landed; they are the next
  task. Nothing else in this item changes." and item 10's QUALIFIED line "The entries themselves
  have not landed; they are the next task. Nothing else in this item changes." The first sentence
  of each becomes false at the LO-7 commit. A pointer at each (e.g. a §16.x entry or addendum
  recording LO-7, its commit, and the d1_resolve edit made under item 10) is owed; each new marker
  moves `spec_supersession.rs`'s `EXPECTED_PARSED_CLAIMS` and possibly `a4d_claim_sites.rs`
  rows (mechanical re-pin, re-measured).
- §16.58 item 4 (D12): "That harm is reached for `models verify` and `models path` until the
  registry task lands" — the window closes; the condition "No release tag is cut before the
  registry task" is met by LO-7, while §16.58 item 6's other release obligations (PaddleOCR NOTICE,
  macOS/Windows `imageproc` builds) stay open. §16.38 item 19(a)'s QUALIFIED line ("Until the
  registry task adds the two Latin OCR entries ... outside `ALL`") likewise describes a closed
  window. §16.58 item 5's last sentence ("The registry task ... is the next step and pins the URLs
  by that commit") becomes done.
- **The §6 back-pointer: already in place, see A1.**
- `docs/WORKSTATE.md`: freeze record (v06), then the implementation entry.

**User docs (README / CHANGELOG):**

- `README.md:66-68`: "There is nothing optional left to add: `--include-optional` still exists
  and currently selects no extra artifact." becomes false: it now selects the two Latin files.
- `README.md:504-518`: "You have to place the two model files by hand for now. They are not in
  the download list yet, so `panel-ocr models download --include-optional` does not fetch them,
  and `models verify` / `models path` do not list or check them." and "... place them by hand,
  as above, until they are added to the download list." become false; replace with
  `panel-ocr models download --include-optional` (which also prints the two files as
  "SKIPPED (optional)" in a plain `models download`), `models verify --include-optional` as the
  check, and the Hugging Face repository as the source.
- `CHANGELOG.md:26-27` "The two model files must be placed by hand in the models directory for
  now": same.
- **Hazard:** `crates/pc-testkit/tests/a4d_claim_sites.rs` pins exactly four README rows by line
  number: `README.md:76` and `:306` (ABSENT rows: a shift does not turn them red, they silently
  start guarding another line) and `:112` and `:357` (PRESENT rows: a shift turns them red). An
  edit at lines 504-518 moves none of them; an edit at lines 66-68 that changes the line count
  moves all four. Re-run the a4d gate and re-pin mechanically (the ABSENT rows by grep, since the
  gate cannot flag them), or keep the paragraph's line count. The README edit is a `.md` change
  and still needs `cargo test --workspace` (CLAUDE.md's `.md` carve-out).
- **Spec-side hazard, definite:** the spec pointers owed at §16.57 items 4 and 10 and §16.58
  (above) are inserted before spec line 10217, which `a4d_claim_sites.rs:741` pins
  (`line: 10217`, "Upstream `refine_mask`/`refine_undetected_mask`"); any added line there
  definitely shifts that row, so it must be re-pinned in the same commit (re-derived by grep, not
  incremented blindly).

## 8. Tests (traceability)

`d1_resolve.rs` (pc-models; section 4). The three edited tests trace to §16.57 item 10 / §16.38
item 19(a)-(c),(f).

`lo5_latin_registry.rs` (pc-models, both tiers, 3 tests):

| test | requirement | red when (mutant) |
|---|---|---|
| `latin_ocr_detector_spec_matches_the_pinned_hugging_face_artifact` | §16.57 item 4 (file name), item 10 (name), §16.58 item 5 (repository, commit, digest) | M5 branch URL, M7 file names swapped, M21 other repository |
| `latin_ocr_recognizer_spec_matches_the_pinned_hugging_face_artifact` | same | M6 digest typo, M7, M8 name typo, M20 URL serves the detector |
| `a_plain_models_download_still_selects_exactly_the_four_required_models` | §16.57 item 10 "default download set is unchanged"; item 4 optionality | M1, M3, M4 (green at HEAD by design: a regression guard) |

`lo7_latin_registry_cli.rs` (pc-cli; 10 tests in the `onnx` tier, 9 in the default tier):

| test | requirement | red when (mutant) |
|---|---|---|
| `expected_size_is_the_measured_byte_count_of_each_latin_file` | §16.57 item 10 (`expected_size`, measured values) | M9, M10, M11 |
| `models_path_lists_both_latin_files_at_their_managed_paths` | §16.57 item 10 ("`models path` gains two rows"), §16.38 item 19(a)-(b), §16.58 item 4 harm | M2, M7, M8, M14 |
| `a_plain_models_verify_reports_no_latin_row` | §16.38 item 19(b) RULING (plain verify scoped; default output gains no row) | M1, M3, M4, M15 (green at HEAD by design) |
| `models_verify_with_the_flag_reports_both_absent_latin_files_as_not_installed` | §16.38 item 19(b),(d) for the new Optional entries | M1, M2, M3, M7, M8 |
| `models_verify_with_the_flag_checks_hand_placed_latin_files_by_size_and_digest` | §16.38 item 19(d) (the rows of a present, failing Optional model; NOT its "still a failure" exit-code half, limit L8), §16.57 item 10 sizes, §16.58 item 4 harm | M6, M7, M9, M11, M18 (NOT M10; probe N10 survives) |
| `a_plain_models_download_names_the_two_latin_files_it_skips` | §16.38 item 19(c) as §16.57 items 4 and 10 apply it ("two 'skipped (optional)' lines") | M1, M2, M3, M4, M8, M16, M17 |
| `models_download_with_the_flag_skips_nothing` | §16.38 item 19(b) | M16 (green at HEAD by design) |
| `the_include_optional_help_no_longer_says_that_no_model_is_optional` | D8 (§14 item 7: no false user-visible statement; the help contradicts §16.57 items 4/10 once they land) | M23 |
| `pc_cli_src_holds_no_latin_digest_and_no_quoted_latin_file_name_outside_models_rs` | §16.58 item 4 (the seam is removed by the registry task); recursive walk of `src/` | M12, M22, N1 (probe N3 survives, limit L7) |
| `the_latin_missing_file_message_no_longer_says_the_command_cannot_fetch_the_files` (onnx only) | §16.58 item 4 ("an interim sentence that the registry task deletes") | M13 (probe P1 survives, limit L3) |

`lo7_latin_registry_cli_real.rs` (pc-cli, opt-in, both tiers, 1 test):
`models_verify_with_the_flag_reports_the_real_latin_files_ok` — §16.38 item 19(d) / §16.57 item 10
with the REAL bytes: both rows `OK`. Red with the variables unset (D9 pattern), and under M2, M6,
M7, M8, M9, M11 when set (not under M18 or M10: the size check is skipped and the real bytes still
match the digest).

`lo7_latin_download_real.rs` (pc-models, opt-in, 2 tests, brief hard point 5):
`the_latin_ocr_detector_downloads_from_the_pinned_commit_with_its_size_and_digest` and the
recogniser twin — §16.57 item 4, §16.58 item 5: `ensure_available` with `ReqwestFetcher` and the
registry entry, then the installed file's length (2,467,348 / 8,069,654) and its sha256 computed
with `sha2` directly, both literals. Red with `PANEL_OCR_ALLOW_NETWORK` unset (measured). **Not
run against the network in this pass**: the brief assigns that run to the Orchestrator
(`PANEL_OCR_ALLOW_NETWORK=1 cargo test -p pc-models --test lo7_latin_download_real -- --ignored`,
in a tree with the implementation).

The frozen v05 files must stay green and are part of the mutation harness, so a mutant that
breaks LO-6 is visible too: M6, M7 and M19 turn `the_latin_model_constants_are_the_upload_bundle_
names_and_digests` red (M12, literals kept with the same values, does NOT: only the source pin
catches it); M19 is caught only by v05 tests and the `onnx`-tier missing-file test.

Mutation result (`evidence/mutations.txt`, 80 test runs per mutant: both tiers plus the opt-in
real-files test with the variables set): **24 of 24 real mutants red** (M1-M23 and N1, the seam
moved into a new submodule `src/ocr/latin_seam.rs` holding both digests and both file names, red
since the source pin walks `src/` recursively); 2 equivalent mutants green as expected (E1 order
of `ALL`, E2 reworded missing-file message); 5 probes green as expected, each a known survivor
named in section 10 (P1 reworded interim sentence, L3; N2 `--include-optional` installing
`selected(false)` and N9 plain `download` installing `ALL`, L1; N3 the seam's literals split by
`concat!`, L7; N10 a failing Optional row ignored in `verify`'s exit code, L8). Every substitution
was asserted to apply exactly once, every created file was asserted not to exist before and was
deleted after, and the reference was restored and checked by sha256 after each.

## 9. Spec ambiguities and tensions (named, not resolved)

- **A1 The "§6 back-pointer".** §16.57 item 4 says "The back-pointer at §16.46 item 11(c) is in
  place; the one at §6 is an obligation of that task [the registry task]". §16.57 item 9 says "the
  new key's line in §6's TOML block, its validation and the back-pointer at §6 were added with the
  task that adds the key (LO-5a)". Observed: spec line 471 carries "**SUPERSEDED IN PART by §16.57
  — the "exactly upstream's values" framing, by a second key.**", and `spec_supersession.rs`
  gates it (row `("16.57", "6")`); §6 contains no registry text for this task to qualify. Reading:
  item 4's sentence predates LO-5a and is discharged; nothing is owed at §6 by LO-7. Recommend the
  integration transcription records that rather than adding a second pointer. Not resolved here.
- **A2 "`lo5_latin_registry` keeps only ...".** Read literally: that file holds only the four pin
  kinds and the default-set test; an earlier draft of this pass also put an "absent Latin file is
  NOT INSTALLED" test there and it was moved out (the binary test
  `models_verify_with_the_flag_reports_both_absent_latin_files_as_not_installed` covers it through
  the real artifact). The name `lo5` for an LO-7 file is the spec's; kept.
- **A3 Stale comments in frozen files.** `x1_args.rs:529-535` ("the optional side of the partition
  currently has no member") and the doc comment of v05's
  `the_latin_model_constants_are_the_upload_bundle_names_and_digests` ("until the registry
  entries exist") become false or historical; neither is a name or an assertion. Frozen means
  byte-for-byte, so they are left; the Orchestrator decides whether a comment-only correction of a
  frozen file is worth a ruling (cookbook rule 1's corollary argues a false comment is worse than
  none). Not resolved here.
- **A4 The help text (D8)** is not named by any spec item; it is included because it becomes a
  false user-visible statement at this commit. Out-of-scope ruling possible (delete one test).
- **A5 Opt-in semantics of `PANEL_OCR_ALLOW_NETWORK`** differ between `d1_install.rs` (skip) and
  the new file (red), per the brief (D6).

## 10. Known limits

- L1 `models download --include-optional` actually transferring the two files is pinned only by
  the opt-in network test, through `ensure_available` (the function `run_models` calls), not by
  running the binary's download (that would also fetch about 763 MB of required models). **No
  test pins which set the binary's install loop passes to `ensure_available`.** `d1_resolve.rs`
  pins the LIBRARY's `pc_models::selected(true)` (its test name says "download", as does
  `lo5_latin_registry.rs`'s `a_plain_models_download_still_selects_exactly_the_four_required_models`,
  which pins `selected(false)`; neither runs the command), and the two hermetic `download` tests
  observe only the skip notices (`skipped(..)`), on a run that installs nothing. So a binary whose
  `--include-optional` installs `selected(false)` (probe N2) or whose plain `download` installs
  `ALL` (probe N9) stays green (`evidence/mutations.txt`). This is a consequence of D7 (no fetcher
  seam in `run_models`); no seam and no dependency is added for it. Risk is low: the reference does
  not change `run_models` (the install loop already reads `selected(include_optional)` at HEAD).
- L2 The `download` tests rely on `run_models` printing the skip notices before the first
  installation (existing code and comment, `lib.rs:280-283`, not spec text). An implementation
  that moved the notices after the transfers would turn them red without violating §16.38 item
  19(c); that would be a test-vs-spec question for the architects, not a defect.
- L3 The stale-sentence and stale-help tests are phrase lists: a reworded interim sentence or help
  text that avoids the listed phrases survives (probe P1 in `mutations.txt`, green as recorded).
  The source pin does not catch wording, only the copied literals.
- L4 Only Linux was used. The `models`-as-a-file trick relies on `create_dir_all` failing on a path
  whose component is a regular file, which holds on Windows and macOS too, but was not run there.
- L5 Not pinned: the exact new wording of the missing-file message and of the help; the position
  of the entries in `ALL`; the comment texts of section 7.
- L6 Observed, pre-existing and out of scope: the skip notice names the bare
  `panel-ocr models download --include-optional` even when the run used `--cache-dir`
  (`skipped_optional_notice` takes no cache root; `evidence/user_visible_output.txt`), and the
  `models download` I/O error repeats its cause ("File exists (os error 17): File exists (os error
  17)"). Neither is required by §16.57/§16.58; reported, not tested.
- L7 The source pin is a pin on literal text. A digest or file name split so that no file holds
  it whole (probe N3: the seam's literals written as `concat!("PP-OCRv3_mobile_det", ".onnx")`
  and a `concat!` of two digest halves, inside `src/ocr.rs`) survives; so does a quoted file name
  anywhere in `src/models.rs` (the exempt file, D4).
- L8 `models_verify_with_the_flag_checks_hand_placed_latin_files_by_size_and_digest` asserts exit
  code 1, but the four required models are absent in its empty cache, which alone forces exit 1.
  So §16.38 item 19(d)'s "is still a failure" for a present, failing Optional model is NOT pinned
  by the exit code: an implementation that leaves a failing Optional row out of `all_ok` stays
  green (probe N10). Pinning it hermetically would need the required models present with their
  real digests (about 763 MB) or a seam in `run_models` (D7: none added). The rows are pinned; the
  exit-code classification is not. Also: that test does not catch a missing recogniser
  `expected_size` arm (mutant M10, caught only by `expected_size_is_the_measured_byte_count_of_each_latin_file`).

## 11. Revision after the independent review (F1-F7)

- F1 (blocking): the source pin scanned `crates/pc-cli/src/` non-recursively, so the seam moved
  into a new submodule survived (probe N1). It now walks `src/` recursively; the file-name half
  covers every file except `src/models.rs` (D4), instead of `src/ocr.rs` only; renamed
  `pc_cli_holds_no_copy_of_the_latin_digests_and_its_ocr_seam_no_copy_of_the_file_names` ->
  `pc_cli_src_holds_no_latin_digest_and_no_quoted_latin_file_name_outside_models_rs` so the name
  states the widened claim. N1 is a mutant in `mutate.py` (red); N3 stays a known survivor (L7).
- F2: L1 corrected (no test pins the binary's install set; N2, N9 survive, recorded as probes);
  a scope comment added to `lo5_latin_registry.rs`'s
  `a_plain_models_download_still_selects_exactly_the_four_required_models` (name unchanged).
- F3: the comment of `models_verify_with_the_flag_checks_hand_placed_latin_files_by_size_and_digest`
  no longer claims M10 turns it red and no longer implies the exit code pins "still a failure"
  (L8; N10 recorded as a probe).
- F4: `assert_stopped_before_any_transfer` renamed
  `assert_failed_installing_a_model_not_on_a_transport_error`; it and the comments around it claim
  only that the failure was not a transport error (before-any-transfer is by construction).
- F5: section 7's README hazard names exactly the four pinned rows and the definite spec shift.
- F6: `args.rs:353-355`; the two QUALIFIED lines quoted in full.
- F7: section 7 lists the stale `xtask/src/mode_bench.rs` message (owed, text only).
