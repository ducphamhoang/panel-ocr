# LO-6 plan: `pc-cli` dispatch of the Latin OCR engine (spec §16.57 items 2, 3, 4, 9; §14 item 33)

Status: DRAFT for the Orchestrator's test review (CLAUDE.md step 2). Tests drafted, NOT frozen.
Written by the Senior Rust Engineer test-drafting call of 2026-12-03 against HEAD `a224845`
(brief `BRIEF_tests_lo6.md`), then revised the same day by a second Senior Rust Engineer call
(brief `BRIEF_fix_tests_lo6.md`) that applied one independent review's findings F1-F7 (section 9).
Tier: Spec-sensitive (brief). **Decisions that need the maintainer before the freeze: D6
(`clean`), B1 (toy graphs in CI, inherited from LO-4b), and D12 (whether LO-6 may land before the
registry task).**

**Orchestrator PROVISIONAL rulings (2026-12-03), recorded here as told to this call; the
maintainer has been told they are provisional:** D6 = option (B), PENDING the maintainer; D12 =
accept the interim seam (LO-6 lands before the registry task), PENDING the maintainer, who may
instead sequence LO-6 after the registry task; D1-D5 and D7-D11 = the recommendations below,
accepted.

## 1. Scope

In (implementation task, after the freeze):

- `crates/pc-cli/src/ocr.rs`: the dispatch `build_factory_for_engine`, the Latin branch
  `build_latin_factory`, the two file constants, three message constants, the `clean` check, the
  `DEVIATION(33)` comment at the dispatch.
- `crates/pc-cli/src/lib.rs`: `run_ocr` and `run_clean` call `build_factory_for_engine(..,
  profile.preprocessor.ocr_engine)` instead of `build_factory_for_device`; `run_clean` calls the D6
  check right after loading the profile.
