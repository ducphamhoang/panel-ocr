<!-- TEMPORARY, delete when consumed (when §16.59 and the router implementation have landed). Continuation scaffolding copied 2026-12-05 from the session scratchpad so a restart does not lose it; not normative. -->
# Balloon router: architect's plan (draft for the joint plan; PLAN ONLY, nothing in the repo edited)

Author role: Technical Architecture (read-only). Repo HEAD read: `de2d5d7` on `claude/zealous-keller-zg8la1`.
Tier: Spec-sensitive (trimmed per maintainer decision 4). Written without sight of the engineer's plan.

Legend used throughout: **[V]** = verified by me with a command whose output is quoted in section 9;
**[A]** = assumption, stated so it stays visible; **[D]** = a design choice I am making and that the
engineer may contest; **[OPEN]** = needs the maintainer (not mine or the engineer's to take).

---

## 0. One-paragraph summary

Put the router at the **pipeline level**, between the detect checkpoint (`#raw.json`) and
`PreprocessStage`, as a filter over `PageDataRaw.blocks` that leaves `raw_mask` and `#raw.json`
untouched. That is exactly the shape the measured emulation had (it edited the cached `#raw.json`
blocks and re-ran from preprocessing with the detector's raw mask unchanged), it leaves
`pc_detect::run`, `DetectStage`'s frozen `Ctx` and every recorded detector fixture untouched *by
construction*, and it makes "key off = byte-identical" a property of one `if` in `run_stages`
rather than of a filter inside the detector. Pure policy, tensor building and output decoding live
in a new ungated `pc_detect::router` module (testable with no ORT); the ORT session lives in
`pc_detect::router_onnx` behind the existing `onnx`/`cuda` features (no manifest change). The model
is a `Requirement::Optional` registry entry pointing at the upstream Hugging Face commit. The key is
`[text_detector] balloon_router = "off" | "lenient"`, default `"off"`. **Eight frozen tests go red
under the minimal registry+key+profile change (measured, section 9) plus one mechanical re-pin;
they need an exit-2 amendment recorded in §16.59, the same route §16.57 item 10 took.**

---

## 1. Ambiguities named, and what the design assumes

1. **"Same place as the §16.56 coverage filter's data" (brief) vs "after detection, before masking"
   and the emulation (WORKSTATE (11)).** Read literally, the brief could mean inside
   `pc_detect::run` on the *pre*-coverage-filter `detection.blocks`. The emulation did something
   narrower and checkable: `rt/route.py` [V] reads `raw_backup/*#raw.json` (= `PageDataRaw.blocks`,
   i.e. **after** the coverage filter, **after** `refine_mask`), drops blocks, writes the file back,
   and the binary re-runs with `--skip-text-detection`, so the raw mask was the one refined from
   *all* blocks. Filtering before `refine_mask`/`refine_undetected_mask` would change the raw mask
   (a dropped block's pixels become "undetected" mask for `refine_undetected_mask`) and would no
   longer be the measured configuration. Since both filters only *drop* per block with no
   interaction, coverage-then-router and router-then-coverage give the same block set; the only
   placement that differs from the evidence is "before refine". **Design: post-coverage, at the
   pipeline, raw mask untouched.** [D]
2. **Coordinate space.** The router returns boxes in the pixel space of `orig_target_sizes`. The
   emulation fed the original JPEG with `[[W,H]]` of the original and compared against
   `#raw.json` rects, which are in **base-image** coordinates. On all 49 measured pages
   `scale == 1.0` [V: 45 pages 1200x1660, 4 others, all scale 1.0], so the two spaces coincided and
   **the evidence says nothing about `scale != 1`**. Design: feed the router the **base image**
   (`PageDataRaw.base_image`) with `orig_target_sizes = [[base_w, base_h]]`, so its boxes are
   already in block coordinates, no float re-mapping. Identical to the emulation at scale 1. [D][A:
   behaviour at scale < 1 is unmeasured]
3. **Which resize.** The model card's `preprocessor_config.json` says PIL bilinear (`resample: 2`)
   [V], the emulation used `cv2.resize(..., INTER_LINEAR)` [V]. The evidence was taken with cv2.
   Design: `pc_detect::onnx::resize_bilinear_rgb` (the repo's existing cv2-`INTER_LINEAR` twin,
   half-pixel centres) to 640x640, no letterbox. This matters: on the repo's own recorded page
   E01P01, swapping the filter to `INTER_AREA` moves the only `text_free` score that decides a drop
   from 0.303 to 0.287 and **flips the decision** [V]. [D]
4. **"cpu vs cuda follows `[general] device`" (brief).** Two precedents disagree: §16.47-§16.49
   register CUDA for every main stage; §16.57 item 3 *refuses* CUDA for the new Latin engine. The
   brief reads as "honour the device". Design: honour it through `pc_ort::apply_device_policy`
   (`error_on_failure`, no silent EP fallback), label the CUDA path **unmeasured** in §16.59, add an
   opt-in CUDA-tier decision-parity test. [D] If the maintainer prefers the Latin precedent, the
   alternative is a run-fatal refusal at startup; either is one function. [OPEN, low stakes]
5. **§16.58 B1 does not cover new toy graphs.** The brief says "toy graphs, per §16.58 B1". B1's
   text, verbatim: *"What is ruled is the permission for these graphs; ... this entry draws from it
   no general rule about other ONNX files"*, and §7.2's back-pointer repeats *"The ruling names
   those graphs only"*. So router toy graphs running in CI's `onnx` tier need **a one-sentence
   extension of B1 by the maintainer**. Until then those tests are `#[ignore]` and run by the
   Orchestrator at the gate. [OPEN] The design keeps the CI-critical logic (W/H order, RGB, /255,
   decoding, policy) in ungated pure functions so CI coverage does not depend on that ruling.
6. **Does the router apply to `ocr`?** Evidence is cleaning damage only. Design: router runs only
   when `!options.performing_ocr`; `ocr` with `balloon_router = "lenient"` logs one WARN at startup
   ("applies to `clean` only") and does not load the model. [D][OPEN] (The alternative, routing in
   both, is the same code without the condition and drops SFX from OCR reports, unmeasured.)
7. **Per-image router failure: fail the page, or fail open?** Not in the proposal. Fail-open
   (keep all blocks) silently produces B0 output on a page the user opted out of; fail-closed (drop
   all) silently skips a page. Design: **per-image `Failed`** (cookbook rule 4: `detect(&image)`
   takes the image), exit 2, step label `Step::Preprocess` (the router runs at the head of the
   preprocess step, so the failed step is the one whose checkpoint is not written; resuming with
   `--skip-text-detection` re-runs it). [D] (`Step::Detect` is the defensible alternative label.)
8. **Local file name.** Upstream's file is `detector.onnx`; `ModelSpec.file_name` is the name in
   the managed cache, independent of the URL (`pc_models::install` writes `models_dir.join(spec.file_name)`
   [V]). A bare `detector.onnx` next to `comictextdetector.pt.onnx` is an invitation to confusion in
   `models path`. Proposal: `file_name = "comic-text-and-bubble-detector.onnx"`, `name =
   "balloon-text-router"`. §16.57's correction "file names follow the upload bundle" was about files
   *this project* uploaded; here nothing is uploaded. [D][OPEN if the maintainer prefers the upstream name]
9. **Is `skipped_not_balloon` "reported" by default?** Yes for completed pages: `run_clean` passes
   `!args.hide_analytics` [V], so analytics print by default. **No for a page whose every block is
   routed out**: it becomes `Skipped { NoTextDetected }`, and `render_analytics` prints only
   `Completed` outcomes [V], so its skipped list would vanish and the summary would say "no text
   detected" about a page that had text. Design: a WARN for that case naming the page and count
   ("all N detected blocks routed out as non-balloon; exported untouched"), plus an INFO per page
   with drops. `SkipReason` is a ratified closed set (§16.12 item 12) and is **not** extended. [D]

---

## 2. Module boundaries and interfaces

### 2.1 `pc-config` (`crates/pc-config/src/profile.rs`, `validate.rs`, `default_profile.toml`)
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BalloonRouterMode { #[default] Off, Lenient }   // re-exported from lib.rs
// TextDetectorConfig gains, last:  pub balloon_router: BalloonRouterMode,   default Off
// Profile::TABLES["text_detector"] gains "balloon_router" after "confidence_rescue_threshold"
```
- Strict values only (`off`, `lenient`); any other value (incl. `strict`, `on`, `P2`, `Lenient`,
  non-strings) fails the load with the error naming `text_detector.balloon_router` — the
  `ocr_engine` mechanism and its known inline-table limitation, inherited and documented, not fixed.
- `default_profile.toml`: `balloon_router = "off"` line after `confidence_rescue_threshold`.
- Name chosen so the enum (config) and the trait (`pc_detect::BalloonRouter`) do not collide.

### 2.2 `pc-detect` — new `src/router.rs` (ungated, pure, no ORT)
```rust
pub const ROUTER_INPUT_SIZE: u32 = 640;
pub const LABEL_BUBBLE: i64 = 0; pub const LABEL_TEXT_BUBBLE: i64 = 1; pub const LABEL_TEXT_FREE: i64 = 2;
pub const TEXT_BUBBLE_MIN_SCORE: f32 = 0.5;   // inclusive
pub const TEXT_FREE_MIN_SCORE:  f32 = 0.3;    // inclusive
pub const DROP_MIN_OVERLAP:     f64 = 0.5;    // inclusive

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RouterDetection { pub label: i64, pub x1: f32, pub y1: f32, pub x2: f32, pub y2: f32, pub score: f32 }
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RouteScores { pub tb: f64, pub tf: f64 }

pub fn overlap_fraction(block: Rect, det: &RouterDetection) -> f64;          // area(block ∩ det)/area(block), 0 for zero-area block
pub fn route_scores(block: Rect, dets: &[RouterDetection]) -> RouteScores;     // max, not sum
pub fn drops_lenient(scores: RouteScores) -> bool;                             // tf >= 0.5 && tf > tb
pub fn route_lenient(blocks: Vec<DetectedBlock>, dets: &[RouterDetection])
    -> (Vec<DetectedBlock>, Vec<pc_core::SkippedBlock>);                       // order-preserving
pub fn router_input_tensor(image: &RgbImage) -> Vec<f32>;                       // [1,3,640,640] NCHW, RGB, /255
pub fn router_target_size(image: &RgbImage) -> [i64; 2];                        // [W, H]
pub fn decode_router_outputs(labels: &[i64], boxes: &[f32], scores: &[f32])
    -> Result<Vec<RouterDetection>, StageError>;                                // shape + finiteness checks

/// Per image by construction (cookbook rule 4): takes the image.
pub trait BalloonRouter: Send + Sync {
    /// Detections in `image`'s own pixel coordinates.
    fn detect(&self, image: &RgbImage) -> Result<Vec<RouterDetection>, StageError>;
}
```
Arithmetic pinned to the emulation (`rt/route.py`, [V]): overlap in `f64` from `i32` rect corners
and `f32`-widened detection corners; `ix = max(0, min(x2,D.x2) - max(x1,D.x1))`, same for y;
block area `(x2-x1)*(y2-y1)` (the repo's exclusive-`x2` convention, §16.6 item 5, matches the
script's use of raw.json rects). Score gates compare in `f32` (`score >= 0.3_f32`): I checked that
the set of `f32` values `>= 0.3_f64` equals the set `>= 0.3_f32` (0.3_f32 = 0.30000001192092896 > 0.3 and
its predecessor 0.29999998211860657 < 0.3, measured), so this equals Python's `float(score) >= 0.3`; a boundary test pins it.

### 2.3 `pc-detect` — new `src/router_onnx.rs` (`#[cfg(feature = "onnx")]`)
```rust
pub const ROUTER_IMAGE_INPUT: &str = "images";
pub const ROUTER_SIZE_INPUT:  &str = "orig_target_sizes";
pub const ROUTER_OUTPUTS: [&str; 3] = ["labels", "boxes", "scores"];
pub struct OnnxBalloonRouter { session: Mutex<Session> }
impl OnnxBalloonRouter {
    /// Run-fatal `StageError::Model` naming the file: missing file, load failure, I/O names other
    /// than the constants above, EP registration failure.
    pub fn from_path(path: &Path, policy: &DevicePolicy) -> Result<Self, StageError>;
}
impl BalloonRouter for OnnxBalloonRouter { /* lock → run → copy to owned Vecs → unlock → decode */ }
```
- Session: `Session::builder()` → Level3 → intra/inter 0 → `pc_ort::apply_device_policy` →
  `commit_from_file`. **No `with_flush_to_zero()` and no `DenormalFlushGuard`.** Reason, not
  taste: the router is built eagerly on the main thread; if its session were the first in the
  process with flush on, ORT's process-wide `call_once` (§16.52 item 1) would set FTZ/DAZ on the
  **main thread** permanently — the float-semantics hazard §16.32 item 1 names. With flush off the
  invariant §16.52 item 3(b) states ("no `ort` call may leave the calling thread's MXCSR changed")
  holds trivially; the detector is unaffected because it already carries its own scoped guard
  (`crates/pc-detect/src/onnx.rs:752` [V]). It also matches the Python reference (onnxruntime
  default, no flush).
- Lock discipline per cookbook rule 5: hold the `Mutex` only for `Session::run` + copy-out; decode
  outside. Poison recovery justified by the same ort rc.12 citation `pc-ocr/src/latin/engine.rs`
  uses (`Session::run(&mut self)` → `run_inner(&self)`), cited in the comment, not by precedent.
- Measured model I/O [V]: inputs `images` float `[N,3,H,W]`, `orig_target_sizes` int64 `[N,2]`;
  outputs `labels` int64 `[N,K]`, `boxes` float `[N,K,4]`, `scores` float `[N,K]`; K = 300 on the
  fixture page; classes `0 bubble, 1 text_bubble, 2 text_free` (`config.json` `id2label`).

### 2.4 `pc-core` (`src/analytics.rs`) — §2.7 shared type
```rust
pub struct SkippedBlock { pub rect: Rect, pub tb: f64, pub tf: f64 }
pub struct RouterAnalytic { pub path: PathBuf, pub blocks_in: usize, pub skipped_not_balloon: Vec<SkippedBlock> }
```
(Serialize/Deserialize/PartialEq like the siblings.)

### 2.5 `pc-pipeline`
- `PipelineCtx` gains `pub router: Option<&'a dyn pc_detect::BalloonRouter>` + `with_router()`.
  Safe: zero struct-literal construction sites in the workspace; every site uses
  `PipelineCtx::new` [V].
- `ImageAnalytics` gains `pub router: Option<RouterAnalytic>`; `merge_analytics` sums `blocks_in`,
  concatenates `skipped_not_balloon`, rewrites `path` to the original strip (segment-coordinate
  rects, the same convention the OCR `removed` list already has — not fixed here).
- `run_stages`: inside the `else` (non-resumed) arm of the preprocess step, before
  `PreprocessStage::run`:
  ```text
  if !performing_ocr && profile.text_detector.balloon_router == Lenient {
      router = ctx.router or Err((Step::Preprocess, RunFatal(Model("balloon_router is on but no router was injected"))))
      image  = raw.base_image.load()?.to_rgb8()
      dets   = router.detect(&image)  -> Err => (Step::Preprocess, Stage(e))   // per image
      (kept, skipped) = route_lenient(raw.blocks, &dets); raw.blocks = kept
      analytics.router = Some(RouterAnalytic{..}); INFO/WARN per §1 item 9
  }
  ```
  `#raw.json` is written **before** this and keeps the detector's blocks; the routed set is what
  `#clean.json` and everything after it see.
- Resume semantics (falls out of the placement): `--skip-text-detection` re-runs the router on the
  cached unfiltered blocks; resuming at mask or later does not run it (its effect is in
  `#clean.json`). Toggling the key between a detect run and a `--skip-text-detection` run therefore
  works, which it would not if `#raw.json` stored routed blocks.

### 2.6 `pc-models` (`src/lib.rs`)
```rust
pub const BALLOON_TEXT_ROUTER: ModelSpec = ModelSpec {
    name: "balloon-text-router",
    file_name: "comic-text-and-bubble-detector.onnx",   // §1 item 8
    url: "https://huggingface.co/ogkalu/comic-text-and-bubble-detector/resolve/16e8a622f91fabc6b5b65c96d32d1183f8843546/detector.onnx",
    sha256: "065744e91c0594ad8663aa8b870ce3fb27222942eded5a3cc388ce23421bd195",
    requirement: Requirement::Optional,
};   // appended to ALL, last
```
URL **not** checked over the network (scope fence) [A]; an opt-in real-download test checks it.

### 2.7 `pc-cli`
- `models.rs::expected_size`: arm `"comic-text-and-bubble-detector.onnx" => Some(168_481_531)`.
  Without it the size check is silently skipped (the lo7 file documents exactly this trap).
- New `router.rs` (or in `lib.rs`): `pub struct RouterModelFile { file_name, sha256 }`,
  `pub const BALLOON_ROUTER_MODEL` reading `pc_models::BALLOON_TEXT_ROUTER`, and
  `pub fn build_balloon_router(profile: &Profile, models_dir: &Path, file: &RouterModelFile)
  -> Result<Option<Arc<dyn BalloonRouter>>, String>` — `None` when off (and the models directory is
  not touched), injectable file for the success path (the `build_latin_factory` pattern).
  Startup failures, all **run-fatal, exit 1, before any page**: file absent (message names
  `panel-ocr models download --include-optional` and `text_detector.balloon_router`), sha256
  mismatch, ORT load / I/O names / EP registration failure, build without `onnx`
  (`ROUTER_ONNX_UNAVAILABLE`, mirrors `LATIN_ONNX_UNAVAILABLE`).
- `run_clean` builds it after `check_clean_ocr_engine`, passes it through `run_pipeline` into
  `ctx.with_router`. `run_ocr`: WARN once if lenient (§1 item 6), never builds it.
- `render_analytics`: refactor to a pure `analytics_lines(&BatchSummary) -> Vec<String>` (private
  fn today, no frozen test reads it [V]) and add `router\t{path}\t{blocks_in}\t{n_skipped}` and one
  `skipped_not_balloon\t{path}\t{x1}\t{y1}\t{x2}\t{y2}\t{tb:.3}\t{tf:.3}` per dropped block. When
  `analytics.router` is `None` nothing is printed, so stdout is unchanged with the key off.

### 2.8 `xtask` (`src/recording_config.rs`)
`profile_non_default` gains a `text_detector.balloon_router` arm. It is a reader of
`TextDetectorConfig` that silently omits unknown fields (rule 14).

### 2.9 Deliberately NOT touched
`pc_detect::run` and `DetectStage` (and so every file under `tests/fixtures/recorded/`, `d7_run`,
`f1_real_page_gate`, `a4_*`, `a5_*`, `cr2`), `PageDataRaw`/`#raw.json` format, `SkipReason`, `Step`,
`DetectAnalytic`, `pc-ocr`, `pc-inpaint`, `pc-mask`, `pc-denoise`, `pc-export`, the aged-print and
deprecated profile files, `.github/workflows/ci.yml` (unless B1 is extended: then only its
`test-onnx` comment, as §16.58 item 2 did).

---

## 3. Readers of every shared format this changes (cookbook rule 14)

Enumerated with counts, not eyeballed. Commands and output in section 9.

| Format changed | Readers / writers | Action |
|---|---|---|
| `pc_models::ALL` (+1 Optional) | `pc-cli/src/lib.rs` (download/verify/path), `pc-cli/src/models.rs` (`expected_size`), `pc-models/tests/d1_resolve.rs`, `pc-models/tests/lo5_latin_registry.rs`, `pc-cli/tests/lo7_latin_registry_cli.rs`, `pc-cli/tests/x1_args.rs`; README models section; CHANGELOG | `expected_size` arm; amend d1 x3, lo7 x3 (measured red); lo5, x1_args unaffected (measured green) |
| `[text_detector]` table / `TextDetectorConfig` | `Profile::TABLES`, `default_profile.toml`, `validate.rs`, `round_trip.rs` (`set_profile`), `xtask/src/recording_config.rs`, `pc-cli/src/detector.rs` (struct update, compiles), 5 `pc-detect` tests (struct update, compile), `cr1` (count 6 and full-struct compare), `defaults.rs` (`table_registry_matches_default_document`), spec §6 TOML block, 3 profile files, README | as listed in tasks; cr1 x2 amended |
| `ImageAnalytics` | `outcome.rs` (only construction is `Default`), `merge_analytics`, `pc-cli render_analytics` | both updated; no test reads the printout |
| `PipelineCtx` | 13 test files + `pc-cli/src/lib.rs`, all via `PipelineCtx::new` | field + builder, no call-site change |
| §2.7 analytics types | `pc-core` only | additive |
| `#raw.json` / `PageDataRaw` | **unchanged by design** | — |
| `models download` stdout | lo7 tests, users | a plain download prints **three** `SKIPPED (optional)` lines; `--include-optional` now fetches +168,481,531 B also for Latin-only users — visible with the key off; recorded in §16.59 |

---

## 4. Byte-identity with the key off — how it is proven, not asserted

1. `pc_detect::run` is not edited, so every detector-level frozen test and recorded fixture is
   untouched *by construction*: `crates/pc-detect/tests/d7_run.rs`, `f1_real_page_gate.rs`,
   `a4_run_annotation.rs`, `a4_coverage_operand.rs`, `a5_annotation_determinism.rs`,
   `cr2_confidence_rescue_filter.rs`, plus `pc-testkit`'s `recorded_provenance.rs`. A reviewer
   checks this with `git diff --stat crates/pc-detect/src/lib.rs` = empty.
2. Pipeline level, unedited and required green: `pc-pipeline/tests/g1_chain.rs`,
   `g1_split_integration.rs`, `g2_batch.rs`, `l6_inpaint_pipeline.rs`, `cr3_confidence_rescue_wiring.rs`,
   `x1_ocr_report_path.rs`; `pc-cli/tests/l6_cli_wiring.rs`, `x1_ocr_report_rows.rs`.
3. **These existing tests cannot see a leak at the new site** (they never inject a router), which
   is why the proposal's "router off = byte-identical on an existing frozen fixture" is not enough:
   a detector-level fixture cannot observe a pipeline-level filter. The new tests RT5-1/RT5-2 inject
   a router that panics/counts and compare checkpoint bytes with and without it.
4. What is **not** byte-identical with the key off, and must be said: `models download` (3rd
   SKIPPED line), `models path` (+1 row), `models verify --include-optional` (+1 row),
   `--include-optional` download size.

---

## 5. Profile files and their gates

- Gates that pin profile contents [V]: only `crates/pc-config/tests/cr1_confidence_rescue_config.rs`
  and `lo5_ocr_engine_config.rs` read `profiles/`; no CI step or other test does.
- `recommended` (`profiles/20261127_..._recommended-tight-fill-and-small-text_v01.toml`): **edit
  in place**, following §16.56's recorded Orchestrator decision ("the two `_v01` profile files are
  edited in place (README links and users' saved paths stay valid)"). Measured consequence: cr1
  `the_recommended_profile_turns_rescue_on_at_0_7` goes red (it compares the whole
  `text_detector` struct) — amended to expect `balloon_router = Lenient` too. The header comment
  gains a router line with the evidence scope (49 Pepper&Carrot English pages, one artist, the
  77 % non-balloon-untouched cost, "SFX are left for the user") and the new model requirement.
  **Risk, stated:** anyone passing this path today will get a startup refusal until they run
  `models download --include-optional`. The alternative is a `_v02` file (naming rule
  YYYYMMDD_..._vNN) and leaving `_v01` as is; that breaks lo5's and cr1's `SHIPPED_PROFILES`
  constants and README links instead. I recommend in place; [OPEN] if the maintainer prefers v02.
- `aged-print`: **not edited**; resolves to off (new test pins both "file does not name the key"
  and "resolves Off"). Deprecated profile: not edited.
- The flip lands in the **last** code task (RT-6), never before the wiring: a profile naming
  `lenient` on a binary that ignores it would be an opt-in setting silently doing nothing (§14 item 7).

---

## 6. Tasks, sequencing, and the tests to write first

Order: **RT-1 ∥ RT-2 ∥ RT-3 → (RT-4 ∥ RT-5) → RT-6 → RT-7.** Merge gate: nothing reaches `main`
before RT-6 is green and RT-7's transcription is read by a fresh reader.

Every test below states the requirement it verifies (R-n, section 7) and the mutation that turns
it red. Expected values are literals or come from committed Python producers, never from the code
under test (rules 7, 13).

### RT-1 — config key (simple; batch with RT-2)
Scope: `pc-config` profile/validate/default doc, `xtask/src/recording_config.rs`, cr1 amendment.
Prereq: none. Test file `crates/pc-config/tests/rt1_balloon_router_config.rs`:
1. `balloon_router_defaults_to_off` — `Profile::default().text_detector.balloon_router == BalloonRouterMode::Off`. (R1) Mutation: default `Lenient`.
2. `the_router_key_is_registered_right_after_the_rescue_key_and_ships_as_the_string_off` — `TABLES["text_detector"]` equals the literal 7-name list in order; `DEFAULT_PROFILE_TOML` doc `["text_detector"]["balloon_router"].as_str() == Some("off")`; no warnings. (R1) Mutations: key absent from `TABLES`; shipped `"lenient"`.
3. `a_profile_without_the_key_resolves_to_off_without_warnings`. (R1)
4. `the_two_documented_values_load_to_their_own_mode` — `"off"`→Off, `"lenient"`→Lenient. (R2)
5. `every_undocumented_router_value_fails_the_load_naming_text_detector_balloon_router` — quoted: `strict`, `on`, `off `, ` lenient`, `Lenient`, `LENIENT`, `p2`, `P2`, `true`, `""`; bare: `true`, `false`, `0`, `1`, `0.5`, `["lenient"]`; anti-vacuity count literal; each error string contains `text_detector.balloon_router`. (R2; "a strict mode is not offered") Mutations: `#[serde(alias = "on")]`; an error naming only `balloon_router`.
6. `lenient_changes_only_the_router_field` — parsed lenient profile's `text_detector` == default with only `balloon_router` changed. (R2)
7. `lenient_round_trips_through_set_profile_as_the_literal_string_lenient` — save text has `balloon_router = "lenient"`, re-parse gives Lenient, no warnings. (R2) Mutation: `set_profile` not iterating the key.
8. `the_aged_print_profile_does_not_name_the_router_key_and_resolves_to_off`, `the_deprecated_profile_does_not_name_the_router_key`. (R7)
9. xtask `xtask/tests/balloon_router_provenance.rs`: `the_recording_config_keeps_the_router_off`; `profile_non_default_reports_a_lenient_router` (`{"text_detector.balloon_router": "lenient"}`). (rule 14) Mutation: arm missing.
Frozen-test amendment (exit 2, recorded in §16.59): cr1 `the_rescue_key_is_registered_and_ships_as_float_0_0_in_the_default_document`: `keys.len()` 6 → 7, comment "six keys plus `balloon_router` (§16.59)". Same claim strength (a literal count).

### RT-2 — registry entry (simple; batch with RT-1)
Scope: `pc-models/src/lib.rs`, `pc-cli/src/models.rs`, d1/lo7 amendments. Prereq: none.
1. `crates/pc-models/tests/rt2_router_registry.rs::the_router_entry_pins_the_upstream_commit_url_digest_name_and_optionality` — every field equals its literal (section 2.6); `url` contains `/resolve/16e8a622f91fabc6b5b65c96d32d1183f8843546/`; `requirement == Optional`. (R3, maintainer decision 1) Mutations: a mirror URL; `Required`.
2. `the_default_download_set_is_unchanged_by_the_router` — `selected(false)` names == the four Required literals. (R3: a default run needs nothing new) Mutation: `Required`.
3. `crates/pc-cli/tests/rt2_router_registry_cli.rs::expected_size_of_the_router_is_168_481_531`; `a_plain_models_verify_reports_no_router_row`; `models_verify_with_the_flag_reports_an_absent_router_as_not_installed` (literal row with the managed path). (R3) Mutation: arm deleted → `None`.
4. Opt-in `#[ignore]` `rt2_router_download_real`: real download, size 168,481,531, sha256 literal. Run once by the Orchestrator; result in WORKSTATE.
Frozen-test amendments (exit 2, §16.57 item 10's pattern: literal sets by name, never read back from `ALL`; tests renamed where the name becomes false), all six measured red (section 9):
- d1 `the_required_optional_partition_is_pinned_by_name`: Optional set → 3 names, `ALL.len()` 6 → 7, + `BALLOON_TEXT_ROUTER.requirement == Optional` pin.
- d1 `download_with_the_flag_selects_every_registry_entry`: 7-name literal set, `len == 7`.
- d1 `the_skipped_set_is_the_two_latin_models_without_the_flag_and_empty_with_it` → rename `the_skipped_set_is_the_three_optional_models_without_the_flag_and_empty_with_it`.
- lo7 `models_path_lists_both_latin_files_at_their_managed_paths`, `models_verify_with_the_flag_reports_both_absent_latin_files_as_not_installed`: expected sets gain `balloon-text-router` (names stay true: they still list both Latin files).
- lo7 `a_plain_models_download_names_the_two_latin_files_it_skips` → rename `a_plain_models_download_names_every_optional_file_it_skips`, three notices.

### RT-3 — pure router logic (simple, but its own call: it is the contract RT-4/5 build on)
Scope: `pc-detect/src/router.rs`, `pc-core` analytics types, committed producer
`crates/pc-detect/tests/oracle/rt3_router_reference.py`. Prereq: none.
File `crates/pc-detect/tests/rt3_router_policy.rs` (default tier). Rects use the exclusive convention.
1. `a_block_inside_a_text_bubble_detection_is_kept` — tb 1.0, tf 0.0, kept. (R4)
2. `a_block_inside_only_a_text_free_detection_is_dropped` — tf 1.0, dropped. (R4)
3. `equal_tb_and_tf_keeps_the_block` — both 1.0 → kept. (R4 "tf > tb") Mutation: `>=`.
4. `no_detections_keep_every_block` — `dets = []` → all kept, nothing skipped. (R4 "never drop on absence")
5. `tf_of_exactly_one_half_drops_and_below_one_half_keeps` — block (0,0,10,10); text_free (0,0,5,10) → 0.5 → dropped; (0,0,4,10) → 0.4 → kept. (R4) Mutation: `> 0.5`.
6. `the_text_free_score_gate_is_inclusive_at_0_3_f32` — score `0.3_f32` counts (dropped); `f32::from_bits(0.3_f32.to_bits() - 1)` does not (kept). (R4) Mutations: `>`; comparing against 0.31.
7. `the_text_bubble_score_gate_is_inclusive_at_0_5` — block fully in text_free (0.9) and text_bubble at exactly 0.5 → tie → kept; text_bubble at next-down(0.5) → not counted → dropped. (R4)
8. `bubble_and_unknown_labels_never_count` — label 0 and label 7 covering the block, plus text_free → dropped (neither protects). (R4) Mutation: `label != 2` counted as tb.
9. `overlap_is_normalised_by_the_block_not_by_the_detection` — small block inside a huge text_free box → tf 1.0, dropped; a text_free box covering 30 % of a big block → kept. (R4) Mutation: IoU.
10. `tb_and_tf_are_maxima_not_sums` — two disjoint text_free boxes each covering 30 % → tf 0.3 → kept. (R4) Mutation: sum.
11. `a_zero_area_block_and_an_inverted_detection_contribute_zero` — no NaN, kept. (R4)
12. `routing_preserves_kept_order_and_reports_each_skipped_rect_with_its_scores` — 3 blocks, middle dropped → kept `[0,2]` in order; skipped `[{rect: b1, tb: 0.0, tf: 1.0}]`. (R6)
13. `the_input_tensor_is_rgb_nchw_scaled_by_1_over_255_with_no_mean_or_std` — a 2x1 image `(255,0,0),(0,0,255)`: len `3*640*640`; channel 0 at (0,0) == 1.0, channel 2 at (639,0) == 1.0, channel 0 at (639,0) == 0.0; a uniform `(128,128,128)` image gives exactly `128.0/255.0` everywhere. (R5) Mutations: BGR order; ImageNet mean/std; missing `/255`.
14. `the_input_resize_is_the_pinned_cv2_inter_linear_twin` — tensor == `resize_bilinear_rgb(img,640,640)` scaled, on a small asymmetric image; plus 4 probe values from the committed producer's `cv2.resize(INTER_LINEAR)` on the same generated image (within 1/255, the known fixed-point gap). (R5; §1 item 3 — a filter change flipped a real decision) Mutation: `image::imageops::resize(.., Triangle)`.
15. `the_target_size_is_width_then_height` — 30x20 image → `[30, 20]`. (R5) Mutation: swap.
16. `decode_reads_k_detections_and_rejects_inconsistent_lengths` — 2/8/2 → two exact detections; 2/7/2 and 2/8/3 → `Err`. (R8) 
17. `decode_rejects_non_finite_values` — NaN score / inf box → `Err`. (R8, design §1 item 7)
18. `the_lenient_rule_on_the_committed_e01p01_blocks_matches_the_python_reference` — blocks read from the committed `tests/fixtures/recorded/detector/ja_Pepper-and-Carrot_by-David-Revoy_E01P01#raw.json`; detections = literals emitted by the committed producer (onnxruntime 1.32.0 + OpenCV 5.1.0 running the pinned model on that page's `_base.png`, cv2 INTER_LINEAR, `[[1200,1660]]`); expected decisions emitted by the producer's own independent implementation of the rule. My run gives six detections at score >= 0.3 and decisions **(674,1397,740,1438) dropped (tf 1.000, text_free score 0.303), (567,74,663,123) kept, (607,631,724,703) kept** [V]; the engineer's producer must re-derive them, not copy mine. Runs in CI, no model. (R4 on real data) Mutation: `TEXT_FREE_MIN_SCORE = 0.31` → the drop flips. The producer also records the 0.003 margin, as a diagnostic.
Not a recorded fixture group: literals from a committed producer, the §16.57 item 5 precedent; `tests/fixtures/recorded/` is not touched.

### RT-4 — ORT session (heavy, own call)
Scope: `pc-detect/src/router_onnx.rs`; producer `crates/pc-detect/tests/oracle/rt4_router_onnx_writer.py`
(hand-written protobuf, no trained weights, lo4b pattern) writing `crates/pc-detect/tests/data/rt4/`.
Prereq: RT-3. CI status of the toy tests depends on §1 item 5 [OPEN]: `#[ignore]` until the maintainer extends B1.
Toy graph `router_ok.onnx`: inputs/outputs named as the real model; `labels = [[1,2]]`; `boxes =
[[0.1,0.2,0.5,0.6],[0.5,0.5,1.0,1.0]] * [W,H,W,H]` from `Cast(orig_target_sizes)`; `scores =
[mean(images[:,0]), mean(images[:,2])]`. Variants: wrong input name, wrong output name.
1. `the_router_maps_boxes_through_orig_target_sizes_as_width_then_height` — 200x100 image → detection 0 == (20,20,100,60). Mutation: `[H,W]` → (10,40,50,120). (R5)
2. `the_router_feeds_rgb_scaled_by_1_over_255` — pure red image → scores (1.0, 0.0) within 1e-6. Mutations: BGR; no /255. (R5)
3. `a_wrong_input_name_is_a_model_error_at_construction`, `a_wrong_output_name_is_a_model_error_at_construction`, `a_missing_file_is_a_model_error_naming_the_path`. (R8, run-fatal class)
4. Own single-test file `rt4_router_mxcsr.rs` (x86_64): `building_and_running_the_router_leaves_the_calling_threads_mxcsr_unchanged` — `pc_ort::denormal::read_mxcsr_for_test()` before `from_path`, after it, after `detect`: all equal. Single-test binary so the router is the first session in the process (§16.52's lesson). (R9) Mutation: `.with_flush_to_zero()` on the router builder.
5. Opt-in real-model, `#[ignore]`, model path from `PANEL_OCR_ROUTER_MODEL`:
   `real_router_reproduces_the_python_reference_decisions_on_e01p01` — same three decisions as RT3-18; detections compared as a diagnostic (labels equal, boxes and scores printed with deltas), **decisions are the gate** (rule 7: no defensible score tolerance at a 0.003 margin).
   `real_router_decisions_match_the_measured_emulation_on_the_49_page_set` — env `PANEL_OCR_ROUTER_PARITY_DIR` (pages + the emulation's `dets.json` + `raw_backup/`, local only, never committed); pre-registered bar **235/235 identical decisions**; any mismatch is listed with both sides' tb/tf and goes to the maintainer, not auto-accepted. Orchestrator runs it at RT-4's gate and again at the end; counts in WORKSTATE.
   CUDA tier (`--features pc-cli/cuda`, opt-in): CPU vs CUDA decisions identical on E01P01.

### RT-5 — pipeline wiring (heavy, own call)
Scope: `pc-pipeline` (`ctx.rs`, `single.rs`, `outcome.rs`), `pc-core` analytics (if not in RT-3).
Prereq: RT-1 (config), RT-3 (trait). Independent of RT-4 (mock router).
File `crates/pc-pipeline/tests/rt5_balloon_router_wiring.rs`. Page 64x128; MockDetector with balloon A (8,8,48,48) and SFX B (8,64,48,104), mask fill 255 so both pass coverage and `box_min_size`. Test router = a struct implementing `BalloonRouter` returning a scripted list, counting calls, optionally panicking or erring per stem.
1. `with_the_router_off_an_injected_router_is_never_called` — Off + counting router → 0 calls; `#clean.json` has A and B. (R1/R10) Mutation: run the router regardless of the key.
2. `with_the_router_off_checkpoints_and_outputs_are_byte_identical_to_a_run_without_a_router` — Off with a *panicking* router vs no router: `#raw.json`, `#clean.json`, `#mask_data.json` and the exported image byte-equal. (R10)
3. `with_lenient_a_block_inside_text_free_never_reaches_clean_json_or_mask_data` — router: text_free over B. `#clean.json` boxes == [A]; no `#mask_data.json` region intersects B. Observed at the artifacts (rule 12). (R6)
4. `with_lenient_the_raw_checkpoint_keeps_every_detected_block` — `#raw.json` == [A, B]. (design §2.5) Mutation: filter before writing `#raw.json`.
5. `with_lenient_the_analytics_carry_each_skipped_block` — `analytics.router == Some(RouterAnalytic { blocks_in: 2, skipped_not_balloon: [{rect: B, tb: 0.0, tf: 1.0}] })`. (R6)
6. `the_router_receives_the_base_image_and_its_boxes_are_read_in_base_coordinates` — options with `input_height_upper_target = 64` on the 128-high page (scale 0.5); router asserts it got a 32x64 image and returns text_free over B's *base* rect → B dropped. Mutation: passing the original image. (design §1 item 2)
7. `a_router_error_fails_only_that_page_at_the_preprocess_step` — two pages, router errs on one: `Failed { step: Preprocess }` for it, the other `Completed`, batch exit 2. Mutation: mapping to RunFatal. (R8, rule 4)
8. `lenient_without_an_injected_router_is_run_fatal` — `RunFatal { step: Preprocess }`. (R8)
9. `a_page_whose_every_block_is_routed_out_is_skipped_as_no_text_and_exported_untouched` — documents the semantics §16.59 records (with the WARN). (R6, §1 item 9)
10. `skip_text_detection_reruns_the_router_on_the_cached_blocks` and `resuming_at_the_mask_step_never_calls_the_router`. (design §2.5)
11. `an_ocr_run_never_calls_the_router` — `performing_ocr = true`, Lenient → 0 calls. (§1 item 6; delete if the maintainer decides routing applies to `ocr`)
12. `strip_segments_route_independently_and_their_skipped_lists_merge_into_the_strip_row` — split strip with B in segment 2: one `RouterAnalytic`, `path` = original, `blocks_in` summed, B listed once. (rule 14 reader `merge_analytics`)

### RT-6 — CLI wiring and the profile flip (simple-to-medium; own call because it is the integration point)
Scope: `pc-cli` (`lib.rs`, new `router.rs`, `models.rs` already done), recommended profile file,
README, CHANGELOG. Prereq: RT-1..RT-5.
1. `crates/pc-cli/tests/rt6_router_cli.rs::clean_with_lenient_and_no_router_model_exits_1_before_any_page` — empty cache, `--detector replay:<fixtures>`, a profile with `lenient`: exit 1, stderr contains `panel-ocr models download --include-optional` and `text_detector.balloon_router`, output dir empty. (R8) Mutation: lazy construction.
2. `clean_with_the_router_off_never_looks_for_the_router_model` — same setup, key off: the run proceeds (exit 0) and the models dir is not created by the router path. (R10)
3. `a_router_file_with_a_wrong_digest_is_refused_at_startup` (onnx tier) — junk bytes under the managed name → exit 1 naming the digest mismatch. (R8)
4. `build_balloon_router_accepts_an_injected_model_file` (onnx tier, toy graph + its digest; same B1 caveat as RT-4). (R8 success path)
5. Default tier only (`#[cfg(not(feature = "onnx"))]`): `clean_with_lenient_in_a_build_without_onnx_refuses_naming_the_feature`.
6. `analytics_lines_print_a_router_row_and_one_skipped_not_balloon_row_per_dropped_block` and `analytics_lines_print_no_router_row_when_the_router_did_not_run`. (R6, R10)
7. `ocr_with_lenient_warns_and_does_not_load_the_router` (if §1 item 6 stands).
8. In `rt1_balloon_router_config.rs` (added here, not in RT-1, because it is the flip): `the_recommended_profile_turns_the_router_on_as_lenient` — file `["text_detector"]["balloon_router"].as_str() == Some("lenient")`, loads Lenient, no warnings, and `text_detector` == default with rescue 0.7 and Lenient. (R7, maintainer decision 2)
Frozen-test amendment (exit 2): cr1 `the_recommended_profile_turns_rescue_on_at_0_7` — `expected.balloon_router = BalloonRouterMode::Lenient` added; claim strength unchanged (whole-struct equality).

### RT-7 — spec transcription (doc; on the integration line, fresh-reader before commit)
§16.59 (draft in section 8), back-pointers at every target, §14 item 34, §6 TOML block line,
`spec_supersession.rs` `EXPECTED_PARSED_CLAIMS` 93 → 99 (+1 if §7.2 is a target) **measured at
transcription, not trusted from this number**, `a4d_claim_sites.rs` re-pinned mechanically by
searching each row's own text (the probe already shows `profile.rs:217` moving, section 9).

Simple vs heavy: RT-1+RT-2 one batched call; RT-3 one call (small, but every later task depends on
its contract); RT-4 heavy alone; RT-5 heavy alone; RT-6 own call; RT-7 doc.

---

## 7. Requirements, traced to their source

- R1 default off, every existing result unchanged — brief ("default "off" so every existing profile/fixture is byte-identical"), proposal design 2.
- R2 key values `"off" | "lenient"`, strict not offered — brief; proposal design 2 ("a strict mode is not offered: it failed the aid").
- R3 model entry, Optional, upstream URL at the pinned commit, size/sha — maintainer decision 1 (brief); proposal design 1.
- R4 the rule (tb/tf, 0.5/0.3 score gates, drop iff tf >= 0.5 and tf > tb, absence keeps) — brief "Router rule (fixed, measured; do not redesign)"; WORKSTATE (11).
- R5 model input (RGB, 640x640, /255, no mean/std, `orig_target_sizes` [[W,H]]) — brief; emulation script [V].
- R6 dropped blocks not masked/denoised/inpainted and reported as `skipped_not_balloon` — brief; proposal design 3.
- R7 `recommended` on, `aged-print` off — maintainer decision 2; brief.
- R8 failure classes: model missing with key on = clear startup error naming `--include-optional`; no silent fallback — proposal design 4; per-image vs run-fatal by rule 4 (design §1 item 7).
- R9 the ORT session respects §16.52's MXCSR invariant — §16.52 item 3(b) ("no `ort` call may leave the calling thread's MXCSR changed").
- R10 key off = router never consulted, outputs unchanged — R1 made checkable at the new site.

---

## 8. §16.59 draft (for RT-7; provenance placeholders are deliberately unfilled)

> ## 16.59 Opt-in balloon router: drop detected blocks that a second detector places in free text, before preprocessing (maintainer product decisions given in session, 2026-12-05; [FILL AT TRANSCRIPTION: plan pass as it actually happened — two independent plans, architect and Senior Rust Engineer; whether Fable ruled and on what]; [FILL: implementation commits and the independent reader])
>
> **SUPERSEDES: §2.7; §4.3; §5 item 6; §6; §16.57 item 4; §16.57 item 10** — each target keeps its text and gains one pointer to this entry. §2.7 gains a `RouterAnalytic` record; §4.3's chain gains one optional step between `DetectOutput` and `PreprocessInput`; §5 item 6's "zero boxes on a page → `Skipped { NoTextDetected }`" also covers a page whose detected boxes were all routed out (item 5); §6's "**exactly** upstream's values" gains a third key; §16.57 item 4's "A plain `models download` will then also print two \"skipped (optional)\" lines" becomes three; §16.57 item 10's "literal six-name set" becomes seven. [If the maintainer extends B1: add §7.2.]
>
> **Provenance, stated as it happened.** [FILL with verbatim maintainer quotes for decisions 1-4 — the four are recorded in the brief only as paraphrase; the transcriber must quote the session, not the brief.]
>
> 1. **DECIDED: the key.** `[text_detector] balloon_router`, strict values `"off"` and `"lenient"`, default `"off"`. Any other value fails the config load naming `text_detector.balloon_router`. A strict mode is not offered; source, verbatim: *"a strict mode is not offered: it failed the aid"* (proposal v01, design 2), the aid being WORKSTATE (12)'s *"untouched share <= 10 %: P1 NO (10.6 %, 17/161)"*.
> 2. **DECIDED: the rule (lenient), as measured.** Per block of `PageDataRaw.blocks` (after the §8.3 step 6 filter, its rescue included), `tb` = max over detections of class `text_bubble` with score `>= 0.5` of area(block ∩ detection)/area(block); `tf` = the same over class `text_free` with score `>= 0.3`. The block is dropped iff `tf >= 0.5` and `tf > tb`; no detection, for the block or the page, keeps it. Class `bubble` is not read. Source, verbatim: *"Policy P2 (lenient) drops a block iff tf >= 0.5 and tf > tb (unknowns stay in stream A)"* (WORKSTATE (11)). The 0.3 score for `text_free` was chosen post hoc before the validation run and then fixed (sfx research note: *"The 0.3 score for `text_free` is a post-hoc variant chosen after a first run with 0.5 for both classes"*).
> 3. **DECIDED: model and input.** `ogkalu/comic-text-and-bubble-detector` `detector.onnx` at commit `16e8a622f91fabc6b5b65c96d32d1183f8843546`, 168,481,531 B, sha256 `065744e9…bd195`, licence Apache-2.0 per its model page, registered as `Requirement::Optional` (`balloon-text-router`) with its URL pointing at that upstream commit, not mirrored (maintainer decision 1). Input: the page's base image resized to 640x640 by the cv2-`INTER_LINEAR` twin `resize_bilinear_rgb`, RGB, scaled by 1/255, no mean or std, plus `orig_target_sizes = [[W, H]]` of the base image, so output boxes are in block coordinates. Scope, quoted: every measured page had `scale == 1.0`, so the base image was the decoded page; nothing at `scale < 1` was measured.
> 4. **DECIDED: placement and what is written.** The router runs in `clean` only, at the head of the preprocess step, on the detect checkpoint's blocks; `#raw.json` keeps every detected block and the raw mask is unchanged (the emulation, quoted: *"filter the `blocks` of the cached `#raw.json` (dropped blocks never reach masking/inpainting ...), then re-run with `--skip-text-detection`"*). `--skip-text-detection` re-runs it; a resume at masking or later does not.
> 5. **DECIDED: reporting.** Completed pages carry `RouterAnalytic { blocks_in, skipped_not_balloon: [{rect, tb, tf}] }`, printed by default as `router` and `skipped_not_balloon` rows. A page whose every block is routed out is `Skipped { NoTextDetected }` and exported untouched (the closed `SkipReason` set of §16.12 item 12 is not extended); a WARN names it.
> 6. **DECIDED: failure classes (cookbook rule 4).** Run-fatal at startup, before any page: key on and file absent (message names `panel-ocr models download --include-optional`), digest mismatch, ONNX load failure, input/output names other than `images`, `orig_target_sizes` / `labels`, `boxes`, `scores`, execution-provider registration failure, a build without `onnx`. Per image, `Failed { step: Preprocess }`: an ORT run error, output lengths that disagree, a non-finite value. Not an error: no detections.
> 7. **DECIDED: device.** The session follows `[general] device` through `pc_ort::apply_device_policy`; no denormal flush and no guard (§16.52 item 3(b)'s invariant holds because nothing sets MXCSR). **Not measured on CUDA.**
> 8. **DECIDED: shipped profiles.** The recommended profile (edited in place, the §16.56 precedent) sets `"lenient"` (maintainer decision 2); aged-print and the deprecated profile do not name the key and resolve to `"off"`.
> 9. **Evidence, quoted with its scope, not widened.** WORKSTATE (12), verbatim scope: *"one artist, one tool version, English"*; 49 Pepper&Carrot pages; balloon regions (161): major B0 4 → P2 1, untouched 1.9 %; other regions (39): major B0 15 → P2 3, **untouched 76.9 %** — *"this validates "do not clean non-balloon text", not any SFX removal"*; *"the B0-vs-policy balloon difference is within noise (intervals overlap) and only the "other" difference is clear"*. WORKSTATE (13): readable text left in balloon regions B0 2, P2 4 (median of 3 blind graders). Measured by an emulation that edits cached blocks, not by this code; the Rust/Python decision parity on the same 235 blocks is RT-4's opt-in result [FILL: count]. The maintainer accepts that about 77 % of non-balloon regions stay un-cleaned (decision 3).
> 10. **Frozen tests amended (cookbook exit 2), each keeping its claim's strength:** [list of the eight, section 6 RT-1/RT-2/RT-6, with the measured red before and green after].
> 11. **Mechanics.** [code sites; §14 item 34 `DEVIATION(34)` — upstream has no router stage (owed: confirm against upstream at its pinned commit before writing that sentence); §6 TOML line; back-pointers; `EXPECTED_PARSED_CLAIMS` measured; `a4d_claim_sites.rs` re-pin.]
> 12. **Not decided, not established.** Behaviour at `scale < 1`, on split strips, on manga, printed or aged books, other artists, other languages; the CUDA path; whether `ocr` should route; that 0.5/0.3/0.5 are the best values; SFX removal (Stream B); text that neither detector sees; NOTICE obligations of the Apache-2.0 model and the licence of its training data (a release precondition, as §16.58 item 6 recorded for PaddleOCR).

---

## 9. What I checked, with the real output

1. Emulation script and inputs: `cat scratchpad/rt/route.py` — overlap `ix*iy/a`, `keep = not (tf>=0.5 and tf>tb)` for P2, rects from `#raw.json` `blocks[].rect`, written back to the cache; `run_det_rt.py` — `cv2.resize(im,(640,640),INTER_LINEAR)`, BGR→RGB, `/255.`, input name `images`, `orig_target_sizes [[W,H]]`, keeps `sc >= 0.3`.
2. Scale of the evidence: over the 49 `raw_backup/*#raw.json`: `[((1.0, (1200, 1660)), 45), ((1.0, (1200, 24)), 1), ((1.0, (1200, 401)), 1), ((1.0, (1200, 2144)), 1), ((1.0, (1200, 1165)), 1)]`; all 49 stems present in `dets.json` (49/49/49).
3. Model file: `sha256sum scratchpad/sfx/model/detector.onnx` → `065744e91c0594ad8663aa8b870ce3fb27222942eded5a3cc388ce23421bd195`; `ls -la` → `168481531`. Both match decision 1.
4. Model I/O (onnxruntime 1.32.0 in `g7venv`): inputs `[('images','tensor(float)',['N',3,'H','W']), ('orig_target_sizes','tensor(int64)',['N',2])]`; outputs `labels` int64 `[N,K]`, `boxes` float `[N,K,4]`, `scores` float `[N,K]`; `id2label {0 bubble, 1 text_bubble, 2 text_free}`; `preprocessor_config.json`: `do_normalize: false`, `rescale_factor 1/255`, `resample: 2`.
5. Real run on the repo's recorded page E01P01 (base.png, 1200x1660, scale 1.0): six detections >= 0.3, K = 300; blocks: `(674,1397,740,1438) tb=0.000 tf=1.000 DROP`, `(567,74,663,123) tb=1.000 tf=0.000 keep`, `(607,631,724,703) tb=1.000 tf=0.000 keep`. The drop rests on a `text_free` score of **0.303**.
6. Preprocessing sensitivity on that page: `max |jpg-base| 3` on 0.62 % of values → scores identical to 3 decimals; +1 LSB everywhere → 0.303 → 0.304; `INTER_AREA` instead of `INTER_LINEAR` → 0.303 → **0.287 (decision flips)**.
7. Frozen-test impact, measured on a scratch copy (`git archive HEAD` into `scratchpad/router_plan/probe`, own target dir, since deleted; the repo was not touched: `git status --short` empty after) with only: the registry entry, the config field + `TABLES` entry + default-doc line, and `balloon_router = "lenient"` in the recommended profile. `cargo test --workspace --no-fail-fast` red set: `d1_resolve` 3 (`download_with_the_flag_selects_every_registry_entry`, `the_skipped_set_is_the_two_latin_models_without_the_flag_and_empty_with_it`, `the_required_optional_partition_is_pinned_by_name`; 23 passed 3 failed); `lo7_latin_registry_cli` 3 (`models_path_lists_both_latin_files_at_their_managed_paths`, `a_plain_models_download_names_the_two_latin_files_it_skips`, `models_verify_with_the_flag_reports_both_absent_latin_files_as_not_installed`; 6 passed 3 failed); `cr1` 2 (`the_rescue_key_is_registered_and_ships_as_float_0_0_in_the_default_document` at :69, `the_recommended_profile_turns_rescue_on_at_0_7` at :210; 9 passed 2 failed); `a4d_claim_sites` 1 (`missing claim at crates/pc-config/src/profile.rs:217`, mechanical); `eol_normalisation` 3 and `latin_dict_eol` 1 — **probe artifacts** (`fatal: not a git repository`), not caused by the change. `defaults.rs`, `round_trip.rs`, `lo5`, `x1_args` stayed green. The onnx tier was not run in the probe.
8. Readers: `grep -rln "pc_models::ALL\|pc_models::selected\|pc_models::skipped\|skipped (optional)\|expected_size("` → `pc-cli/src/lib.rs, pc-cli/src/models.rs, pc-cli/tests/lo7_latin_registry_cli.rs, pc-cli/tests/x1_args.rs, pc-models/tests/d1_resolve.rs, pc-models/tests/lo5_latin_registry.rs`. `PipelineCtx {` struct literals: 0; `PipelineCtx::new` in 13 test files + `pc-cli/src/lib.rs`. `confidence_rescue_threshold` (the last key's reader set, as a proxy for `TextDetectorConfig` readers): `profile.rs, validate.rs, cr1, pc-detect lib.rs, cr2, cr3, a4d_claim_sites.rs, xtask recording_config.rs, xtask confidence_rescue_provenance.rs`. `TextDetectorConfig {` constructions outside `profile.rs`: 7, all struct-update syntax. Profile-file readers: only `cr1`, `lo5`; no workflow references `profiles/`.
9. Analytics shown by default: `run_pipeline(..., !args.hide_analytics)` in `run_clean`; `render_analytics` skips non-`Completed` outcomes; no test reads the printout (`grep` for `detect\t` in tests: none).
10. §16.58 item 2 / §7.2 scope sentence read verbatim (quoted in §1 item 5). §16.52 items 1-3 read (once-flag, scoped guard, invariant). Detector guard in use at `pc-detect/src/onnx.rs:752`.
11. Not checked (out of scope or not possible here): the HF URL resolves (no network); upstream PanelCleaner has no comparable stage (no network; owed before `DEVIATION(34)`'s text); the onnx tier with the probe change; how `ort`'s `call_once` treats a `false` flag (I assume it does not clear MXCSR; RT4-4 measures the property that matters).

---

## 10. Risks

1. **Threshold fragility under port differences.** One of the three decisions on the repo's own
   page sits 0.003 above the 0.3 gate; a different resize filter flips it. The Rust f32 bilinear
   was measured within 1 LSB of cv2's fixed point for the detector input (cookbook rule 7: "max Δ 1, 77% of
   pixels identical"; I did not re-measure it for 640x640), and
   +1 LSB moved that score by +0.001, so I expect parity, but RT-4's 235-block opt-in run is the
   only real check and must run before the profile flip ships. [A until measured]
2. **Existing users of the recommended path** get a startup refusal until they fetch the optional
   model (+168 MB). CHANGELOG must say so.
3. **Upstream host risk** (decision 1, accepted): the file lives in a third-party repo at a pinned
   commit; deletion or gating breaks `models download --include-optional` for everyone, Latin
   users included, because the download is all-or-nothing per flag. Worth one sentence in §16.59.
4. **Cost**: serialised through one `Mutex<Session>`; ~0.6-0.8 s/page measured in Python on CPU.
   With the detector also single-session, router time adds to wall time roughly linearly.
5. **Strip pages and `scale < 1`**: implemented, tested synthetically, never measured on real pages.
6. **B1 not extended**: then the session wrapper is CI-untested except through pure functions; the
   W/H order and RGB order are still covered in CI by RT3-13/15.

---

## 11. Where I think the proposal (v01) is wrong or incomplete

1. *"Router off = byte-identical output to the current pipeline on an existing frozen fixture"* —
   cannot detect a pipeline-level leak; the fixtures are detector-level. Replaced by RT5-1/RT5-2.
2. *"listed in the per-page report as `skipped_not_balloon` (so nothing disappears silently)"* —
   false for an all-routed-out page (Skipped carries no analytics) and the summary then says "no
   text detected". Addressed by the WARN; stated in §16.59 item 5.
3. *"Default "off" keeps every existing result byte-identical"* — true for cleaning output, false
   for `models download/path/verify` output and the `--include-optional` size. And it silently
   omits that **eight frozen tests go red** and need recorded amendments.
4. Silent on: coordinate space (all evidence at scale 1), resize filter (measured to matter),
   the `ocr` command, resume semantics, strips, CUDA, ORT/MXCSR interaction, per-image failure.
5. *"Recorded-fixture rule: a recorded detector output used by a test needs the provenance/digest
   entry"* — the plan avoids a new recorded group entirely (literals from a committed producer,
   §16.57 item 5's precedent); if the engineer wants a recorded group, it needs the independent
   human review CLAUDE.md requires for `tests/fixtures/recorded/`.
6. *"P2 meets both"* is a decision aid on one artist; the balloon-side difference is within noise
   by the log's own words. The design does not depend on it, but §16.59 must quote that scope.

---

## 12. Disagreements with the other role's likely position

Stated in advance so they surface rather than get averaged away:

1. **Placement.** If the engineer puts the filter inside `pc_detect::run` (the brief's "same place
   as the §16.56 coverage filter"): I disagree. It needs a second injected resource in a stage
   whose `Ctx = &dyn TextDetector` is frozen, writes routed blocks into `#raw.json` (so toggling the
   key across a `--skip-text-detection` resume silently does nothing), and puts the router inside
   the code path that produces recorded fixtures. Grounds: §1 item 1, §2.5, §4.
2. **Writing routed blocks into `#raw.json` "to match the emulation exactly".** The downstream
   effect is identical either way (the emulation's raw mask was the unfiltered one); only cache
   semantics differ, and keeping `#raw.json` = detector output is the safer one.
3. **B1 covers new toy graphs.** It does not, by its own text; this needs the maintainer.
4. **A `_v02` recommended profile.** I prefer in place (§16.56 precedent); open to the maintainer.
5. **CUDA refused like Latin.** I prefer honouring the device with an unmeasured label; low stakes,
   maintainer's call if we disagree.
6. **Fail-open on a router inference error.** I hold per-image `Failed`.
7. **Comparing scores in `f64`.** Equivalent at 0.3 and 0.5 (checked), but I want the boundary
   tests anyway because a later threshold change would not be.
8. **A tolerance-based detection-equality gate for the real model.** I hold that decisions are
   the gate and scores are diagnostics (rule 7; a 0.003 margin leaves no defensible tolerance).
