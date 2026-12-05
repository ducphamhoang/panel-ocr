<!-- TEMPORARY, delete when consumed (when §16.59 and the router implementation have landed). Continuation scaffolding copied 2026-12-05 from the session scratchpad so a restart does not lose it; not normative. -->
# Balloon router: Senior Rust Engineer plan (joint-plan half, written independently of the architect)

Brief: `router_plan/BRIEF_plan.md`. Repo HEAD `de2d5d7` (branch `claude/zealous-keller-zg8la1`), observed
clean. PLAN ONLY: nothing under `/home/user/panel-ocr` was created or edited. Every probe ran in a
throw-away `git archive HEAD` copy at `router_plan/eng_probe/` with its own target dir
(`router_plan/eng_probe_target/`).

**Shared-directory incident, reported, not resolved by me.** My first probe copy was `router_plan/probe/`. At
07:57 its `crates/pc-config/src/profile.rs` was rewritten by another process (an enum `BalloonRouterMode`
appended at the end of the file, which I did not write). The architect, working in the same `router_plan/`
directory, is the likely writer. I did not read the architect's files (`_s.txt`, the plan). I moved every
measurement below to `router_plan/eng_probe/`, which only I wrote, and re-ran everything I report there. Two
results from the shared copy are still used, because they ran before 07:57 with my edits only (the log
`router_plan/probe_ws.log`, 07:51-07:54: the registry and config probe, results M5 below). The Orchestrator
should give each role its own scratch subdirectory next time.

Tags: **[measured]** = I ran it and quote the output; **[read]** = established by reading the named
file/line; **[proposed]** = my design decision, open for the joint plan.

---

## 0. Measured facts this plan rests on (new, not in the proposal)

| # | Fact | How |
|---|---|---|
| M1 | The real model's I/O: inputs `images` f32 `[N,3,H,W]` (H, W **symbolic**), `orig_target_sizes` i64 `[N,2]`; outputs `labels` i64 `[N,Q]`, `boxes` f32 `[N,Q,4]`, `scores` f32 `[N,Q]`; Q = 300 at run time. | **[measured]** onnxruntime 1.32.0 (Python, `g7venv`) on the local copy `scratchpad/sfx/model/detector.onnx`, whose sha256 I re-hashed: `065744e9...bd195` (= decision 1). No download. |
| M2 | Model is ONNX IR 8, **opset 18**, producer pytorch 2.8.0; 47 op types, including `GridSample`, `TopK`, `LayerNormalization`, `CumSum`. | **[measured]** `measure/opset.py` (top-level protobuf walk). The repo bundles ONNX Runtime **1.24.2** (§16.52 item 1); the validation used 1.32.0. Loading in 1.24.2 is **unverified** -- BR-7 is the first check. |
| M3 | Swapping the emulation's `cv2.resize(INTER_LINEAR)` for a numpy re-implementation of this repo's `pc_detect::onnx::resize_bilinear_rgb` (half-pixel, f32, round-half-up) changes **no** P2 decision on the 49 validation pages: 235 blocks, 43 dropped either way, **0 flips**; pixels differ by at most 1 (5,451,382 channel values differ). | **[measured]** `measure/resize_parity.py`. So the Rust router can reuse the existing resizer; bit-parity with cv2 is not needed for the measured decisions. |
| M4 | All 49 validation pages ran at **scale 1.0** (`#raw.json` `scale` = 1.0 on 49/49). The emulation ran the router on the ORIGINAL page with `[[W,H]]` of the original and compared with `#raw.json` blocks, which live in BASE-image coordinates; the two frames coincided only because scale was 1. | **[measured]** `rt/raw_backup/*#raw.json`; **[read]** `rt/run_det_rt.py`, `rt/route.py`. Consequence: the measurement cannot have caught a frame bug; BR-3 pins the frame on a scale-0.5 page. |
| M5 | Adding a 7th registry entry and a 7th `[text_detector]` key turns these frozen tests red, and no others in the default tier: `cr1::the_rescue_key_is_registered_and_ships_as_float_0_0_in_the_default_document` (`keys.len() == 6`), `cr1::the_recommended_profile_turns_rescue_on_at_0_7` (only if `_v01` is edited in place), `d1_resolve` x3, `lo7_latin_registry_cli` x3, `a4d_claim_sites` (line re-pin). | **[measured]** `probe_ws.log` (shared copy, before 07:57) and again in `eng_probe` (see section 9). `eol_normalisation` x3 and `latin_dict_eol` x1 also fail in both copies, because a `git archive` copy has no `.git` (`fatal: not a git repository`); they are artefacts of the probe, not of the change. |
| M6 | On the committed recorded page (`tests/fixtures/recorded/detector/ja_..._E01P01`, base 1200x1660, scale 1.0), the real router routes the 3 recorded blocks as: (674,1397,740,1438) DROP (tb 0.000, tf 1.000); (567,74,663,123) KEEP (tb 1.000); (607,631,724,703) KEEP (tb 1.000). | **[measured]** `measure/real_page.py`, onnxruntime 1.32.0, Rust-style resize. Maximal margins. Used as BR-7's expected values. |

---

## 1. Design (the smallest that fits the fixed rule)

### 1.1 Where the router runs -- and why NOT inside `pc_detect::run`

**[proposed, argued]** In `pc_pipeline::single::run_stages`, in the fresh-detection branch, **after
`DetectStage::run` returns and before `#raw.json` is written**, on `output.page.blocks` (the blocks that
survived the §8.3 step 6 coverage filter and the §16.56 rescue).

Reasons, each checkable:

1. **It is what was measured.** The emulation edited the cached `#raw.json` blocks and re-ran with
   `--skip-text-detection` (WORKSTATE (11)). So the raw mask was computed from **all** detector blocks, and the
   router saw the post-filter survivors. Inside `pc_detect::run` *before* refinement (e.g. a wrapping
   `TextDetector` that filters `RawDetection.blocks`) would change the Annotation-mode raw mask, because
   `refine_mask`/`refine_undetected_mask` take the detector block list (`crates/pc-detect/src/lib.rs:118-127`)
   -- an unmeasured variant. Inside `run` *at* the filter (line 145) is equivalent in outcome but needs a second
   model handle in `DetectInput` or in the frozen `Stage::Ctx = &dyn TextDetector`.