- Comment-only corrections that become false with this task (code comments, not docs), every
  site listed (cookbook rule 14: two statements kept consistent on purpose are edited together):
  - `crates/pc-config/src/profile.rs:271` ("Not wired to any engine yet");
  - the doc comment of `pc_cli::models::models_download_optional_command`,
    `crates/pc-cli/src/models.rs:194` ("**No registry entry is `Optional` today, so this has no
    production caller.**": it gains one, the Latin refusals) and `:204-206` ("it has no caller
    until L5 wires the inpainter": its caller is now the Latin branch, not the inpainter);
  - `crates/pc-cli/src/inpainter.rs:14-20`, the paired statement ("`models::
    models_download_optional_command` now has no production caller at all, which its own doc
    records; the two statements are kept consistent deliberately"): its second half becomes
    false with the same change, so it is corrected in the same commit as `models.rs`.
- The three test files of `E_lo6/` copied byte for byte into `crates/pc-cli/tests/`.

Out (brief): `pc-models` (no registry entry, no URL, `d1_resolve.rs` untouched), `models.rs`'s
`expected_size`, any spec / WORKSTATE / README / CHANGELOG edit (section 8 lists what is owed), a
command-line flag (item 2: "No command-line flag is added in this slice"), `auto` routing, G7b
timing, the LO-4b F1 test (`FROZEN_DB_PARAMS`), any change in `pc-ocr`.

Classification: ONE task, **simple** (two source files, ~150 lines, plus comment-only corrections
in three more; no new dependency, no `ort` code; the engine already exists). Safe to give one implementer call for all of it. It is not batchable with
the registry task (blocked on the hosting URL). **Blocked on D6** only in the sense that the two
`clean` tests pin the recommended option; if another option is ruled, those two tests are replaced
by the architects before the freeze (cookbook rule 8), and the rest is unaffected.

## 2. API the tests require (`pc_cli::ocr`)

```rust
pub struct LatinModelFile { pub file_name: &'static str, pub sha256: &'static str } // Copy, Eq, Debug
pub const LATIN_DETECTOR_MODEL: LatinModelFile;   // "PP-OCRv3_mobile_det.onnx", 803077781e61...
pub const LATIN_RECOGNIZER_MODEL: LatinModelFile; // "latin_PP-OCRv5_mobile_rec.onnx", 81296a50560c...

pub fn build_factory_for_engine(cache_root: &Path, device: Device, engine: pc_config::OcrEngine)
    -> Result<Box<dyn pc_ocr::OcrEngineFactory>, StageError>;     // Err is run-fatal (Model)
#[doc(hidden)]
pub fn build_latin_factory(cache_root: &Path, device: Device,
    detector: &LatinModelFile, recognizer: &LatinModelFile)
    -> Result<Box<dyn pc_ocr::OcrEngineFactory>, StageError>;     // the injectable seam (D2)
pub fn check_clean_ocr_engine(profile: &Profile) -> Result<(), String>;  // D6, pending

pub const LATIN_CUDA_REFUSAL: &str;                 // every build
#[cfg(not(feature = "onnx"))] pub const LATIN_ONNX_UNAVAILABLE: &str;
pub const CLEAN_LATIN_REFUSAL: &str;                // D6, pending
```

`build_factory` and `build_factory_for_device` keep their signatures AND bodies: they are the
manga-ocr path, and the frozen `g3_ocr_seam_cuda_path.rs` and the unit test
`missing_managed_model_names_the_download_command` keep calling them. `build_factory_for_engine`
with `OcrEngine::MangaOcr` is exactly `build_factory_for_device(cache_root, device)` (this is
what "bit-identical" means here: the same function on the same arguments, see section 5). That
arm is pinned by a SOURCE test (`the_dispatch_sends_manga_ocr_straight_to_build_factory_for_device`):
the body of `build_factory_for_engine` in `src/ocr.rs`, from its `pub fn` line to the next line
that is exactly `}`, with all whitespace removed, must contain
`OcrEngine::MangaOcr=>build_factory_for_device(cache_root,device),` and exactly one
`OcrEngine::MangaOcr`. So the implementer must keep the parameter names `cache_root` and `device`
and write the arm as that one call (rustfmt keeps it on one line). That `build_factory_for_device`'s
own body is unchanged is not tested: it is reviewable in the diff, and the pre-existing manga tests
cover its behaviour.

The tests read only `LATIN_DETECTOR_MODEL`, `LATIN_RECOGNIZER_MODEL`, `LatinModelFile`,
`build_factory_for_engine`, `build_latin_factory`, the pre-existing `ONNX_UNAVAILABLE`,
`models_download_command` and `models_download_optional_command` (both pinned independently by
`x1_args.rs`), and the source text of `src/ocr.rs` (the two source pins); the three message
constants and `check_clean_ocr_engine` are not read by any test (their content is pinned by
fragments through the outputs), so the implementer may name them differently. A scratch
reference that passes everything is in `E_lo6/scratch_impl/`.

## 3. Behaviour of the Latin branch (order is D3)

1. `device != Cpu` -> `StageError::Model(LATIN_CUDA_REFUSAL)`: names "Latin", `cuda`, the remedy
   `device = "cpu"` (and `ocr_engine = "manga_ocr"`). In EVERY build (no `onnx`, `onnx`, `cuda`),
   before any file is looked at and before `pc_core::device::resolve` (whose not-compiled-in
   refusal also says `device = "cpu"` but never names the Latin engine).
2. Without `onnx`: `StageError::Model(LATIN_ONNX_UNAVAILABLE)` (D7).
3. Presence of BOTH files in `<cache_root>/models/` (`paths::models_dir`), by name. Every missing
   file is named by its full path in backticks; the message names
   `models_download_optional_command(Some(cache_root))` (`panel-ocr models download
   --include-optional`, plus `--cache-dir '<root>'` for a non-default root) and an interim sentence
   (D4). Nothing is created (§16.18).
4. sha256 of BOTH files with `pc_models::verify_sha256` (the machinery manga's
   `resolve_managed_model` uses); every mismatch is reported with its backticked path,
   `expected <hex>` and `actual <hex>`; remedy: the same `--include-optional` command for this
   cache root (D5). An I/O error other than a mismatch is
   `ModelError` -> `StageError::Model` (as manga).
5. `LatinOcrEngine::from_paths_for_device(detector, recognizer, device)` -> its own run-fatal
   refusals (ONNX load failure, wrong I/O names, class dimension != 838) come back unchanged as
   `StageError::Model`; then `Box::new(LatinOcrFactory::new(engine))`.

`run_ocr` builds the OCR factory before the detector provider (unchanged order), so every refusal
above happens before any page: exit 1, nothing on stdout, no report file (tested).

## 4. What the user sees TODAY (honest statement required by the brief)

The two files are not registry entries (no published URL), so `panel-ocr models download
--include-optional` does NOT fetch them today: the registry has no Optional entry, so with the flag
`pc_models::selected(true)` is the same four required models (read in `crates/pc-models/src/lib.rs`
`ALL`/`is_selected`; the command itself was not run, it would download about 760 MB). The spec
(item 4) nevertheless requires the missing-file message to name that command. The reference
message therefore says both, observed from the scratch onnx binary
(`evidence/user_visible_messages.txt`):

```
error: model error: Latin OCR model file missing: `<root>/models/PP-OCRv3_mobile_det.onnx`,
`<root>/models/latin_PP-OCRv5_mobile_rec.onnx`; run `panel-ocr models download --include-optional
--cache-dir '<root>'`. The Latin models are not in the download registry yet, so that command does
not fetch them: place `PP-OCRv3_mobile_det.onnx` and `latin_PP-OCRv5_mobile_rec.onnx` in
`<root>/models` by hand
```

The interim sentence states only the code base's own state ("not in the download registry yet");
it attributes nothing to the spec. (The first draft said "spec §16.57 item 4: their download
address is not published yet"; item 4 says the URL and sha256 are "pinned in the registry once the
maintainer reports the repository", which is not the same claim, so the attribution was dropped,
review finding F5.)

So a user who opts in today gets a correct stop at startup and a manual placement instruction; they
have no source for the files unless they are given the upload bundle. `models verify` and
`models path` do not list the two files (they iterate the registry only), so the only check of a
hand-placed file is the next `ocr` run (see D12 for what that means against §16.38 item 19(a)).
**Tension, flagged not resolved:** naming a command that cannot do what the message implies is
spec-mandated; the interim sentence keeps it from being a lie. The tests pin the command (with
this cache root's `--cache-dir`) and the missing paths. They do NOT require the interim sentence
(no test asserts it is present), and they constrain it only through negative assertions that read
the whole missing-file message: it may not contain the PRESENT file's backticked full path nor the
string "sha256" (`a_missing_latin_recogniser_is_named_even_when_the_detector_file_is_present`;
measured by the review's probes E and F, both red, `evidence/mutations.txt`), nor
"encoder_model.onnx" (`both_missing_latin_files_are_named_with_the_include_optional_command` and,
in the onnx tier, `ocr_with_a_latin_profile_stops_at_startup_on_the_latin_models`). The registry
task deletes the sentence without touching a frozen test; a reworded interim sentence is free
within those constraints.

## 5. Decisions (my recommendation in bold)

- **D1 The single source of names and digests.** (a) **A pc-cli-local `LatinModelFile { file_name,
  sha256 }` and two constants in `ocr.rs`, deliberately NOT a `pc_models::ModelSpec`.** A `ModelSpec`
  with an empty URL outside `pc_models::ALL` would be a second registry, which is the design §16.57
  item 10 and §16.38 item 19(a)/(e) reject ("registering the two files outside `ALL` ... is the
  option that §16.38 item 19(a) rejects"); a two-field struct that no model command can see is not a
  registration. (b) Rejected: put the constants in `pc-models` now (brief: do not edit pc-models;
  it would also be half a registry entry). **What the registry task changes (all in `src/ocr.rs`, but
  in several places, not at "one site" as the first draft said):** the two initialisers become
  `LatinModelFile { file_name: pc_models::LATIN_OCR_DETECTOR.file_name, sha256:
  pc_models::LATIN_OCR_DETECTOR.sha256 }` (and the recogniser alike; field reads of a `const` are
  const-evaluable), and the interim sentence of D4 is deleted from the missing-file message; the
  doc comments that say "not registry entries yet" go with them. The frozen constants test
  (`the_latin_model_constants_are_the_upload_bundle_names_and_digests`) pins literals, so it stays
  green and then also guards the registry's digests. (Optionally that task folds the Latin branch
  into a requirement-aware `resolve_managed_model`; not needed.) Spec tension: the review read item 10
  and §16.38 item 19(a) more strictly than the argument above, and its reading is recorded as D12
  (an interim seam that reaches 19(a)'s stated harm until the registry task), not dismissed.
- **D2 Surface.** **A new `build_factory_for_engine`; `build_factory_for_device` untouched (manga)**;
  plus a `#[doc(hidden)] pub fn build_latin_factory` that takes the two `LatinModelFile`s, so the
  success path can be tested in CI with the toy models (their digests are not the production ones).
  Rejected: changing `build_factory_for_device`'s signature (frozen `g3` calls it); passing the whole
  `Profile` (the factory needs one key; the `clean` question is separate). The seam is the only way
  to test the success path without the real files; without it, that path is opt-in only.
- **D3 Order.** **Device -> build features -> presence of both -> digests of both -> engine.**
  Device first because `device = "cuda"` is a configuration error independent of the files (a user
  without files and with cuda would otherwise fix the files, which cannot even be downloaded
  today, and then hit the refusal), and it matches the engine's own order (device before files,
  LO-4b D6). Presence of both before any digest so a corrupt detector does not hide a missing
  recogniser (the engine's `ensure_model_file` x2 precedent). Pinned by
  `cuda_..._even_when_both_files_are_present` and
  `a_missing_latin_recogniser_is_named_even_when_the_detector_file_is_present`.
- **D4 Missing-file message.** **Every missing path, the `--include-optional` command
  (`models_download_optional_command`, the existing, tested helper), and the interim sentence of
  section 4.** Item 4 mandates the command; the rest is this plan's.
- **D5 Wrong-digest message.** **Both files are hashed; every mismatch is named with its
  backticked path, `expected <hex>` and `actual <hex>` (the labels of the manga path's own
  mismatch message, `resolve_managed_model`: "expected {expected}, actual {actual}"); remedy: the
  `--include-optional` command for this cache root.** Item 3 says "a model file ... with a wrong
  hash" is run-fatal and nothing about the message, so the labels are this plan's requirement,
  taken from the manga precedent so the two engines word a mismatch the same way. Pinned per file:
  each file's entry (from its path to the other file's path or the end) contains `expected <its own
  bundle digest>` and `actual <the digest of its own bytes>` and neither digest of the other file;
  the two files hold different garbage so the two actual digests differ (review findings F3-A and
  F3-D: the first draft's test passed with the labels swapped and with the recogniser's actual digest
  omitted). The entry order and the separator are not pinned. Hashing both (8 MB more at worst) is
  what lets CI pin that EACH file is checked against ITS OWN digest. The manga path stops at the
  first mismatch; the difference is deliberate.
