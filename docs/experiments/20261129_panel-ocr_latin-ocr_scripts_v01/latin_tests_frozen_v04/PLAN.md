# LO-4b plan: the ONNX-backed Latin OCR engine (spec §16.57 items 1, 2, 3; brief `BRIEF_tests_lo4b.md`)

Status: DRAFT for the Orchestrator's test review (CLAUDE.md step 2). Tests drafted, not yet frozen.
Written by the Senior Rust Engineer test-drafting call of 2026-12-02 against HEAD `dfd73a6`.

## 1. Scope

In: a new module `crates/pc-ocr/src/latin/engine.rs` (`#![cfg(feature = "onnx")]`), one
`#[cfg(feature = "onnx")] pub mod engine;` line in `crates/pc-ocr/src/latin/mod.rs` (see D11),
`pub(crate)` on two existing private functions of `crates/pc-ocr/src/onnx.rs` (`build_session`,
`collect_metas`; see D2), the four frozen test files, the test data directory
`crates/pc-ocr/tests/data/lo4b/` and six oracle scripts under `crates/pc-ocr/tests/oracle/`.

Out (brief): registry entries, pc-cli dispatch, `clean`, README/CHANGELOG, DEVIATION comments, spec
edits, any change to the merged latin modules beyond the D11 line. Hash checking stays where it is
(D1).

Classification: **heavy**, one isolated implementation call (new `ort` code, two sessions, a new
public API, a visibility change in `onnx.rs`). The model-free compose test file
(`lo4b_latin_compose_model_error.rs`) is **simple** and needs no implementation at all: it is green
on the current tree and pins existing behaviour (section 6).

## 2. API the tests require (`pc_ocr::latin::engine`, feature `onnx`)

```rust
pub const LATIN_INPUT_NAME: &str = "x";             // both official models (measured, onnxruntime)
pub const LATIN_OUTPUT_NAME: &str = "fetch_name_0"; // both official models

pub struct LatinDetectorSession { /* Mutex<ort::Session>, Vec<TensorMeta> x2 */ }
impl LatinDetectorSession {
    pub fn from_path(path: &Path) -> Result<Self, StageError>;     // run-fatal: StageError::Model
    pub fn inputs(&self) -> &[crate::onnx::TensorMeta];
    pub fn outputs(&self) -> &[crate::onnx::TensorMeta];
}
impl compose::LineDetector for LatinDetectorSession { .. }        // per box: StageError::Inference

pub struct LatinRecognizerSession { /* same */ }
impl LatinRecognizerSession {
    pub fn from_path(path: &Path) -> Result<Self, StageError>;     // + class dimension == 838
    pub fn inputs(&self) -> &[TensorMeta];
    pub fn outputs(&self) -> &[TensorMeta];
}
impl compose::LineRecognizer for LatinRecognizerSession { .. }

pub struct LatinOcrEngine { detector: LatinDetectorSession, recognizer: LatinRecognizerSession }
impl LatinOcrEngine {
    pub fn from_paths(detector: &Path, recognizer: &Path) -> Result<Self, StageError>; // = Cpu
    pub fn from_paths_for_device(detector: &Path, recognizer: &Path, device: Device)
        -> Result<Self, StageError>;
    pub fn detector(&self) -> &LatinDetectorSession;
    pub fn recognizer(&self) -> &LatinRecognizerSession;
}
impl OcrEngine for LatinOcrEngine { .. }   // recognize = recognize_crop(&crop.to_rgb8(), .., &FROZEN_DB_PARAMS)

pub struct LatinOcrFactory { .. }          // D7
impl LatinOcrFactory { pub fn new(engine: LatinOcrEngine) -> Self; }
impl OcrEngineFactory for LatinOcrFactory { .. }  // Some(&engine) for every language and for None
```

All three structs must be `Send + Sync` (tested at compile time); with `Mutex<ort::Session>` fields
they are, as `MangaOcrSessions` is.

## 3. Construction (all failures run-fatal `StageError::Model`, §16.57 item 3)

`from_paths_for_device`, in order:
1. `device != Device::Cpu` -> refuse (no silent fallback, §16.22 item 5(c)); the message names `cuda`
   and the `device = "cpu"` remedy. Refused unconditionally, whether or not the build has the `cuda`
   feature (D6).