2. **Zero frozen pc-detect tests move.** `pc_detect::run`, `DetectInput`, `DetectOutput`, `DetectAnalytic` and
   `PageDataRaw` are untouched, so `d7_run`'s committed-fixture equality, `a4_*`, `a5_*`, `cr2`, `perf2_*`
   cannot move by construction.
3. **Resume consistency.** Writing the routed blocks into `#raw.json` means `--skip-text-detection` resumes
   load the routed page and need no router (BR-3 pins this), exactly as the emulation's second run did.
4. **Frame.** The router is fed `output.page.base_image` (the image the blocks' coordinates refer to) with
   `orig_target_sizes = [[base_w, base_h]]`, so boxes and blocks share one frame at every scale (M4).

Cost of this placement, stated: `blocks_kept` in `DetectAnalytic` stays the pre-router count (it is the
detect stage's analytic); the router gets its own analytic (1.4).

### 1.2 Types and functions (signatures Codex implements against)

`pc-config` (`crates/pc-config/src/profile.rs`):
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BalloonRouter { #[default] Off, Lenient }          // TOML: "off" | "lenient"
// TextDetectorConfig gains `pub balloon_router: BalloonRouter` (last field, default Off);
// Profile::TABLES [text_detector] gains "balloon_router" right after "confidence_rescue_threshold";
// default_profile.toml gains `balloon_router = "off"` on the line after the rescue key.
// lib.rs re-exports BalloonRouter. No validate.rs rule: serde's enum parse is the validation
// (same as `ocr_engine`), and the load error must name `text_detector.balloon_router`.
```
`pc-detect` new module `router` (default tier, no `ort`):
```rust
pub const ROUTER_INPUT_SIZE: u32 = 640;
pub const TEXT_BUBBLE_MIN_SCORE: f32 = 0.5;   // compared in f32, inclusive
pub const TEXT_FREE_MIN_SCORE: f32 = 0.3;     // compared in f32, inclusive
pub const ROUTER_MIN_OVERLAP: f64 = 0.5;      // tf >= 0.5, inclusive
pub enum BalloonClass { Bubble, TextBubble, TextFree }               // labels 0, 1, 2
pub struct BalloonDetection { pub class: BalloonClass, pub x1: f32, pub y1: f32, pub x2: f32, pub y2: f32, pub score: f32 }
pub struct RoutedBlocks { pub kept: Vec<DetectedBlock>, pub skipped_not_balloon: Vec<DetectedBlock> }
pub struct RouterInput { pub images: Vec<f32>, pub orig_target_size: [i64; 2] }
pub trait BalloonDetector: Send + Sync {
    fn detect_balloons(&self, image: &RgbImage) -> Result<Vec<BalloonDetection>, StageError>;
}
pub fn overlap_fraction(block: Rect, det: &BalloonDetection) -> f64;      // area(∩)/area(block), 0 if area 0, f64
pub fn route_blocks(blocks: Vec<DetectedBlock>, detections: &[BalloonDetection]) -> RoutedBlocks;
pub fn router_input(image: &RgbImage) -> RouterInput;   // resize_bilinear_rgb(640,640) + to_nchw; [W,H]
pub fn decode_router_outputs(labels: &[i64], boxes: &[f32], scores: &[f32]) -> Result<Vec<BalloonDetection>, StageError>;
#[cfg(any(test, feature = "testkit"))]
pub struct MockBalloonDetector;  // new(Vec<BalloonDetection>), failing(), calls(), seen_sizes()
```
`pc-detect` new module `router_onnx` (`#[cfg(feature = "onnx")]`): `OnnxBalloonDetector::from_path_with_policy(&Path, &DevicePolicy) -> Result<Self, StageError>`; `Mutex<Session>` (ort rc.12 `run(&mut self)`, the pc-ocr Latin pattern and poison recovery); construction checks input names `["images", "orig_target_sizes"]` and output names `["labels", "boxes", "scores"]`, every refusal `StageError::Model` naming the file; `detect_balloons` = `router_input` + run + `decode_router_outputs`, errors `StageError::Inference`.

`pc-core` (`analytics.rs`, re-exported): `pub struct RouterAnalytic { pub path: PathBuf, pub blocks_routed: usize, pub skipped_not_balloon: Vec<Rect> }` -- rects in ORIGINAL-image coordinates, `rect.scale(1.0 / page.scale)`, the `RemovedBox` convention (§2.7, §9.3 step 7; `pc_preprocess::scale_to_original` already guards a non-finite scale -- reuse its logic, do not add a `pc-preprocess` edge to `pc-pipeline`'s router code if one does not exist; `pc-pipeline` already depends on every stage, so calling it is allowed).

`pc-pipeline`: `PipelineCtx.router: Option<&'a dyn BalloonDetector>` + `with_router`; `ImageAnalytics.router: Option<RouterAnalytic>`; `merge_analytics` sums `blocks_routed`, concatenates `skipped_not_balloon`, rewrites `path` (BR-3 strip test).

`pc-models`: `pub const BALLOON_TEXT_ROUTER: ModelSpec` (name `balloon-text-router`, file_name `comic-text-and-bubble-detector.onnx`, URL = upstream commit, sha256 per decision 1, `Requirement::Optional`), appended to `ALL`.

`pc-cli`: `expected_size` arm `"comic-text-and-bubble-detector.onnx" => Some(168_481_531)`; a router builder called by `run_clean` only (D-R2), right after `check_clean_ocr_engine`, eager (D-R3), order: key off -> `None` (nothing resolved); `--skip-text-detection` -> `None`; device policy resolve; file presence (refusal names the key, `balloon-text-router` and `panel-ocr models download --include-optional`); sha256 (refusal names the pinned digest); no-`onnx` build refusal; session construction. Every refusal exits 1 before any page.

`xtask`: `recording_config::profile_non_default` gains the `text_detector.balloon_router` arm (rule 14 reader).

### 1.3 Pipeline behaviour (`run_stages`, fresh-detection branch)

```
routing = profile.text_detector.balloon_router == Lenient && !options.performing_ocr   (D-R2)
if routing && ctx.router.is_none()  -> Err((Detect, RunFatal(InvalidInput("balloon_router is on but no router was injected"))))
                                        -- checked BEFORE detection, whatever the page holds
output = DetectStage::run(...)
if routing:
    n = output.page.blocks.len()
    if n > 0:                                  (no inference on an empty page)
        base = output.page.base_image.load()?.to_rgb8()        -- Stage error at Detect on failure
        dets = router.detect_balloons(&base)                   -- Stage (per-image) error at Detect
        routed = route_blocks(take(blocks), &dets); blocks = routed.kept
    analytics.router = Some(RouterAnalytic { path, blocks_routed: n, skipped_not_balloon: <original coords> })
write #raw.json (routed)  ->  preprocess ...
```
A page whose every block is routed away ends as the existing `Skipped { NoTextDetected }` and is exported
untouched (§5.6), D-R5.

### 1.4 Failure classes (cookbook rule 4: declared by cause, not by signature)

| Failure | Class | Why |
|---|---|---|
| key on, model file missing / wrong digest / no-`onnx` build / bad device / session or I/O-name refusal | run-fatal, exit 1 at `clean` startup, before any page | independent of every image |
| key on, no router injected into `PipelineCtx` (library callers) | `PipelineError::RunFatal` at `Step::Detect` | independent of the image; checked before detection so it cannot depend on page content |
| router inference error / undecodable output (unknown label, length mismatch, non-finite) | per-image `PipelineError::Stage` -> `ImageOutcome::Failed { step: Detect }` | depends on the image; never a silent keep-all (that would switch the router off without telling) |
| router finds nothing for a block or a page | not a failure: keep | the fixed rule, "never drop on absence" |

---

## 2. Decisions this plan takes (each open for the joint plan)

- **D-R1 -- the recommended profile with the router is a NEW file `profiles/20261205_panel-ocr_profile_recommended-tight-fill-small-text-balloon-router_v02.toml`; `_v01` stays byte-identical.** §16.56 edited the `_v01` files in place, with the reason "README links and users' saved paths stay valid". That reason inverts here: a user whose scripts pass the `_v01` path would, after upgrading, get **exit 1** on the next `clean` ("needs the optional model ... run `panel-ocr models download --include-optional`") and, once they download it, **silently stop cleaning about 77 % of non-balloon text** -- behaviour they never opted into (§14 item 7, quoted in §16.58 item 3: "an opt-in setting must not silently behave differently"). The rescue in §16.56 needed no new download and was a small, measured change in detection; this is neither. A new file also follows the naming rule (YYYYMMDD_..._vNN) and leaves `cr1::the_recommended_profile_turns_rescue_on_at_0_7` and `lo5::every_shipped_profile_omits_the_key...` green and unedited (measured, section 9). Cost: README and CHANGELOG point to `_v02`; `_v01` keeps working, unrouted. **Alternative if the joint plan prefers in-place:** edit `_v01`, amend `cr1::the_recommended_profile_turns_rescue_on_at_0_7` under exit 2 (add `expected.balloon_router = Lenient`), and change the three `V01`/`V02` tests in BR-1 accordingly.
- **D-R2 -- the router applies to `clean` only; the `ocr` command neither routes nor needs the model.** The maintainer's goal (WORKSTATE (13), proposal "Goal in one line") is about cleaning; `ocr` reports text and has its own engine story (§16.58 item 3). Not routing in `ocr` means a profile shared by both commands behaves as before under `ocr`. This is a decision, not a reading of the spec -- **escalate if the architect disagrees**; BR-3's `the_ocr_path_neither_routes_nor_requires_a_router` is the only test that depends on it.
- **D-R3 -- eager construction at `clean` startup**, not the detector's lazy `OnceLock` latch (DEVIATION(16)). The proposal requires "a clear error" when the model is missing; a lazy router would raise it at the first page **with blocks**, so `--detector mock` (no blocks) or an all-blank batch would succeed silently with a broken setup, and the refusal could come after earlier pages were exported. Eager matches the OCR factory (§16.52 item 2: "construct the OCR encoder/decoder session eagerly"). Skipped when `--skip-text-detection` is given (the routed `#raw.json` is reused).
- **D-R4 -- registry `file_name` is `comic-text-and-bubble-detector.onnx`, not upstream's `detector.onnx`.** The managed cache is one flat directory keyed by `file_name` (`pc_models::resolve`, `crates/pc-models/src/lib.rs:354`); the URL keeps upstream's file. `d1_resolve::all_lists_every_model_the_cli_can_manage` only checks uniqueness, so it would not stop a future `detector.onnx` clash.
- **D-R5 -- no new `SkipReason`.** A page with every block routed away is `NoTextDetected` and exported untouched. Known reporting gap, stated in the spec: `ImageOutcome::Skipped` carries no analytics, so that page's `skipped_not_balloon` boxes are not printed. A `tracing::warn!` naming the page and the count closes it at default verbosity (`-q` aside); **not drafted as a frozen test** (it needs a capture subscriber in its own binary, `colored_images_warn.rs` pattern) -- left to the joint plan whether it is worth one.
- **D-R6 -- report lines.** `render_analytics` (shown unless `--hide-analytics`) prints `router\t<path>\t<blocks_routed>\t<skipped>` and one `skipped_not_balloon\t<path>\t<x1>\t<y1>\t<x2>\t<y2>` per box. Not frozen by a test here (the existing `detect\t` line has none either); propose one in BR-5 if the architect wants the format pinned.
- **D-R7 -- the router session never calls `with_flush_to_zero()`** (section 6).

---

## 3. Tasks

Simple/heavy follows CLAUDE.md: related simple tasks may share one Codex call; heavy ones get their own.

| Task | Scope (crate / file / type) | Deliberately NOT touched | Class |
|---|---|---|---|
| **BR-0** exit-2 amendments of frozen tests (only after §16.59's joint ruling) | `pc-config/tests/cr1_...rs` (1 literal), `pc-models/tests/d1_resolve.rs` (3 tests), `pc-cli/tests/lo7_latin_registry_cli.rs` (3 tests), `pc-testkit/tests/a4d_claim_sites.rs` (mechanical re-pin), `pc-testkit/tests/spec_supersession.rs` (`EXPECTED_PARSED_CLAIMS` + rows) | every other frozen test | simple (batch with BR-1, BR-4) |
| **BR-1** config key | `pc-config`: `profile.rs` (`BalloonRouter`, field, `TABLES`), `lib.rs`, `default_profile.toml`; `profiles/..._v02.toml` (new); README/CHANGELOG | `validate.rs`; `_v01`, aged-print, small-text profiles (byte-identical) | simple |
| **BR-2** pure router | `pc-detect/src/router.rs` (new), `lib.rs` (`pub mod router`) | `pc_detect::run`, `onnx.rs` (reused, unchanged) | simple |
| **BR-3** pipeline wiring | `pc-core/src/analytics.rs` + `lib.rs` (`RouterAnalytic`); `pc-pipeline/src/{ctx,outcome,single}.rs` | `DetectInput`, `DetectOutput`, `PageDataRaw`, `SkipReason`, `Step`, `DetectAnalytic` | **heavy** |
| **BR-4** registry entry | `pc-models/src/lib.rs` (`BALLOON_TEXT_ROUTER`, `ALL`) | other entries | simple |
| **BR-5** CLI | `pc-cli/src/lib.rs` (`run_clean`), new `pc-cli/src/router.rs`, `models.rs` (`expected_size`), `render_analytics` | `run_ocr` (D-R2), `detector.rs` | **heavy** (needs BR-3, BR-4, BR-6) |
| **BR-6** ONNX session + toy graphs | `pc-detect/src/router_onnx.rs` (onnx feature); `tests/oracle/br6_onnx_writer.py` + `tests/data/br6/*.onnx` | `pc_detect::onnx::build_session` (the detector's; its flush must not leak in) | **heavy** |
| **BR-7** opt-in real-weights test | `pc-detect/tests/br7_router_real.rs` (`#[ignore]`) | CI | simple (after BR-6) |
| **BR-8** recorder provenance | `xtask/src/recording_config.rs` (`profile_non_default` arm) | `RECORDING_MASK_REFINE_MODE`, every committed fixture | simple |
| **BR-9** spec + docs | `docs/PIPELINE_SPEC_V1.md` §16.59 + back-pointers + §14 item 34; `DEVIATION(34)` comment in `pc-pipeline/src/single.rs` at the routing site | §16.56 text | spec (fresh-reader) |

Order: BR-9's ruling text is agreed first (it is what licenses BR-0). Then BR-0+BR-1+BR-2+BR-4+BR-8 (one batched call),
BR-3, BR-6, BR-5, BR-7 (maintainer-local run), then BR-9's transcription with the fresh reader.

---

## 4. The tests to write first (actual code in `router_plan/drafts/`)

All drafts are files in `router_plan/drafts/`, intended paths in the repo given per file. Each draft except
`br6_router_onnx.rs` and `br7_router_real.rs` was **compiled and run** against a throw-away reference
implementation in `eng_probe` (section 9), green there, and then **broken on purpose** to show it can fail.
The reference implementation is mine; to keep it from sharing my misreadings with the tests, the 23 routing
cases were also run through the emulation's **own** `ov` and P2 code copied from `rt/route.py`
(`measure/oracle_cases.py`): **23 cases, 0 disagreements** [measured].

### BR-1 `crates/pc-config/tests/br1_balloon_router_config.rs` (10 tests; draft `drafts/br1_balloon_router_config.rs`)

| Test | Requirement | Mutation that turned it red [measured] |
|---|---|---|
| `balloon_router_defaults_to_off` | R1 default off | default `Lenient` (B4: 4 tests red) |
| `the_router_key_is_registered_after_the_rescue_key_and_ships_as_the_string_off` | R1 + §6 registry | registry order swapped (B6) |
| `a_profile_without_the_key_resolves_to_off_without_warnings` | R1 key-absent | default `Lenient` (B4) |
| `off_and_lenient_load_as_their_variants` | R2 | (by construction: a missing variant fails the load) |
| `every_other_router_value_fails_the_load_naming_the_key` | R2, "strict" not offered | `#[serde(alias = "strict")]` (B5) |
| `lenient_round_trips_through_set_profile_and_saves_the_snake_case_string` | R2 round trip | (not mutated; mirrors `cr1`/`lo5` round-trip tests) |
| `the_profiles_directory_holds_exactly_the_four_shipped_files` | rule 13 bidirectional | an extra `profiles/extra.toml` (B7) |
| `the_v02_recommended_profile_turns_the_router_on` | R9 decision 2 | `_v02` set to "off" (B1) |
| `the_v02_recommended_profile_differs_from_v01_only_in_the_router_key` | R9 | `_v02` `box_min_size` 100 -> 101 (B2) |
| `the_three_pre_existing_profiles_do_not_name_the_key_and_resolve_to_off` | R1, "aged-print stays off" | aged-print names the key (B3) |

### BR-2 `crates/pc-detect/tests/br2_router_policy.rs` (20 tests; draft `drafts/br2_router_policy.rs`)

Requirement map: R3 overlap measure, R4 lenient rule, R5 never drop on absence, R6 order/identity, R7 model
input, R8 output decoding. Mutations run against the reference [measured], each "red" list is the exact set:

| Mutation | Red tests |
|---|---|
| M1 `tf > tb` -> `tf >= tb` | `equal_text_free_and_text_bubble_overlap_keeps_the_block`, `text_bubble_counts_from_score_0_5_inclusive` |
| M2 `tf >= 0.5` -> `tf > 0.5` | `text_free_overlap_of_exactly_half_drops_and_below_half_keeps` |
| M3 text_free score cut 0.3 -> 0.5 | `text_free_counts_from_score_0_3_inclusive` |
| M4 `bubble` counted into tb | `bubble_class_detections_never_count_as_balloon_text` |
| M5 overlaps summed, not maxed | `overlaps_are_maxed_over_detections_not_summed` |
| M6 denominator = detection area | 7 tests incl. `coverage_is_measured_against_the_block_not_the_detection` |
| M7a/b/c x clamp, y clamp, both removed | `a_disjoint_detection_overlaps_zero_on_either_axis` (+ `a_block_with_no_detection_touching_it_is_kept` for both) |
| M8 `[H,W]` | `router_input_reports_width_then_height` |
| M9 `tf > tb` removed | 3 tests |
| M10 text_bubble cut 0.5 -> 0.3; M17 `> 0.5` | `text_bubble_counts_from_score_0_5_inclusive` |
| M11 never drop | 8 tests |
| M12 empty block = fully covered; M18 zero-area guard removed | `a_zero_area_block_has_zero_overlap_and_is_kept` |
| M13 no finite check; M16 unknown label decoded | `decode_refuses_output_the_pinned_model_cannot_produce` |
| M14 text_free `> 0.3` | `text_free_counts_from_score_0_3_inclusive` |
| M15 ImageNet mean/std | `router_input_is_a_stretched_640_square_planar_rgb_tensor_over_255` |

Two corrections the execution forced on my own first draft (cookbook rule 6): (1) my disjoint-detection test
used only a diagonal detection, which stays green when only ONE axis clamp is removed (M7 first run: 20
passed); it now also checks an axis-aligned disjoint detection on each axis. (2) My comment claimed removing the
zero-area guard could not turn the zero-area test red; it does (0/0 = NaN fails `assert_eq!(.., 0.0)`), only the
routing half would stay green. Both fixed in the draft.

Honest limits: the 0.3 boundary test cannot distinguish an f32 from an f64 comparison, because 0.3_f32 rounds
UP from 0.3 and so both domains agree on every f32 score (stated in the test). `off_and_lenient...` and the
round-trip test were not mutation-probed.

### BR-3 `crates/pc-pipeline/tests/br3_router_wiring.rs` (12 tests; draft `drafts/br3_router_wiring.rs`)

| Test | Requirement | Mutation [measured] |
|---|---|---|
| `with_the_router_off_an_injected_router_is_never_called` | R1/R11 off = untouched | key ignored (P1) |
| `with_the_router_lenient_the_text_free_block_is_not_checkpointed` | R6/R12 | routing result discarded (P2, 5 red) |
| `the_skipped_block_never_reaches_preprocessing` | R12 not masked/denoised/inpainted (observed in `#clean.json`) | P2 |
| `a_skipped_block_is_reported_in_original_coordinates_and_the_router_sees_the_base_image` | R13, frame (M4) | router fed the original image (P3); report in base coords (P4) |
| `a_router_that_detects_nothing_keeps_every_block` | R5 | P2 |
| `a_page_with_no_surviving_block_does_not_call_the_router` | R10 | always call (P6) |
| `a_page_whose_every_block_is_skipped_is_a_no_text_skip` | R12 + D-R5 | (pins existing §5.6 behaviour on a routed page; not mutated) |
| `a_router_inference_failure_fails_the_image_at_detect` | R14 per-image | RunFatal (P7); swallowed (P8) |
| `the_router_on_without_an_injected_router_is_run_fatal_whatever_the_page` | R14 run-fatal | check only with blocks (P9); downgraded to Stage (P11) |
| `a_resumed_run_reuses_the_routed_checkpoint_without_a_router` | R11 resume | router required on resume (P10) |
| `a_split_strip_reports_one_merged_router_analytic` | R13 + rule 14 (`merge_analytics`) | red before the merge arm existed; last-segment-only merge |
| `the_ocr_path_neither_routes_nor_requires_a_router` | R15 = D-R2 | routing applied under `performing_ocr` |

Not measured: "checkpoint written before routing" -- my attempted mutation was a no-op (I report it as not
run). By construction `with_the_router_lenient...` reads `#raw.json` and would see `[A, B]`.

### BR-4 `crates/pc-models/tests/br4_router_registry.rs` (3 tests; draft `drafts/br4_router_registry.rs`)

`the_router_entry_points_at_the_upstream_commit_not_a_mirror` (decision 1, full URL literal),
`the_router_entry_pins_the_digest_the_name_and_a_distinct_cache_file` (D-R4),
`the_router_is_optional_and_a_plain_download_set_is_unchanged` (§16.38 item 19). Green on the probe; red on any
literal typo (by construction, literal equality).

### BR-5 `crates/pc-cli/tests/br5_router_cli.rs` (4 tests; draft `drafts/br5_router_cli.rs`)

| Test | Requirement | Mutation [measured on a throw-away `run_clean` check] |
|---|---|---|
| `expected_size_is_the_router_file_byte_count` | R16 | (literal) |
| `clean_with_the_router_on_and_no_router_file_refuses_naming_the_optional_download` | R17 | no check (C1); vague message (C4) |
| `clean_with_the_router_on_and_a_wrong_router_file_refuses_naming_the_pinned_digest` | R17 | digest not checked (C2) |
| `clean_with_the_router_off_never_reads_the_router_file` | R18 key off = no read | file checked regardless of key (C3) |

Hermetic, default tier, `--detector mock`, 0.01 s for the four on the probe.

### BR-6 `crates/pc-detect/tests/br6_router_onnx.rs` (3 tests; draft `drafts/br6_router_onnx.rs`) -- NOT run

Needs the toy graphs, which do not exist yet (the writer is part of BR-6). The toy `router_ok.onnx` turns the
session's own arithmetic into evidence: `boxes = [0,0,sizes[0],sizes[1]]` exposes the W/H order through a
real session, `scores[0] = ReduceMean(images)` exposes the normalisation (0.4 for a uniform (51,102,153) page;
ImageNet mean/std would give about 0.29/0.66/1.83 per plane), `labels = [[2,1]]` exposes the label map; two
bad-name graphs pin the construction refusals. **CI status depends on a maintainer ruling** (O-1).

### BR-7 `crates/pc-detect/tests/br7_router_real.rs` (1 test, `#[ignore]`; draft `drafts/br7_router_real.rs`) -- NOT run in Rust

Expected values are M6 (independent runtime, maximal margins). Also the first load of the model under the
repo's ONNX Runtime 1.24.2 (M2). Literals are model output accepted as truth: give them the recorded-fixture
review (independent reader of the derivation) before freezing.

### BR-8 `xtask/tests/br8_router_provenance.rs` (2 tests; draft `drafts/br8_router_provenance.rs`)

`profile_non_default_reports_a_lenient_router` was red without the arm and green with it [measured];
`the_recording_config_keeps_the_router_off` is a control and is green either way (it cannot fail on the
missing arm; it fails only if recordings turn the router on).

### BR-0 amendments (exit 2), exactly as applied and run in `eng_probe` [measured green]

- `cr1::the_rescue_key_is_registered_and_ships_as_float_0_0_in_the_default_document`: `keys.len()` 6 -> 7, comment
  "five pre-existing keys, this one, and `balloon_router` (§16.59)". Same property, same strength.
- `d1_resolve`: `the_required_optional_partition_is_pinned_by_name` -> Optional set gains `"balloon-text-router"`,
  `ALL.len() == 7`, + `assert_eq!(BALLOON_TEXT_ROUTER.requirement, Requirement::Optional)`;
  `download_with_the_flag_selects_every_registry_entry` -> seven-name literal set, `len() == 7`;
  `the_skipped_set_is_the_two_latin_models_without_the_flag_and_empty_with_it` **renamed**
  `the_skipped_set_is_the_optional_models_without_the_flag_and_empty_with_it` (old name becomes false), three-name set.
- `lo7_latin_registry_cli`: new const `ROUTER_NAME`; `models_path_lists_both_latin_files_at_their_managed_paths` and
  `models_verify_with_the_flag_reports_both_absent_latin_files_as_not_installed` keep their names (still true),
  expected name sets gain `ROUTER_NAME`; `a_plain_models_download_names_the_two_latin_files_it_skips` **renamed**
  `a_plain_models_download_names_the_three_optional_files_it_skips`, lines = `[notice(ROUTER), notice(DETECTOR), notice(RECOGNIZER)]` (sorted).
- Forcedness, cookbook rule 8: §16.38 item 19(a) keeps `ALL` complete, so no design avoids the registry edits
  (the §16.57 item 10 argument, verbatim in kind). The `cr1` count is forced by placing the key in
  `[text_detector]`; a new table would avoid it (see section 11) -- that is a design choice the joint plan
  must make explicitly, not a typo.
- Stale comment, not an assertion: `pc-models/tests/lo5_latin_registry.rs:4` says "`ALL.len() == 6`"; leave it
  (frozen header) and note it in §16.59.

---

## 5. Byte-identical when the key is off

The off path executes no router code: `routing` is false, `ctx.router` is never read, `#raw.json` is written
from the unmodified `output.page`, `analytics.router` stays `None`, the CLI builds nothing. The frozen tests
that prove the existing guarantees and that stay green with the change [measured in `eng_probe`, see section
9]: `crates/pc-detect/tests/d7_run.rs` (committed-fixture equality), `a4_run_annotation.rs`,
`a5_annotation_determinism.rs`, `cr2_confidence_rescue_filter.rs`, `crates/pc-pipeline/tests/cr3_...`,
`g1_chain.rs`, `l6_inpaint_pipeline.rs`, `crates/pc-config/tests/defaults.rs`
(`default_toml_equals_default_profile`, `table_registry_matches_default_document`), `cr1` (aged-print and
recommended-v01 equality), `lo5`, `xtask/tests/confidence_rescue_provenance.rs`, `recording_mode_pin.rs`,
`crates/pc-testkit/tests/golden.rs`. New, aimed at the off path: BR-1 `balloon_router_defaults_to_off`,
`the_three_pre_existing_profiles_...`; BR-3 `with_the_router_off_an_injected_router_is_never_called`; BR-5
`clean_with_the_router_off_never_reads_the_router_file`; BR-8 `the_recording_config_keeps_the_router_off`.

Profile files and digests: no gate pins profile file BYTES (grep: only `cr1` and `lo5` read `profiles/`, both
through `ProfileDocument`). With D-R1 the three existing files are untouched, so their tests cannot move;
`_v02` is gated by BR-1 (including the bidirectional directory test that `cr1`/`lo5` lack). Recorded fixtures:
untouched; recorders pin the router off (BR-8).

---

## 6. ONNX session, device, denormals

- **Builder:** Level3, intra/inter threads 0, `pc_ort::apply_device_policy(builder, &policy)`, then
  `commit_from_file`. **No `with_flush_to_zero()`** (D-R7). §16.52 item 1: the flag reaches the CALLING thread
  only through ORT's process-wide `call_once`, consumed by whichever session initialises first. A flushing
  router session built eagerly on the main thread (D-R3) would set FTZ/DAZ on the main thread and leak it to
  every pure-Rust stage that runs there -- the hazard §16.32 item 1 quotes. A non-flushing session leaves the
  main thread in default float state; the detector is unaffected either way because its worker uses the RAII
  `DenormalFlushGuard` (§16.52 item 3), which does not depend on the once-flag. Same choice as pc-ocr's Latin
  engine ("no denormal flush"). Whether the router itself is slow on denormals is **unmeasured** (D4 of §16.52
  is the precedent for measuring before adding a guard).
- **Device:** `pc_core::device::resolve(profile.general.device, DeviceSupport::compiled())`, the same policy
  every stage uses; `cuda` registers the CUDA EP through `pc_ort` with `.error_on_failure()`. **CUDA is
  unmeasured for this model** (GridSample, TopK under CUDA EP may fall back per node); say so in §16.59.
- **Concurrency:** one `Mutex<Session>` shared by rayon workers; routing serialises pages through it. At the
  proposal's 0.6-0.8 s per page this is a real batch cost on multi-core CPUs; unmeasured in-pipeline.
- **CI without the 168 MB model:** BR-2/BR-3/BR-5 need no ONNX at all (pure functions, `MockBalloonDetector`,
  refusals ordered before any ORT use). BR-6's toy graphs exercise the real session code; their CI permission
  is O-1. BR-7 is `#[ignore]`.

---

## 7. §16.59 draft (for the transcriber; the fresh reader checks it)

> ## 16.59 Opt-in balloon router before masking: model, key, rule, profiles, and the evidence with its scope (maintainer product decisions, direct requests in session, 2026-12-05; two independent plan passes, architect and Senior Rust Engineer, [converging | differences settled by ...]; [no Fable tie-break]; 2026-12-05)
>
> **SUPERSEDES: §2.4; §2.7; §4.3; §6; §16.57 item 10** -- each target keeps its text and gains one pointer here. §2.4's "detector output (upstream `#raw.json`)" and §4.3's "write page → `{uuid}_{stem}#raw.json`" stop being the unfiltered detect output when the key is on (item 4). §2.7's analytics gain `RouterAnalytic` (item 5). §6 gains one key upstream's `config.py` lacks, inert at its default. §16.57 item 10's "the literal six-name set" and "`ALL.len() == 6`" describe the registry before this entry's seventh entry (item 7). [+ §7.2 if O-1 is ruled.]
>
> **Provenance, stated as it happened.** [VERBATIM maintainer messages to be quoted from the session record by the transcriber: the go for the router work; decision 1 (upstream URL, no mirror); decision 2 (`recommended` enables it); decision 3 (accept that about 77 % of non-balloon regions stay un-cleaned); decision 4 (trimmed pipeline). This draft does not have the verbatim text and must not invent it.] The two plan passes; who settled which difference; the one adversarial review; the fresh reader. No other ruling or session.
>
> 1. **DECIDED: the model.** `ogkalu/comic-text-and-bubble-detector` `detector.onnx`, commit `16e8a622f91fabc6b5b65c96d32d1183f8843546`, 168,481,531 B, sha256 `065744e91c0594ad8663aa8b870ce3fb27222942eded5a3cc388ce23421bd195`, Apache-2.0 "per model page" (the licence is the model page's statement; not checked against a LICENSE file here). Registered as `balloon-text-router`, `Requirement::Optional`, URL pinned to that upstream commit, not mirrored (decision 1, verbatim: [quote]); local cache file name `comic-text-and-bubble-detector.onnx`.
> 2. **DECIDED: the key.** `[text_detector] balloon_router = "off" | "lenient"`, default `"off"`; any other value fails the load naming `text_detector.balloon_router`. No strict mode, because P1 "misses the 'not above 10 % of balloons untouched' aid (10.6 %)" (proposal, quoted).
> 3. **DECIDED: the rule** (WORKSTATE (11), quoted: "tb = max over `text_bubble` detections with score >= 0.5 of area(block ∩ det)/area(block); tf = the same for `text_free` with score >= 0.3 ... Policy P2 (lenient) drops a block iff tf >= 0.5 and tf > tb (unknowns stay in stream A)"). Class 0 (`bubble`) takes no part. Score comparisons in the model's f32, inclusive; overlap in f64; a zero-area block has overlap 0.
> 4. **DECIDED: where.** `clean` only (D-R2), in the pipeline after the detect stage and before `#raw.json` is written, on the blocks that survived §8.3 step 6 (and §16.56); the router sees the scaled base image with `orig_target_sizes = [[W, H]]` of that image. Dropped blocks are absent from `#raw.json` and from every later stage. Resumes with `--skip-text-detection` reuse the routed checkpoint. No inference on a page without blocks.
> 5. **DECIDED: reporting.** `RouterAnalytic { path, blocks_routed, skipped_not_balloon }`, boxes in original-image coordinates (segment-local for a split strip, as `OcrAnalytic.removed`); printed with the analytics. A page whose every block is routed away is `NoTextDetected` and exported untouched; [WARN line if adopted, D-R5].
> 6. **DECIDED: failures.** As the table in plan section 1.4.
> 7. **DECIDED: frozen-test edits under cookbook rule 8 exit 2**, each keeping its property at the new value: [the BR-0 list, with names, old and new values, and the measured before/after counts].
> 8. **DECIDED: profiles.** [D-R1 outcome.] `aged-print` does not name the key and stays off (brief: "`aged-print` stays off"). The small-text profile is not touched.
> 9. **Evidence and its scope, quoted, not widened.** WORKSTATE (12): 49 Pepper&Carrot pages, "one artist, one tool version, English"; balloon (161) major B0 4 / P2 1, untouched 3 = 1.9 %; other (39) major B0 15 / P2 3, untouched 30 = 76.9 %; "these are aids, not gates". WORKSTATE (13): readable text left in balloons B0 2, P2 4. **Scope limits:** the router was emulated by editing cached blocks with the v1.7.1 binary, not run in Rust; every page was at scale 1.0 (plan M4); the resizer differs from the measurement's cv2 but changed no decision on those pages (plan M3); ONNX Runtime 1.32.0 in the measurement vs 1.24.2 bundled (plan M2); manga, printed/aged books, other artists, CUDA and in-pipeline speed were not measured; the 0.6-0.8 s per page is the proposal's out-of-tree number.
> 10. **Mechanics.** `DEVIATION(34)` at the routing site in `crates/pc-pipeline/src/single.rs` and at `BalloonRouter` in `profile.rs`; §14 item 34; §6 TOML line and validation sentence; back-pointers at the five targets; `spec_supersession.rs` `EXPECTED_PARSED_CLAIMS` 93 -> 98 with rows `("16.59","2.4")`, `("16.59","2.7")`, `("16.59","4.3")`, `("16.59","6")`, `("16.59","16.57 item 10")` [+1 for §7.2]; `a4d_claim_sites.rs` re-pinned mechanically (profile.rs rows move; spec rows below every insertion move).
> 11. **Not decided, not established.** That P2 is right for manga or printed books; that the Rust router reproduces the emulation's 43 drops on the 49 pages (BR-10 measurement, below); CUDA; whether a strict mode or other thresholds would be better; SFX removal (Stream B).

---

## 8. Risks, and what I think the proposal gets wrong

1. **The `recommended` profile is the README's manga profile** (README line 481: "Manga (Japanese or Vietnamese) and anything not listed below" -> the recommended file). Decision 2 therefore turns the router on for manga, which was **not measured**. In manga, much dialogue and narration sits outside drawn balloons (free-floating thought text, narration on art); the model calls that `text_free`, and P2 would leave it **uncleaned**. This is a likely miss regression, not only an SFX change. Decision 2 is binding; what I ask is (a) a short manga measurement before release (the 15 manga pages of log §26 already exist), and (b) README wording that says the router was measured on English Pepper&Carrot only. I am not proposing to override the decision.
2. **Proposal "Router off = byte-identical ... on an existing frozen fixture"**: there is no need for a new fixture test -- the off path runs no new code, and the existing frozen tests in section 5 are the proof. A new "byte-identical" test would compare the tree with itself (rule 7).
3. **Proposal item 3 "(640x640 RGB, /255, ...)" on "the page"**: the page must be the BASE image, not the original (M4). The proposal does not say which, and the measurement could not distinguish them.
4. **Proposal item 4 "a page where the model returns nothing = keep all blocks"** is right, but the proposal says nothing about an inference ERROR. I classify it per-image Failed (section 1.4); a silent keep-all would hide a broken router.
5. **Proposal "Missing optional model ... key off = no model read"**: testable only through a corrupt file the off path does not read (BR-5), not through "no read" in the abstract.
6. **Proposal "Recorded-fixture rule: a recorded detector output used by a test needs the provenance/digest entry"**: this plan commits **no** recorded router output. BR-7's literals are in an `#[ignore]` test and get the same independent review by analogy.
7. **Hosting (decision 1) has a durability risk**: an upstream author can delete or rewrite the repository; the pinned commit URL then 404s and `--include-optional` fails for every user. Recorded, not argued against.
8. **ORT 1.24.2 vs 1.32.0** (M2): if 1.24.2 cannot load opset 18/GridSample as exported, the feature cannot ship. BR-7 is the check; run it before anything else heavy.
9. **Batch throughput**: one mutex-guarded session for all rayon workers adds about 0.7 s per page serially. Unmeasured.
10. **BR-10 (maintainer-local, non-gating measurement)**: run the Rust build on the 49 pages with the `_v02` profile and compare the dropped set with the emulation's 43 drops. This is the only check that the Rust implementation equals what was validated; a frozen test cannot do it without committing those pages.

---

## 9. Checks I ran, with real output

- `cargo test --offline --no-fail-fast --workspace` on the shared probe copy (registry + key, `_v01` edited in place), 07:51-07:54: red `cr1` x2, `d1_resolve` x3, `lo7_latin_registry_cli` x3, `a4d_claim_sites` x1, `eol_normalisation` x3 and `latin_dict_eol` x1 (no `.git`), `exit 101`; 217 test binaries `ok`.
- `eng_probe`, D-R1 (`_v02` new, `_v01` untouched), before amendments: `cr1` 10 passed / 1 failed (`keys.len()`), `br1` 10 passed, `lo5` 11 passed, `defaults` 27 passed, `br2` 20 passed.
- `eng_probe`, after BR-0 amendments: `cargo test -p pc-models -p pc-config`: 19 test binaries ok, 0 failures. `pc-cli --test br5_router_cli --test lo7_latin_registry_cli`: 4 passed, 9 passed.
- `br3_router_wiring`: 12 passed on the reference; mutations as in section 4.
- `br8_router_provenance`: 1 passed / 1 failed without the arm; 2 passed with it.
- Python: `resize_parity.py` (M3), `oracle_cases.py` (23 cases, 0 disagreements), `real_page.py` (M6), `opset.py` (M2).
- `cargo test --offline --no-fail-fast --workspace` on `eng_probe` with every executed draft (br1-br5, br8), the BR-0 amendments and the throw-away reference implementation: **1689 passed, 5 failed, 7 ignored**, 226 test binaries ok, `exit 101`. The 5: `a4d_claim_sites_match_the_ratified_cleanup` ("missing claim at crates/pc-config/src/profile.rs:217" -- the expected mechanical re-pin) and the 4 `.git`-dependent tests (`eol_normalisation` x3, `latin_dict_eol` x1; `fatal: not a git repository` in an archive copy). Nothing else in the workspace moved.
- NOT run: the `onnx` tier, clippy, fmt (no implementation exists to lint); BR-6 and BR-7 (no toy graphs, no Rust session yet).

---

## 10. Open points that need someone other than me

- **O-1 (maintainer):** may the BR-6 toy graphs run in CI's `onnx` tier? §16.58 item 2 ruled only the lo4b graphs and "draws from it no general rule about other ONNX files". Without a ruling, BR-6 tests are `#[ignore]` and no CI run exercises the router session.
- **O-2 (maintainer, via the Orchestrator):** the manga risk of decision 2 (section 8.1).
- **O-3 (joint plan):** strip coordinates of `skipped_not_balloon` stay segment-local (as `OcrAnalytic.removed`) or get the segment offset; BR-3 deliberately does not pin them.

---

## 11. Disagreements with the other role's likely position

1. **Placement inside `pc-detect::run` vs in the pipeline.** The brief points at "the same place as the §16.56 coverage filter's data". If the architect places the router inside `pc_detect::run` (a second injected detector in `DetectInput`/the stage `Ctx`, or a wrapping `TextDetector`), I disagree: a wrapper filters before mask refinement and changes the Annotation raw mask (an unmeasured variant, section 1.1); a second handle in `DetectInput`/`Ctx` touches the frozen stage contract and the `d7_run`/`a4_*`/`cr2` call sites for no gain. The pipeline placement applies the rule to exactly the data the emulation edited. If we still disagree, this is a Fable point.
2. **A new versioned profile vs in-place edit (D-R1).** §16.56 is a precedent for in-place; I expect the architect may follow it. My objection is concrete (silent behaviour change plus a new fatal error for users of the existing path) and the precedent's own reason does not transfer.
3. **Key placement `[text_detector]` vs a new table.** A new `[balloon_router]` table would avoid amending `cr1`'s `keys.len()`. I still prefer `[text_detector]`: the brief proposes it, it keeps the §6 table set equal to upstream's sections plus the ratified `[inpainter]`, and the amendment is a forced, same-strength literal under exit 2 (precedent: `6f9aa15` edited `cr1` on a maintainer decision, §16.56 provenance). Choosing a table to dodge a frozen test would be choosing a design to make a test pass.
4. **Lazy vs eager model construction (D-R3).** The detector's lazy latch is the natural precedent; for the router it would make the "clear error" depend on page content.
5. **New crate vs `pc-detect` module.** A `pc-route` crate is cleaner in name; `pc-detect` already owns the resizer, `to_nchw`, `Rect`, the `ort` feature wiring and the `testkit` feature. I prefer the module; low stakes.
6. **`ocr` applies the router or not (D-R2).** Genuinely contestable; escalate rather than settle in transcription.