- **D6 `clean` with `ocr_engine = "latin"` -- PENDING THE MAINTAINER'S RULING. Orchestrator
  PROVISIONAL ruling (2026-12-03): option (B).** §16.57 item 9:
  "Not decided here: whether `clean` (and not only the `ocr` command) uses the Latin engine". §14
  item 7: "an opt-in setting must not silently behave differently". `clean` uses OCR (when
  `ocr_enabled = true`, the default) to drop boxes whose text is blacklisted / empty / wrong
  language before cleaning (§9.3 step 7), so the engine changes WHICH boxes are cleaned. Options:
  - **(B) Loud refusal at startup while `ocr_enabled = true` (RECOMMENDED).** `clean` exits 1 before
    any model lookup and any page, naming `clean`, the key and both ways out
    (`ocr_engine = "manga_ocr"` or `ocr_enabled = false`); with OCR off nothing changes (no engine is
    built). Consequences: decides nothing of item 9 (a later "use it" ruling turns a refusal into a
    working run; no run that succeeded today changes its output then); honours item 7 literally.
    Cost: a profile shared between `ocr` and `clean` cannot be used for `clean` with OCR on, so a
    user keeps two profiles or toggles a key; and the `clean` command gains a refusal no spec text
    asks for (it needs a ratification line, section 8).
  - (A) `clean` uses the Latin engine (the same dispatch; `run_clean` already calls
    `build_factory_for_engine` in the reference, so the code is one line less). Consequences:
    DECIDES item 9 by implementation, which item 9 reserves; the box-drop rules (§9.3 step 7: the
    blacklist pattern, `ocr_strict_language`, the empty-string rule) were tuned against manga-ocr's
    output on Japanese text, and nothing measured them with the Latin engine on `clean` (the item 8
    evidence is OCR text only); `device = "cuda"` profiles that use LaMa/the detector on GPU cannot
    select Latin for `clean` at all (one global `device` key, item 3).
  - (C) Warn and use manga-ocr. Consequences: the §14 item 7 precedent for `colored_images` IS a
    one-time WARN, so it is defensible; but the output of a succeeding run changes later if item 9 is
    ruled "use it" (silent drift between versions for the same profile), and a user who reads only
    the result (not stderr) gets manga-ocr's reading of Latin text, which is the failure the Latin
    engine exists to fix.
  The two `clean` tests in `lo6_latin_cli.rs` pin (B). Under (A) both are replaced (a `clean` run
  with Latin + OCR on would stop on the missing Latin files: testable the same way); under (C) both
  are replaced (a WARN line on stderr + the manga path). Replacement goes through the joint-architect
  route before the freeze. The mutant "run_clean keeps the manga-only factory" is EQUIVALENT under
  (B) (the refusal makes that call unreachable with Latin); under (A) it would be the main mutant.