2. `crate::onnx::ensure_model_file` on both paths (detector first): a missing file names its path.
3. Each session: `crate::onnx::build_session(path, &DevicePolicy::cpu())` (ONNX load failure ->
   `Model` naming the path), then `collect_metas` on inputs and outputs, then
   - exactly one input named `x` and exactly one output named `fetch_name_0` (D4); the message names
     the file and the names found;
   - recogniser only: the output has rank 3 and its LAST dimension is the static value 838
     (`LATIN_NUM_CLASSES`); a symbolic (-1) class dimension is refused (D3). The rank-3 condition is
     untested (no toy has another rank with a last dimension of 838; README, Known limits).
   The I/O metadata stays on the session and is reported by `inputs()` / `outputs()` (the existing
   `TensorMeta` mechanism; `onnx::describe` can render it for logs).

## 4. Running (all failures per box `StageError::Inference`, through `recognize_crop`)

- Detector: `Tensor::<f32>::from_array(([1, 3, h, w], input.to_vec()))`, lock, `run(inputs!["x" =>
  ..])`, `get("fetch_name_0")`, `try_extract_tensor::<f32>()`, copy to an owned `Vec`, drop the guard.
  Shape must be `[1, 1, h, w]` else `Inference` (compose checks the length again).
- Recogniser: `[1, 3, 48, width]`; the output must be `[1, T, C]` (C >= 1); return `(values, C)`;
  compose's `greedy_decode` rejects C != 838, partial rows and non-finite scores.
- Errors inside the wrappers are `Inference`; compose re-labels ANY variant to `Inference` anyway
  (`at_step`), which is what `lo4b_latin_compose_model_error.rs` pins.
- Lock scope: exactly `run` + the copy into owned buffers (cookbook rule 5). Poison recovery with the
  same per-site justification as `crate::onnx` (ort rc.12 `Session::run(&mut self)` -> `run_inner(&self)`
  only reads the session); nothing in our code can panic inside the guard, so this is unreachable and
  untested (a CONTROL mutant in `mutate.py` documents it).
- `recognize(&DynamicImage)`: `crop.to_rgb8()` (alpha dropped, like PIL's `convert("RGB")` in the
  reference); a zero-size crop fails in `det_tensor` as `Inference` before any model runs.

## 5. What is reachable without the real model files

Everything except bit-level parity with the real networks. Tiny ONNX models (`tests/data/lo4b/*.onnx`,
241 B to 13.9 KB each, 13 files; 112,422 bytes for the whole directory with the 4 PNGs) are written by `oracle/lo4b_onnx_writer.py` (protobuf wire format by
hand: the `onnx` package is not installed and no dependency is added) and checked by
`oracle/lo4b_toy_models.py` with onnxruntime 1.32.0 (names, declared/inferred shapes, a run, and for
the two fixed-size variants a refused run). With them the CI (`onnx` tier) exercises: real `ort`
session construction, every construction refusal of item 3 except "wrong hash" (D1), every per-box
class of item 3 including real ORT run errors on both sessions, the wrappers' tensor layout, a full
toy pipeline end to end against the Python reference, and an 8-thread smoke on one shared engine.

Real weights: 5 opt-in `#[ignore]` tests (`lo4b_latin_engine_real.rs`), model paths from
`PANEL_OCR_LATIN_DETECTOR` / `PANEL_OCR_LATIN_RECOGNIZER`, sha256 checked against the upload bundle.

## 6. Tests (traceability)

`lo4b_latin_engine.rs` (onnx tier, 25 tests, toy models):

