<!-- TEMPORARY, delete when consumed (when §16.59 and the router implementation have landed). Continuation scaffolding copied 2026-12-05 from the session scratchpad so a restart does not lose it; not normative. -->
# Fable ruling: balloon-router plan tie-break (Mode A, final call on plan disagreements)

Date 2026-12-05. Repo HEAD read: de2d5d7 (clean). No repo edits, no code. A = plan_architect.md, E = plan_engineer.md.
Mode: A (tie-break). Where a point is a maintainer product call I say so and do not rule it.
Legend: [RAN] = I executed it and quote the output; [READ] = established from the named file/line; [REASONED] = not measured.

## 0. Corrections to the brief's framing (checked before ruling)

- Point 3 is NOT a disagreement. E section 11 item 3, verbatim: "I still prefer `[text_detector]`". E only names a new
  table as the option that would avoid the `cr1` count amendment, and rejects it. Both plans: `[text_detector] balloon_router`.
- Point 4: both are eager at `clean` startup, run-fatal exit 1 (A 2.7, E D-R3). They differ only on WHEN the build is skipped.
- Point 5: both follow `[general] device`, labelled unmeasured on CUDA (A 1 item 4, E section 6). No disagreement.
- Point 6: both rule per-image `Failed` on inference error and both keep `NoTextDetected` + a WARN. They differ on the step label
  and on whether the WARN gets a test.
- Unlisted real disagreements I found and rule below (section 7): analytics coordinate frame, unknown-label handling,
  whether the 49-page parity run gates the profile flip, and when the profile file lands.

## 1. Placement -- RULING: A (filter after `#raw.json` is written, at the head of the non-resumed preprocess arm)

Decision. The router filters `PageDataRaw.blocks` inside `run_stages`'s non-resumed preprocess arm, immediately before
`PreprocessStage::run`. `#raw.json` and the raw mask keep the detect stage's output. `#clean.json` is the first checkpoint
that reflects routing.