- **D7 No-`onnx` message for the Latin engine.** **A new `LATIN_ONNX_UNAVAILABLE`** naming the Latin
  engine and `--features onnx`. Reusing `ONNX_UNAVAILABLE` would tell a Latin user that "the
  manga-ocr engine is not available", which is false about what they selected.
- **D8 CUDA refusal message.** **Its own constant in pc-cli** (fragments pinned: "Latin", "cuda",
  `device = "cpu"`), not a call into the engine: the CLI must refuse BEFORE resolving files, and the
  engine's refusal only happens after the files have been found and hashed. The engine's own check
  stays (defence in depth; unreachable from the CLI).
- **D9 Opt-in real-weights tests.** **Same pattern as LO-4b D9**: `PANEL_OCR_LATIN_DETECTOR` /
  `PANEL_OCR_LATIN_RECOGNIZER`, `#[ignore]`, FAIL when unset. They copy the files into a temporary
  models directory under the bundle names, so the production name+digest resolution is what runs.
- **D10 Where the tests live.** **`crates/pc-cli/tests/`**: `lo6_latin_dispatch.rs` (library
  level), `lo6_latin_cli.rs` (the real binary: the wiring in `run_ocr`/`run_clean` is the artifact
  that carries the risk, cookbook rule 12), `lo6_latin_cli_real.rs` (opt-in).