| test | spec |
|---|---|
| `the_engine_reads_each_toy_crop_as_the_reference_pipeline_does` | item 1 (reference `run_variant(rgb,"O1")` with real sessions) |
| `a_blank_crop_reads_as_empty_text_not_an_error` | item 3 "Not an error: zero detected lines" |
| `the_detector_session_takes_nchw_input_and_returns_the_row_major_map` | item 1 (reference `DET.run` I/O layout) |
| `the_recogniser_session_takes_nchw_input_and_returns_one_838_class_row_per_time_step` | item 1 (reference `REC.run`), 838 classes |
| `the_engine_reports_the_io_metadata_of_both_toy_models` | brief: report I/O metadata (existing `TensorMeta` mechanism) |
| `a_missing_detector_file_is_run_fatal_and_names_that_file`, `a_missing_recogniser_file_...` | item 3 "a model file missing" |
| `a_detector_file_that_is_not_onnx_...`, `a_recogniser_file_that_is_not_onnx_...` | item 3 "an ONNX load failure" |
| `a_detector_input_not_named_x_...`, `a_detector_output_not_named_fetch_name_0_...`, `a_recogniser_input_...`, `a_recogniser_output_...` | item 3 "wrong input or output names" |
| `a_recogniser_with_837_classes_is_run_fatal` | item 3 "a recogniser class dimension other than 838" |
| `a_recogniser_whose_class_dimension_is_symbolic_is_run_fatal` | item 3, reading D3 (contested) |
| `device_cuda_is_run_fatal_even_with_two_valid_models` | item 3 "`device = \"cuda\"` with the Latin engine" |
| `device_cpu_builds_an_engine_that_reads_the_toy_crop` | item 1 "CPU only" (the refusal is about CUDA, not every device) |
| `a_zero_size_crop_is_a_per_box_error_and_the_engine_still_reads_the_next_box` | item 3 "an empty or zero-size crop", fail-open |
| `a_detector_run_error_...`, `a_recogniser_run_error_...` | item 3 "an ORT run error" |
| `a_detector_map_of_the_wrong_size_...` | item 3 "a decode buffer of the wrong size" |
| `a_non_finite_detector_map_...`, `a_non_finite_recogniser_score_...` | item 3 "a non-finite value in the detector map or recogniser output" |
| `the_engine_and_its_sessions_are_send_and_sync` | engine.rs `OcrEngine: Send + Sync` (§4.5 sharing) |
| `eight_threads_sharing_one_engine_all_read_the_reference_texts` | same, concurrent smoke |

`lo4b_latin_factory.rs` (onnx tier, 1 test): item 2 "a selected Latin engine reads every box" (D7).

`lo4b_latin_compose_model_error.rs` (default tier, 3 tests): item 3 per box + cookbook rule 4; closes
the LO-4a review gap (a `StageError::Model` / `InvalidInput` from either runner becomes a per-box
`Inference` that keeps the message). Green on the current tree by design; red under the two compose
mutants.

`lo4b_latin_engine_real.rs` (opt-in, 5 tests): real I/O metadata; sampled detector-map values within
1e-4 of the Python reference; each of 8 reference lines read by the real recogniser to the reference
text with the reference time-step count; the engine's text of 4 crops equals the reference text; a
white crop reads as "". Tolerance justification: README and the test's module comment.

## 7. Decision points (two reasonable engineers could disagree) -- my recommendation in bold

- **D1 Hash check.** The brief: "wrong hash if the existing mechanism hashes". The existing engine
  constructor (`MangaOcrEngine`) does NOT hash; `pc-cli/src/ocr.rs::resolve_managed_model` does, before
  the engine is built, against the registry digest. Item 3's "wrong hash ... at factory construction"
  is therefore satisfied by the CLI factory path once the registry entries exist (blocked on the
  repository URL). **No hashing in the engine; no LO-4b test; the wrong-hash test belongs to the CLI
  wiring task.** Alternative: hash in the engine with digests passed in (duplicates the CLI mechanism).
- **D2 Session options.** Two existing mechanisms: `pc_ocr::onnx::build_session` (manga-ocr: Level3,
  intra/inter threads 0, no flush-to-zero, device policy via `pc_ort::apply_device_policy`) and
  `pc_detect::onnx`'s `SessionTuning` (flush-to-zero on by default, configurable threads, worker
  thread). **Reuse the manga-ocr `build_session` (make it and `collect_metas` `pub(crate)`)**: same
  crate, same stage, and no FTZ matches the Python oracle's default session (measured Rust vs Python
  drift with it: max 1.85e-5 on the map, 2.03e-5 on recogniser scores). Disagreement possible on FTZ
  for speed (G7b, the in-pipeline timing gate of item 8, is not measured here). Not pinned by a test.