Grounds.
1. [READ] `crates/pc-pipeline/src/single.rs:285-330`: with `--skip-text-detection` the page comes ONLY from
   `checkpoint::read_page_raw`; `read_page_raw`/`Output::RawJson` have exactly that one reader and one writer in non-test code
   ([RAN] grep: single.rs:294, :325, checkpoint.rs:93). Under E, a cache whose `#raw.json` was written with the key off (an
   earlier run, a pre-upgrade cache, or an `ocr` run: `ocr` writes the same checkpoint and both commands take `--cache-dir`,
   args.rs:144/194) and is then resumed with `lenient` does no routing, prints no router analytic, and (E 1.2: "`--skip-text-
   detection` -> `None`") does not even look for the model. That is the opt-in key silently doing nothing, the case §14 item 7
   names ("an opt-in setting must not silently behave differently", spec line 1397). Under A the same resume routes.
2. [READ] E contradicts its own D-R2 across commands: a `clean` run with `lenient` leaves a routed `#raw.json`; a later
   `ocr --skip-text-detection` on that cache reads routed blocks, although D-R2 says `ocr` "neither routes".
3. [READ] E must supersede §2.4 ("`PageDataRaw` -- detector output (upstream `#raw.json`)", line 166) and §4.3 ("write page ->
   `{uuid}_{stem}#raw.json`", line 392); E's own SUPERSEDES list says so. A supersedes neither. Spec line 294 keeps cache
   suffixes upstream-identical so "a user can diff our cache against upstream's"; A keeps that true for `#raw.json`.
4. "What the emulation exercised" does not separate the two. The emulation edited the cached file and resumed, so the
   measured run was: unfiltered raw mask + filtered blocks into preprocess. A and E both deliver exactly that input to
   `PreprocessStage`. A routed `#raw.json` was the emulation's mechanism (no code existed), not a measured property.
Cost of A, accepted: a `--skip-text-detection` resume re-runs the router (model required, ~0.6-0.8 s/page by the proposal's
out-of-tree number).

Grafts from E (keep): (a) no inference on a page with zero blocks (E 1.3 `if n > 0`); (b) "key on, no router injected" is
checked before anything page-dependent, so it cannot depend on page content (E test P9); (c) E's frame test at scale 0.5.
Dropped from E: `with_the_router_lenient_the_text_free_block_is_not_checkpointed` and
`a_resumed_run_reuses_the_routed_checkpoint_without_a_router` (they pin the rejected placement); replaced by A's RT5-4 and RT5-10.

Scope. This ruling holds for the `#raw.json` checkpoint and the `clean` command's fresh and `--skip-text-detection` paths.
It does not decide whether `ocr` should ever route (both plans: no; see section 10 Q4), nor anything about `#clean.json`'s format.
Basis: reading + reasoning; no E-placement binary exists to run.

## 2. Recommended profile -- RULING: E (new versioned file, `_v01` byte-identical), with one question that is the maintainer's

Decision. The router ships in a NEW profile file; `profiles/20261127_..._recommended-tight-fill-and-small-text_v01.toml` is
not edited. README's "recommended" pointer moves to the new file (that is how decision 2 is met).

Grounds.
1. Both plans agree on the consequence of in-place: an existing `_v01` path user gets exit 1 on the next `clean` until a
   168,481,531 B download, then ~77 % of non-balloon text stops being cleaned. Neither was opted into. Same §14 item 7 ground.
2. The §16.56 precedent's scope, verbatim: "the two `_v01` profile files are edited in place (README links and users' saved
   paths stay valid)" -- an Orchestrator-settled difference for THAT change, whose stated reason (saved paths stay valid) is
   what in-place would break here. It does not transfer.
3. A's stated cost of `_v02` is wrong: "that breaks lo5's and cr1's `SHIPPED_PROFILES` constants". [RAN] grep: `lo5` holds a
   literal `SHIPPED_PROFILES: [&str; 3]` and neither `cr1` nor `lo5` calls `read_dir`; a fourth file breaks nothing (E measured
   `cr1` 10/1 with only the `keys.len()` failure, `lo5` 11 passed). So `_v02` needs ONE fewer frozen-test amendment (seven +
   the a4d re-pin, not eight): `cr1::the_recommended_profile_turns_rescue_on_at_0_7` stays unedited.
   Residual: `lo5`'s comment "Every profile shipped under `profiles/` today ... (anti-vacuity: 3)" becomes stale. Do not edit
   the frozen file for a comment; record it in §16.59. E's bidirectional directory test covers the fourth file.
4. No gate pins profile file bytes or names beyond those two tests [RAN: grep over *.rs/*.yml/*.toml for `profiles/`].
Graft from A: the profile file lands in the LAST code task, not with the config key (A section 5: a file naming `lenient` on a
binary that ignores it is an inert opt-in on every intermediate commit). E put it in BR-1; move it.
Naming, not ruled: E's name changes the detail AND bumps to `_v02`. Under YYYYMMDD_[domain]_[topic]_[detail]_vNN a changed
detail is a new `_v01`, an unchanged detail is `_v02`. Orchestrator picks one and says which.

MAINTAINER CALL (cannot be ruled by engineering): decision 2 as given ("the `recommended` profile enables the router")
admits both readings. Ask Q1 in section 10. If the maintainer answers "edit in place", E's alternative (D-R1 last sentence)
is already drafted: amend `cr1::the_recommended_profile_turns_rescue_on_at_0_7` under exit 2 and add a CHANGELOG break notice.
Scope: this ruling is about the one recommended profile file; aged-print and the deprecated file stay untouched in both plans.

## 3. Config location -- no dispute; RULING: `[text_detector] balloon_router = "off" | "lenient"`, default `"off"`

Both plans. The `cr1` `keys.len()` 6 -> 7 amendment is forced and same-strength (literal count); E's refusal to pick a table
to dodge a frozen test is correct. Enum/trait names: use E's as drafted in `drafts/` unless they collide (E's config enum
`BalloonRouter` vs A's trait `BalloonRouter`: with E's trait named `BalloonDetector` there is no collision). Not a matter of substance.

## 4. Model loading -- RULING: eager at `clean` startup, skipped exactly when the run cannot reach the routing step

Decision. `run_clean` builds the router session eagerly, run-fatal exit 1 before any page, iff
`balloon_router == lenient` AND the normalised skip flags do not skip preprocessing (`!skips.normalized().preprocess`).
It is built on a `--skip-text-detection` run (under ruling 1 the router runs there). `ocr` never builds it.
Positions: A = eager, no skip condition stated (2.7, RT6-1). E = eager, skipped on `--skip-text-detection` (correct for
E's placement, wrong for the ruled one).
Grounds. Eager: both plans; lazy would make the "clear error" depend on page content (E D-R3). Skip condition: §16.19
item 1's ground, verbatim, "a run whose `#raw.json` is cached never executes stage 1 and must not be blocked by a model it
will never read" (scope there: the detector and §4.4 resume); the same holds for a run resumed at mask or later, which
never routes. [READ] `SkipFlags::normalized` (options.rs:43): `--skip-mask` implies `preprocess`.
Check order (E's, kept): key off -> nothing resolved; skip condition; device policy; file presence; sha256; no-`onnx`
refusal; session construction.
Scope: the router model only. Does not touch the detector's lazy latch or the OCR factory's existing eager build.
Basis: reasoning from a ratified clause whose own scope is the detector; the transfer is mine, stated as such.
A missed test: add `clean --skip-preprocess` (and `--skip-mask`) with `lenient` and an absent model -> not refused.

## 5. CUDA -- no dispute; RULING: follow `[general] device` via `pc_ort::apply_device_policy`, recorded "not measured on CUDA"

The common brief already says "cpu vs cuda follows `[general] device`". No flush-to-zero, no guard (both plans, same
§16.52 reasoning); A's single-test-binary MXCSR test is adopted (E has no test for it).
One thing both under-state: the rule is a hard threshold and the repo's own page has a decision resting on a `text_free`
score of 0.303 against a 0.3 gate (A, check 5). §4 item 7's carve-out says the CUDA provider is "exempt" from determinism
and "measured to differ from itself between identical runs" (spec line 464, about the detector). So on CUDA a routing
decision may differ between identical runs. That is covered by the existing carve-out, but §16.59 must say it in those
words, not only "unmeasured". Not ruled: refusing CUDA like the Latin engine (nobody proposes it).

## 6. Failure classes

(a) Inference error / undecodable output: RULING per-image `ImageOutcome::Failed`, never keep-all, never drop-all (both
plans). Step label: `Step::Preprocess` (A), following ruling 1 -- the detect checkpoint is already written and a
`--skip-text-detection` resume re-runs exactly the failed work. E's `Step::Detect` belonged to E's placement.
(b) Key on, no router injected (library callers): `RunFatal` at `Step::Preprocess`, checked before any page-dependent work.
(c) Page whose every block is routed out: RULING `Skipped { NoTextDetected }`, exported untouched, `SkipReason` not
extended ([READ] spec line 2490: "`SkipReason` is closed"), plus a WARN naming the page and the count. The WARN is ADOPTED
AND TESTED (own test binary, `colored_images_warn.rs` pattern): it is the only place that page's dropped blocks are
reported, and the proposal's claim "so nothing disappears silently" is otherwise unverified for that page. E left the test open.
Known residue to tell the maintainer (Q5): the batch summary will still say "no text detected" for a page that had text.
Scope: the router's own failures. Does not change any existing detect/preprocess failure class.

## 7. Unlisted disagreements, ruled

1. Analytics frame. RULING: `skipped_not_balloon` rects in ORIGINAL-image coordinates (E), carrying `tb`/`tf` per block (A).
   [READ] §2.7 line 251: `removed: Vec<RemovedBox>` "(text, box in ORIGINAL image coords)"; §9.3 step 7 `rect.scale(1.0 /
   page.scale)`. A's base-coordinate rects would be the one analytic in a different frame. Scores stay because a 0.003
   margin is undiagnosable without them. Strip pages: segment-local, as `OcrAnalytic.removed` (both plans; stated in §16.59).
2. Unknown label in model output. RULING E: `decode_router_outputs` refuses a label outside 0..=2 (per-image `Failed`),
   as it refuses non-finite values; A's RT3-8 "label 7 never counts" is dropped, its `bubble` half kept. [REASONED], low stakes.
3. The 49-page / 235-block Rust-vs-emulation decision parity. RULING A: it GATES the profile task (pre-registered, run by
   the Orchestrator locally, counts in WORKSTATE; any mismatch listed with both sides' tb/tf and taken to the maintainer).
   E's "non-gating" BR-10 is too weak: it is the only evidence that what ships is what was validated, and the runtime
   differs (ORT 1.24.2 bundled vs 1.32.0 measured).
4. E's M6 "Maximal margins" for E01P01 is wrong as a description: the overlaps are 1.000/0.000 but the DROP rests on a
   score of 0.303 vs 0.3 (A check 5-6; a filter change moved it to 0.287 and flipped it). So a red E01P01 real-model test is
   not by itself a port bug; treat that page as a diagnostic and the 235-block run as the gate.
5. Model-output literals in a CI test (A RT3-18: six detections from a committed producer; A calls it "not a recorded
   fixture group"). RULING: they get the independent review of the derivation regardless of directory. CLAUDE.md, verbatim:
   the gate was "aimed at a copy ... not the artifact that carries the risk (recorded model output)". Location under
   `tests/` rather than `tests/fixtures/recorded/` does not remove the obligation. E reaches the same by analogy.

## 8. What I ran (including checks that came back clean)

1. [RAN] ORT 1.24.2 load of the real router model (E's M2/risk 8, "loading in 1.24.2 is unverified"). The Nov 27 onnx
   build `scratchpad/bin/panel-ocr-onnx` contains the string `1.24.2`; the `ort` pin `=2.0.0-rc.12` dates from 2026-07-27.
   `panel-ocr-onnx inpaint <E01P01 base.png> --mask <probe> --output <probe> --model-path sfx/model/detector.onnx` ->
   `error: model error: .../detector.onnx has no input named `image` (§16.38 item 1(b)); tensors: [0] images f32 [-1, 3, -1, -1]
   [1] orig_target_sizes Int64 [-1, 2]`, exit 1. The refusal is the LaMa wrapper's own input-name check, which runs on a
   committed session: the bundled runtime CREATED a CPU session from the opset-18 model. NOT established: that inference
   runs, or that its decisions equal 1.32.0's. That remains the first real check after the session task.
2. [RAN] The pinned URL (neither plan could; scope fence). HEAD on the commit URL: `302`, `x-repo-commit:
   16e8a622f91fabc6b5b65c96d32d1183f8843546`, `x-linked-size: 168481531`, `x-linked-etag: "065744e9...bd195"`, then `200`,
   `content-length: 168481531`. Size and sha256 match decision 1. Bytes were not downloaded or hashed by me.
3. [RAN] Readers of `#raw.json`, profile-pinning tests, `read_dir` absence, skip-flag normalisation, `--cache-dir` on
   `clean`/`ocr`, download loop order -- outputs quoted where used above and below.
4. [RAN] clean: `git status --short --branch` empty at start; I wrote only under `router_plan/fable_probe/` and this file.
5. Not run: any Rust router code (none exists), the onnx tier, CUDA. Upstream PanelCleaner was not consulted as an oracle:
   it has no router stage, so there is nothing to execute; `DEVIATION(34)`'s "upstream has no such stage" sentence still owes
   the check A lists.

## 9. What BOTH plans missed

1. `panel-ocr residual-check` (0 mentions in either plan). README: "reporting text the detector still finds on an
   already-cleaned page". With the router on, every block left on purpose is reported as residual text. Minimum: one README
   sentence and a §16.59 "not decided" line; do not build anything.
2. `models download --include-optional` is fail-fast in registry order ([READ] pc-cli/src/lib.rs:289-298, `?` inside the
   loop over `selected()`, which preserves `ALL` order). Both plans append the router last, and both note upstream may delete
   the file -- but nobody pins the ORDER. If the entry is ever placed before the Latin entries, an upstream 404 stops Latin
   users getting their files. Add an order assertion (router after both Latin entries) to the registry test.
3. Mixed-state caches (the fact that decides ruling 1) -- neither plan tests "detect with key off, resume with lenient".
   Add it to the wiring task: routed result identical to a fresh lenient run.
4. Eager build vs `--skip-preprocess`/`--skip-mask` (ruling 4's added test).
5. E's manga point is real and A missed it: README line 481 points "Manga (Japanese or Vietnamese) and anything not listed
   below" at the recommended profile; the router is unmeasured on manga. Maintainer question Q2.
6. A's point E missed: `--include-optional` now costs Latin-only users +168 MB with the key off, and a plain
   `models download` prints a third SKIPPED line. CHANGELOG + §16.59.
7. Neither plan says who rewrites E's compiled drafts for the ruled placement. The `rust-engineer` redrafts `br3` and the
   `--skip-text-detection` half of `br5`; the redraft is re-run red/green before freezing; a different agent reviews it.

## 10. Maintainer questions (ask before the tests are frozen)

Q1 (profile, blocks ruling 2's final form): "Router on via a NEW recommended profile file with `_v01` left as it is and README
   pointing to the new one (recommended by the adjudicator), or edit `_v01` in place so existing saved paths start requiring the
   168 MB model and stop cleaning ~77 % of non-balloon text?"
Q2 (manga): "README sends manga users to the recommended profile; the router was measured on 49 English Pepper&Carrot pages
   only. Point the manga row at the router profile now, or keep manga on `_v01` until the existing 15 manga pages are measured?"
   Recommendation: keep manga on `_v01` until measured.
Q3 (toy ONNX graphs in CI): §16.58 item 2 "draws from it no general rule about other ONNX files". Extend B1 to the router's
   hand-written toy graphs? Recommendation: yes; until then those tests are `#[ignore]` and run at the gate (both plans agree).
Q4 (inform, low stakes): `ocr` does not route; `lenient` under `ocr` logs one WARN.
Q5 (inform): a page whose every block is routed out is summarised as "no text detected" (WARN names it).
Q6 (inform): licence is "Apache-2.0 per model page"; NOTICE/training-data check is a release precondition, not done.

## 11. Merged task order (one list; A = RT-n, E = BR-n)

T0  Orchestrator: put Q1-Q3 to the maintainer; record in WORKSTATE that both plans independently list the same frozen-test
    amendments (the joint decision the exit-2 edits need). Spec text itself is transcribed last, on the integration line.
T1  simple, one batched call: config key (RT-1 / BR-1 WITHOUT the profile file) + registry entry and `expected_size`
    (RT-2 / BR-4, + order assertion) + xtask arm (BR-8) + the forced amendments (BR-0: `cr1` count, `d1` x3, `lo7` x3,
    a4d re-pin). Tests: E's drafts br1 (minus the three profile-file tests), br4, br8; A's wider bad-value list for the key.
T2  simple, own call: pure router + `pc-core` analytic type (RT-3 / BR-2). E's 20 compiled tests as the base; add A's
    resize-twin test (RT3-14) and the E01P01 reference test (RT3-18) after its derivation review (7.5); unknown label per 7.2.
T3  heavy: ORT session + toy graphs (RT-4 / BR-6) + A's MXCSR single-test binary.
T3g GATE, Orchestrator-local, before any further heavy work: real model under the bundled runtime -- E01P01 (diagnostic)
    and the 235-block parity (gate, 7.3). A failure here stops the feature; nothing later is worth building first.
T4  heavy: pipeline wiring (RT-5 / BR-3) at the ruled placement: A's RT5-1..12 plus E's no-blocks-no-call, original-coords,
    content-independent missing-router tests, plus the mixed-state cache test (9.3).
T5  heavy: CLI (RT-6 / BR-5) with ruling 4's skip condition and tests, analytics lines (A's pure `analytics_lines`, pinned),
    the all-routed WARN test, and LAST the profile file + README/CHANGELOG (per Q1/Q2).
T6  one adversarial review of the whole diff (a reviewer that wrote none of it).
T7  §16.59 transcription on the integration line + fresh reader; `EXPECTED_PARSED_CLAIMS` measured at transcription
    (93 today, [RAN] spec_supersession.rs:63); with ruling 1 the targets are A's list (no §2.4), and §16.57 item 4's "two"
    SKIPPED lines is a target E's list omits.

## 12. What this ruling does not decide

Thresholds or the rule (fixed by the brief); whether the router is right for manga, printed or aged books; a strict mode;
`ocr` routing; CUDA correctness; SFX removal; the profile file's exact name; whether B1 extends to new toy graphs; the
wording of §16.59 (the transcriber quotes scopes verbatim and the fresh reader checks it; I must not review this ruling).