- **D11 The `DEVIATION(33)` gate.** **A source test that the marker sits within the 5 lines above
  `pub fn build_factory_for_engine(` in `src/ocr.rs`.** It pins placement, not wording. Item 9 / §14
  item 33 name "the engine dispatch in `crates/pc-cli`" as the site. The same technique pins the
  dispatch's manga arm (section 2; review finding F3-C).
- **D12 The interim registry seam vs spec §16.38 item 19(a) / §16.57 item 10 -- PENDING THE
  MAINTAINER. Orchestrator PROVISIONAL ruling (2026-12-03): accept the interim seam (LO-6 lands
  before the registry task); the maintainer may instead sequence LO-6 after the registry task.**
  §16.38 item 19(a), quoted with its stated harm: "**`pc_models::ALL` stays the COMPLETE
  registry.** ... `ALL` is what `models path` iterates and what any future consumer will reach for
  first, and a registry that omits a model the application can manage is a trap for exactly the
  reader who trusts its name." §16.57 item 10 applies it to these two files: "registering the two
  files outside `ALL`, or in a separate optional list, is the option that §16.38 item 19(a)
  rejects". D1 argues that two pc-cli-local `LatinModelFile` constants are not a "registration"
  (no model command sees them). **That argument settles the form, not the harm, and the harm is
  reached:** with LO-6 landed and the registry task not, the application DOES manage the two files
  (resolves them by name, hashes them, refuses on a mismatch) while `ALL` omits them, so `models
  verify` cannot check a hand-placed Latin file and `models path` does not list it -- exactly the
  trap 19(a) names, for exactly the reader who trusts `models verify`/`models path`, until the
  registry task lands. What limits it: the window ends with the registry task (D1's change); no
  production code outside `src/ocr.rs` reads the constants; the `ocr` run itself still refuses a
  wrong file at startup (D5), so the harm is a missing preflight signal, not wrong output (compare
  item 19's own RULING paragraph after 19(b), on `models verify` without `--include-optional`,
  whose residual risk was accepted on the same "cannot reach output" ground). Options: (i) accept
  the interim (provisional ruling); it needs a ratification line in the registry task's spec
  transcription, or earlier if LO-6 merges first (section 8); (ii) sequence LO-6 after the
  registry task (blocked on the hosting URL), which removes the window and the interim sentence at
  the cost of shipping nothing until the URL exists. Under (ii) no LO-6 test changes; only the
  order of the two tasks does.

## 6. Tests (traceability)

`lo6_latin_dispatch.rs` (15 tests: 6 in both tiers, 2 default-tier only, 7 onnx-tier only):

| test | tier | spec |
|---|---|---|
| `the_latin_model_constants_are_the_upload_bundle_names_and_digests` | both | item 4 (names; sha256 of the upload bundle); D1 |
| `cuda_with_the_latin_engine_is_refused_in_preference_to_the_missing_files` | both | item 3 "`device = "cuda"` with the Latin engine", §16.22 5(c); D3; §16.18 (nothing created) |
| `cuda_with_the_latin_engine_is_refused_even_when_both_files_are_present` | both | item 3; D3 (device before digests) |
| `cuda_with_the_manga_default_is_not_refused_as_a_latin_request` | both | item 2 default unchanged (manga's device handling, the `g3` branches) |
| `without_the_onnx_feature_the_latin_engine_reports_its_own_unavailability` | default | D7 |
| `without_the_onnx_feature_the_manga_default_keeps_its_verbatim_message` | default | item 2 default unchanged |
| `both_missing_latin_files_are_named_with_the_include_optional_command` | onnx | item 4 "names `models download --include-optional`" (the command for this cache root, `--cache-dir` included); item 3 "a model file missing"; D4; §16.18 |
| `a_missing_latin_recogniser_is_named_even_when_the_detector_file_is_present` | onnx | item 3/4; D3 |
| `wrong_latin_bytes_are_refused_naming_each_file_with_its_own_expected_and_actual_digest` | onnx | item 3 "with a wrong hash"; D5 (labels `expected`/`actual` per file) |
| `the_manga_default_resolves_the_manga_encoder_with_its_unchanged_message` | onnx | item 2 default `"manga_ocr"` (exact message) |
| `a_latin_file_with_the_expected_digest_that_is_not_onnx_is_refused_at_startup` | onnx | item 3 "an ONNX load failure" (no graph run) |
| `the_latin_branch_builds_a_factory_that_reads_every_box_with_the_latin_engine` | onnx, **B1: runs toy graphs** | item 2 "a selected Latin engine reads every box"; D2 |
| `a_valid_onnx_file_with_an_unexpected_digest_is_refused_on_its_digest` | onnx, reads a toy file, no session | item 3 "wrong hash"; D2 |
| `the_ocr_dispatch_carries_the_deviation_33_marker` | both | item 9 / §14 item 33; D11 |
| `the_dispatch_sends_manga_ocr_straight_to_build_factory_for_device` | both, source pin | item 2 default unchanged (the arm IS the pre-existing call; section 2) |

`lo6_latin_cli.rs` (5 tests, the real binary, both tiers, no ONNX run, no model file; hermetic: every
variable the binary's config and cache discovery reads, `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `HOME`,
`APPDATA`, `LOCALAPPDATA` in `crates/pc-cli/src/paths.rs`, points into the test's temporary directory
and `RUST_LOG` is removed, so an invalid or profile-naming app config on the machine cannot change an
outcome; measured in `evidence/hermetic_probe.log`, review finding F6):

| test | spec |
|---|---|
| `ocr_with_a_latin_profile_stops_at_startup_on_the_latin_models` | item 2 (the key selects the engine for `ocr`), item 4 (startup stop + command); D7 in the default tier |
| `ocr_with_a_latin_profile_and_device_cuda_is_refused_at_startup` | item 3, "before any page" |
| `ocr_without_the_ocr_engine_key_uses_the_manga_default` | item 2 default (key absent) |
| `clean_with_the_latin_engine_and_ocr_on_is_refused_at_startup` | **D6 (B), PENDING**; item 9 + §14 item 7 |
| `clean_with_the_latin_engine_and_ocr_off_runs_and_exports_the_page` | **D6 (B), PENDING**: scope of the refusal |

`lo6_latin_cli_real.rs` (3 tests, opt-in `#[ignore]`, onnx tier):

| test | spec |
|---|---|
| `the_production_latin_branch_reads_the_real_crop_from_the_models_directory` | items 1, 2, 4 (production names + digests accept the real files; reference text) |
| `a_real_detector_with_a_corrupt_recogniser_is_refused_naming_only_the_recogniser` | item 3 "wrong hash" for the recogniser (CI cannot make the detector pass its digest) |
| `the_ocr_command_reads_a_latin_page_with_the_real_models` | items 1, 2 end to end through the binary (replay detector, TXT report) |

Distinct tests: 23 (15 + 5 + 3). Runs: default tier 13 (8 + 5), onnx tier 18 (13 + 5) plus 3 ignored.

Two `lo6_latin_cli.rs` tests are GREEN on the unmodified HEAD by design
(`ocr_without_the_ocr_engine_key_uses_the_manga_default`,
`clean_with_the_latin_engine_and_ocr_off_runs_and_exports_the_page`): they are regression guards on
what must NOT change; their red evidence is the mutants (`evidence/cli_file_vs_unmodified_head.log`,
`evidence/mutations.txt`). Against the `todo!()` stubs every test is red (0/13, 0/18, 0/3).

## 7. Spec ambiguities and tensions (named, not resolved)

1. Item 4's command vs what it can do today (section 4). Flagged; the interim sentence is not
   required by any test and is constrained only by the negative assertions listed in section 4.
2. Item 10 / §16.38 item 19(a) vs D1's local constants: recorded as D12, provisional ruling
   "accept the interim", pending the maintainer.
3. `clean` (D6): item 9 vs §14 item 7. For the maintainer.
4. B1 (LO-4b, open): one test here runs the toy graphs in the onnx tier that CI runs.
5. Item 3 places "wrong hash" among the failures at "factory construction"; the manga path's
   precedent resolves and hashes in the CLI, before the engine constructor, and so does this plan.
   The class is the same (run-fatal, before any page); only the code location differs from a literal
   reading of "factory construction". I read item 3 as naming the moment (startup), not the function.
6. `models verify`/`models path` do not see the Latin files until the registry task (section 4).
   This is the harm §16.38 item 19(a) names, reached for that window; see D12 (the first draft
   called it "not a spec violation", which understated it).

## 8. Edits owed outside this task (text only; none made here)

Spec edits happen on the integration line through the fresh-reader step (CLAUDE.md step 1a and
the unified-spec rule); none is made by this task or its implementation call. Line numbers are as
read at HEAD `a224845`.

- `docs/PIPELINE_SPEC_V1.md` §16.57 item 9 ("the one for the engine dispatch lands with the engine
  task") and §14 item 33 ("which will carry it when written"): mark the dispatch comment as landed,
  with the commit.
- §6, spec line 471, the `ocr_engine` paragraph's last sentence: "The key has no effect on behaviour
  until the engine lands." It becomes false when LO-6 lands (the key selects the engine for `ocr`,
  and under D6 (B) makes `clean` refuse); needs a qualifying back-pointer to the §16.57 entry that
  records LO-6.
- §15 item 4 (WORKSTATE and the fix brief call it "15.4 item 4"; it is item 4 of §15, "Tesseract
  deferred to v1.5"), spec line 1470 ("v1's manga-ocr-only OCR exactly matches upstream's own
  default-profile behavior") and §16.23, spec line ~3871 (the "Tesseract/non-Japanese OCR ...
  v1.5+" ground): back-pointers or notes to §16.57. This is `docs/WORKSTATE.md`'s obligation (c)
  for §16.57 ("found by the reader and not yet done"), still open; LO-6 is the task that makes a
  non-manga engine reachable, so it is the latest point at which (c) should be discharged.
- Any of the above that adds a supersession marker (`QUALIFIED`, `NARROWED`, ...) moves
  `spec_supersession.rs`'s `EXPECTED_PARSED_CLAIMS` and may move rows that `a4d_claim_sites.rs`
  pins: a mechanical re-pin of those two gates in the same commit, re-measured, never a
  pre-computed count (cookbook rules 6 and 14b).
- The D6 ruling line: the Orchestrator's provisional ruling (B) and the maintainer's final ruling,
  transcribed as a §16.57 addendum (or a new §16.x) with its scope quoted; under (B) or (C) it adds
  a `clean` behaviour no spec text states today.
- The D12 ratification line: that LO-6 shipped an interim pc-cli-local name/digest pair outside
  `pc_models::ALL`, quoting §16.38 item 19(a)'s harm and stating that it was reached for `models
  verify`/`models path` until the registry task; in the registry task's spec transcription, or in
  LO-6's own if LO-6 merges first. Under D12 option (ii) this line is not needed.
- The B1 ruling (inherited) and, if toy graphs are ruled in-scope for CI, the `ci.yml` comment on the
  `test-onnx` step.
- `docs/WORKSTATE.md`: freeze record of v05, then the implementation entry.
- README: a user section for `ocr_engine = "latin"` (manual placement until the registry task;
  `device = "cpu"`; the `clean` outcome of D6). CHANGELOG: the same, once user-visible.
- The registry task (blocked on the URL): pc-models entries, `d1_resolve.rs` per item 10,
  `expected_size`, the §6 back-pointer, D1's changes in `src/ocr.rs` (the two initialisers, the
  interim sentence of D4 and the "not registry entries yet" comments), and the
  `models_download_optional_command` / `inpainter.rs` comments again if their wording names LO-6's
  caller as the only one.

## 9. Review findings applied (independent review of the first draft, 2026-12-03)

Recorded so the next reader knows what changed and why; evidence in `E_lo6/evidence/`.

- F1 (owed edits incomplete): `models.rs:204-206` and the paired `inpainter.rs:14-20` added to
  section 1; spec §6 line 471, §15 item 4, §16.23, the gate re-pins, the D6 and D12 lines added
  to section 8.
- F2 (the claim "pins NOTHING about the interim sentence" was false): narrowed in section 4 and
  section 7 to the negative assertions that actually constrain it; no assertion was loosened.
- F3-A/F3-D (wrong-digest test passed with swapped labels and with the recogniser's actual digest
  omitted): D5 now states the labels; the test is renamed
  (`wrong_latin_bytes_are_refused_naming_each_file_with_its_own_expected_and_actual_digest`), the
  recogniser file holds different garbage (35 bytes, sha256 `1b9a900c...`), and each file's entry
  is checked for its own `expected`/`actual` pair and for the absence of the other file's digests.
- F3-B (a message dropping `--cache-dir '<root>'` passed): the three Latin missing/mismatch tests
  compare against `models_download_optional_command(Some(cache.path()))`, with the premise that it
  carries `--cache-dir` asserted.
- F3-C (a manga arm re-implemented without the sha256 check passed): new source pin
  `the_dispatch_sends_manga_ocr_straight_to_build_factory_for_device` (section 2).
- F4 (D1 vs §16.38 item 19(a) / §16.57 item 10): D12.
- F5 (the interim sentence attributed to item 4 a claim item 4 does not make): reworded to "not in
  the download registry yet" (section 4).
- F6 (the binary tests read the machine's app config): hermetic environment in `lo6_latin_cli.rs`
  and in the one binary test of `lo6_latin_cli_real.rs`.
- F7 (two text inaccuracies): the module comment of `lo6_latin_dispatch.rs` claimed every non-B1
  test is a refusal "before an `ort` session exists" (one attempts the session build on a non-ONNX
  file), and D1 said "one site".

Not addressed (outside the brief of the fix call, reported to the Orchestrator): the review's own
harness had two further surviving mutants, G (`clean`'s refusal only when `device = "cpu"`: with
`cuda` the run still stops loudly, at the Latin CUDA refusal, so no silent behaviour; read from
the reference's `run_clean`, not run) and H
(presence by `exists()` instead of `is_file()`: a DIRECTORY named like a model file is not tested).