- **D3 Symbolic class dimension.** Item 3: "a recogniser class dimension other than 838". A model whose
  session metadata reports -1 cannot be shown to have 838 at construction. **Refuse it (run-fatal)**;
  the alternative is to accept it and let the per-box decode check catch 837 at run time, which turns a
  configuration error into a warning per box. Pinned by one test, in its own function; drop it if
  overruled. Measured while building the toy: onnxruntime reports the INFERRED shape (838 through a
  plain MatMul even when the graph output declares a symbol), so -1 only appears when the class count
  is genuinely data-dependent.
- **D4 Exactly one input/output vs "has an input named x".** **Exactly one** (the reference feeds one
  input dict and reads `[0]`). No toy has extra I/O, so the tests do not decide this.
- **D5 Detector output rank/channel check at construction (beyond the spec text).** A recogniser file
  given as the detector passes the name checks (both models use `x` / `fetch_name_0`) and then fails
  every box at run time (its input height is fixed at 48), i.e. a per-box warning storm instead of a
  startup error. The opposite swap is caught by the 838 check. Paths come from the registry, so a swap
  needs a hand edit. **Not in LO-4b** (item 3 names only names and the class dimension); raise if
  wanted. Not tested either way.
- **D6 Device order and scope.** **Device first, before any file is touched; refused whatever the
  build's features.** Tests use two valid models so the order is not pinned.
- **D7 Factory location.** **`LatinOcrFactory` in `pc_ocr::latin::engine`**, mirroring
  `MangaOcrFactory` in `pc_ocr::manga`; the CLI task only selects it. Its test is a separate file so
  the decision can move without editing a frozen file.
- **D8 `languages()`.** Advisory (engine.rs: "`OcrEngineFactory` owns the actual routing decision"),
  read by no production code (grep). **`&[Language::English]`** (the only Latin-script value of the
  enum). Not pinned; alternatives are `&[]` or every language.
- **D9 Opt-in tests fail when their variables are unset.** The `p7_*` precedent prints "skipping" and
  passes. **Fail** (they are `#[ignore]`, so they never run by default; a green `--ignored` run then
  proves they ran, cookbook rule 6).
- **D10 Test data.** 13 toy models (deterministic producer, byte-identical on re-run) and 4 PNG crops
  (112,422 bytes for the directory) under `crates/pc-ocr/tests/data/lo4b/`, NOT under
  `tests/fixtures/recorded/`: they are inputs, not recorded model output, so the recorded-fixture
  review rule does not apply; every expected value lives in the test files as literals from the
  producers. The PNGs are not reproducible elsewhere (FreeType rasterisation), hence pinned by RGB
  pixel digest. Fonts: Pillow's embedded Aileron (CC0) and DejaVu Sans (free licence), synthetic text.
- **D11 Module path.** The brief names `pc_ocr::latin::engine`, which needs one line in the merged
  `latin/mod.rs`; the brief also fences "any change to the merged latin modules". **Add the one cfg'd
  `pub mod engine;` line** (and one sentence of the module doc, which today says the engine is "a
  separate task"); the alternative `pc_ocr::latin_engine` avoids touching `mod.rs` but splits the
  Latin code across two places. The tests import `pc_ocr::latin::engine`.
- **D12 Error-message content.** The run-fatal tests assert the message contains the offending path and
  the found name (`images`, `maps`, `pixel_values`, `logits`, `837`; the class count is looked for
  with the path removed, since the toy's file name contains `837`) and, for the device, `cuda` and
  the remedy text `device = "cpu"`. These are diagnostic requirements of this plan, not spec text.

## 8. Spec ambiguities found

- A1 (= D1) "wrong hash" names a check the engine has no digest for until the registry entries land.
- A2 (= D3) "class dimension other than 838" does not say what a symbolic dimension is.
- A3 Item 3's per-box "decode buffer of the wrong size" on the RECOGNISER side cannot be produced by a
  real session whose metadata passed the 838 check (onnxruntime infers the class dimension), so it is
  reachable only through a model that lies about its shape; it stays covered by LO-4a's scripted
  compose tests (`recogniser_scores_with_837_classes_...`), not here.
- A4 Item 3 says the CUDA refusal happens "at factory construction"; the engine refuses at engine
  construction, which the CLI factory performs before any page, so both readings hold. The CLI task
  must still not resolve `device = "cuda"` into a CUDA policy for the manga path first.
- A5 Item 8's G7b timing gate is a task of §16.57 and is not part of these tests.
