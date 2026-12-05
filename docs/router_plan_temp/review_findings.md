# T6 adversarial review: balloon router (git diff 8196421..HEAD; HEAD = 963b4c3, code HEAD b6f320a)

Reviewer: architect (wrote none of T1-T5). No repo edits; `git status --short` empty at the end.
Legend: [RAN] = executed here, output quoted; [READ] = from file:line; [REASONED] = not measured.

## 0. What I ran (all real output)

- [RAN] `cargo test --workspace --all-targets --features pc-cli/onnx`: exit 0, summed `test result` lines = **1813 passed, 0 failed, 40 ignored** (matches commit b6f320a's claim).
- [RAN] `cargo test --workspace`: exit 0, **1724 passed, 0 failed, 7 ignored** (matches).
- [RAN] `cargo clippy --workspace --all-targets --all-features -- -D warnings`: exit 0 (all-features includes `cuda`).
- [RAN] `cargo fmt --all --check`: exit 0.
- [RAN] `cargo check -p pc-cli --features cuda --offline`: `Finished`, compiles.
- [RAN] br7 opt-in (real model sha256 065744e9...bd195): both pass. Output: `TextFree score 0.304885 overlap 1.000000` on (674,1397,740,1438); `parity: 38 pages, 235 blocks, rust drops 43, emulation drops 43, mismatches 0, max |dtb| 0.000910, max |dtf| 0.002904` -- reproduces WORKSTATE (15) exactly.
- [RAN] br5 opt-in end-to-end binary test with the real model: `1 passed`.
- [RAN] MXCSR probe (scratch crate, same `ort =2.0.0-rc.12`, router_ok.onnx), one process each:
  `ftz=false raw 0x1f80 -> 0x1fa0; control(&!0x3f) 0x1f80 -> 0x1f80; changed=false`
  `ftz=true  raw 0x1f80 -> 0x9fe0; control(&!0x3f) 0x1f80 -> 0x9fc0; changed=true`
- [RAN] Independent E01P01 derivation (section 4): onnxruntime **1.29.0** (system python) + OpenCV **5.1.0** (cvenv) resize, and a PIL-bilinear control.
- **Environment warning:** root filesystem is at **587 MB free** after my runs (repo `target/` grew 34G -> 39G from clippy --all-features / cuda check / onnx builds). The next full-bar run may fail on disk, not on code.

## 1. Must-check items

### MC1 MXCSR control-bit mask -- reading CORRECT, test still discriminating. No finding.
`crates/pc-detect/tests/br6_router_mxcsr.rs:31-33` masks `!0x3f` (bits 0-5 = sticky status flags IE..PE, Intel SDM 10.2.3). Bits kept: DAZ (6), masks (7-12), RC (13-14), FTZ (15). The probe above shows (a) the unmutated build moves only bit 5 (0x1f80->0x1fa0 = PE), so comparing the raw word would be a false red; (b) `.with_flush_to_zero()` moves the control word to 0x9fc0 (FTZ+DAZ), which the masked compare catches. A rounding-mode or mask change lives in bits 7-14 and is also compared. The single-binary precondition (router must be the process's first session) is stated in the file header.

### MC2 toy graph mean in f64 -- does NOT weaken anything. No finding.
The Cast-to-double is inside the graph (`oracle/br6_router_toy_models.py:86-91`), after the f32 input; the input dtype the Rust code must feed is still f32. What each property is pinned by: channel order -- `router_channels.onnx` red page (plane0=1.0, plane2=0.0; BGR gives 0/1) and br2 `router_input_is_a_stretched_640_square_planar_rgb_tensor_over_255` (0.2/0.4/0.6 per plane); /255 -- both (no /255 gives 255.0); sizes order -- `the_router_maps_boxes_through_orig_target_sizes_as_width_then_height` (W,H vs H,W give disjoint literals). Note (accurate, not a defect): `router_ok`'s uniform 30x20 page is channel-order-INVARIANT (mean 0.4 either way); its comment does not claim channel order, so the name is honest.

### MC3 "router built but not injected" stays green in CI -- CONFIRMED gap. IMPORTANT, small design call.
[READ] `crates/pc-cli/src/lib.rs` `run_pipeline`: `if let Some(router) = router { ctx = ctx.with_router(router); }`. Deleting it makes every lenient `clean` RunFatal at Preprocess (`balloon_router_for`, `single.rs`) -> exit 1. No CI test reaches a successful `build_balloon_router` through `run_clean`: `run_clean` hard-codes `&router::BALLOON_ROUTER_MODEL`, whose sha256 only the real 168 MB file satisfies; default tier refuses with ROUTER_ONNX_UNAVAILABLE. So only the `#[ignore]` br5 real-model test catches it [REASONED from code; not mutation-run, disk too low].
**Concrete fix (cheap, CI-visible, onnx tier):** split `run_clean(args)` into `#[doc(hidden)] pub fn run_clean_with_router_file(args: CleanArgs, file: &router::RouterModelFile) -> Result<i32>` with `run_clean(args) = run_clean_with_router_file(args, &router::BALLOON_ROUTER_MODEL)`. New onnx-tier test in `br5_router_cli.rs` (reuse `write_page_and_replay`, `write_profile(dir,"lenient")`, `cache_with_toy_graph(dir, TOY_FILE.file_name)`): build `CleanArgs` via `pc_cli::args::Cli::try_parse_from(["panel-ocr","clean",page,"--detector","replay:<r>","--profile-path",p,"--cache-dir",c,"--output-dir",o])`, call `run_clean_with_router_file(args, &TOY_FILE)`, `assert_eq!(code, 0)` and assert the cleaned page exists. `router_ok.onnx` (tb=tf=1.0 -> tie -> keep) completes the page; the mutation yields exit 1. Default tier: `#[cfg(feature="onnx")]` on the test. Cost: one hidden fn + one test; no new production path.

### MC4 E01P01 literal -- RE-DERIVED INDEPENDENTLY, literal CORRECT; margin claim correct and fragile.
Page: the committed recorded `tests/fixtures/recorded/detector/ja_Pepper-and-Carrot_by-David-Revoy_E01P01` (NOT the English `pc_e01_p01.jpg`, whose raw block is (665,1399,718,1434) -- the brief's alternative page would be the wrong page for this literal). Route: OpenCV 5.1.0 `INTER_LINEAR` 640x640, BGR->RGB, /255, ORT 1.29.0 CPU, `orig_target_sizes`=[[1200,1660]], 300 queries, my own overlap/rule code.
```
== base_cv2 (the _base.png the pipeline feeds)
(674,1397,740,1438) label 2 score 0.303465 ov 1.0 -> tb 0 tf 1 drop True
(567,74,663,123)    label 1 score 0.936067 -> tb 1 tf 0 keep
(607,631,724,703)   label 1 score 0.954068 -> tb 1 tf 0 keep
== jpg_cv2:  bottom block text_free 0.302876 -> drop; others keep (0.936074 / 0.954064)
== base_PIL_bilinear (control, different resize filter): bottom block text_free 0.267125 -> tf 0 -> KEPT
```
So: the kept/skipped rects in br7:89-98 and br5:617 are right; "tb 0 / tf 1" right; the drop rests on 0.3029-0.3049 vs 0.3 across three runtimes (margin 0.003-0.005, not 0.30-ish of slack), and one resize-filter change flips it (0.267) -- which is exactly why br2's resize-twin test exists. Caveat: this is an independent *tooling* derivation by an AI reviewer; if CLAUDE.md's "independent human review" for recorded-fixture-derived literals is read to cover these (Fable 7.5 says "regardless of directory"), the human half is still owed -- the Orchestrator should say which.

### MC5 forced frozen-test amendments -- all legitimate, none weakened. No finding (one residue).
- `cr1:68-70` 6->7: forced (registry key added), literal count, same strength.
- `d1_resolve` x3: Optional set +router, `ALL.len()` 6->7, per-constant `Optional` pin ADDED (strength up), literal 7-name set, rename of a test whose name became false (cookbook exit 2), literal skipped set +router. All literals, none read back.
- `lo7` x3: two expected name sets +ROUTER_NAME, one rename + 3-notice literal (order = sorted, as the test already compared). Same strength.
- `a4d_claim_sites` re-pin [RAN]: new `profile.rs:222` == old `:217` text, new `:231` == old `:226`, the quoted `:232` holds "the shipped default is `Simple`" (one hit). Counts unchanged (35/34).
- Residue (Fable 2.3, recorded nowhere yet): `crates/pc-config/tests/lo5_ocr_engine_config.rs:20-22` still says "anti-vacuity: 3" with 4 shipped profiles; must be listed in §16.59 (T7), not edited.

### MC6 README / `_v02` header numbers vs WORKSTATE (12)/(13)/(15)
Matches [READ]: 49 pages; 235 blocks / 43 dropped (P2); 200 regions graded blind; balloon 161: major 4->1, untouched 3 (1.9 %), readable 2->4; other 39: major 15->3, untouched 30 (76.9 %); 168,481,531 B; sha256; commit 16e8a622...; "same 43 drops on 235 blocks" = (15); `_v01` byte-identical (`git diff --stat` on profiles/ touches only the new file; `diff` v01 v02 = 18 header lines + 1 key line).
Findings:
- **F6a IMPORTANT (stated as measured, not in the recorded evidence).** `README.md` (balloon-router section, residual-check bullet): "measured on one page: 4 residual blocks without the mask, all four of them left on purpose; 0 with it". Not in WORKSTATE (11)-(15), page not named, no T5 entry exists. Either record it (page, command, output) in WORKSTATE or drop "measured". Mechanical.
- **F6b NIT (category mislabel).** README "Text outside balloons ... 30 of 39" and `_v02` header "Non-balloon regions (39)": the 39 are rule-v03 "other" = neither balloon NOR caption/narration box (WORKSTATE (7)); captions sit in the 161. Say "text that is neither in a balloon nor in a caption box". Mechanical.
- **F6c NIT (soft over-claims).** README "Balloons are cleaned as before" (readable-left 2->4, faint 6->7 per (13)) and table row "left alone instead of damaged" (3/39 still major). Also README "What to expect, measured on 49 pages" omits that this was an out-of-tree emulation with decision parity 235/235 (the `_v02` header does say it). Add one clause. Mechanical.
- F6d NIT: README "Not measured" omits page scale != 1.0 and split strips (WORKSTATE (14) Limits says all validation pages were scale 1.0). Mechanical.

### MC7 behavioural traps
- **F7a IMPORTANT, design call -- routed blocks can vanish unreported.** `single.rs` `warn_if_every_block_was_routed_out` fires only when `skipped == blocks_in`. If the router drops some blocks and preprocessing removes the rest (box_min_size, OCR filter), the page is `Skipped{NoTextDetected}`, analytics are never printed for skipped pages, and no WARN fires -- the dropped blocks appear nowhere, and without the router this page would have been cleaned. `br3_router_all_routed_warn.rs` control #2 (`tiny01.png`, A routed + TINY removed) FREEZES this silence. This is the same ground Fable 6(c) used ("the only place that page's dropped blocks are reported"). Suggested: WARN iff `no_text && !skipped_not_balloon.is_empty()` (wording "N block(s) routed out as non-balloon text; nothing else survived preprocessing"). Needs the joint-architect exit since it changes a frozen control.
- **F7b IMPORTANT, design call -- opt-in silently inert on a mask-or-later resume.** `lenient` + `--skip-preprocess`/`--skip-mask` on a cache produced with the key off: no router built (`pc-cli/src/router.rs` step 2), `balloon_router_for` returns None, no WARN; the cached `#clean.json` keeps every block. This is §14 item 7's "opt-in silently doing nothing", the very ground of Fable ruling 1 -- moved one stage later. Ruling 4 explicitly accepts not routing there, so NOT a ruling violation; the gap is the missing notice. Suggested: one WARN when `lenient && skips.normalized().preprocess` ("routing decisions come from the cached #clean.json"). Same pre-existing semantics apply to any preprocessor key change on resume; state it in §16.59 either way.
- Coordinates [READ+tests]: router gets the BASE image (`route_page`), detections in block frame, reported via the same `pc_preprocess::scale_to_original` as `RemovedBox`; scale-0.5 test checks both the image size seen (64x128) and the rect (8,8,56,56). Split strips: per-segment routing, `merge_analytics` adds counts, rects segment-local (tested 4 calls / 8 in / 4 skipped). OK.
- All-routed WARN: implemented in `outcome_for`, covers split (merged analytics). OK apart from F7a.
- `--skip-text-detection`: builds router (CLI test) and re-routes cached blocks (br3 test); mixed-state both directions tested. OK.
- Failure classes: base-image load and inference -> per-image `Failed{Preprocess}`; missing router in ctx -> RunFatal before page work; startup refusals -> exit 1. Declared in module docs. OK.
- Thread safety: `OnnxBalloonRouter { Mutex<Session> }`, poison recovered with a WARN; the rc.12 citation (`session/mod.rs:212` run(&mut self) -> `:272` run_inner(&self)) [RAN sed] holds. Inference is serialized across rayon pages (perf only; intra_threads 0). OK.
- `cuda`: compiles [RAN]; behaviour unmeasured (documented).
- no-`onnx` build: refusal comes after presence + sha256 (Fable ruling 4 order) -- so a no-onnx user is first sent to download 168 MB. Ruled; NIT only, no action.
- models: router last in `ALL` (br4 pins whole order); download notices printed before transfers; `models path` does not hash (resolve is is_file only). NIT: `pc-models/src/lib.rs:276-288` timeout comment still reasons from a 94.7 MB file; at 168.5 MB the 1800 s budget implies a ~94 KB/s floor (still generous). Mechanical comment fix.

### MC8 test names vs assertions (sampled 22)
Read bodies of: br6 x8 (all 9 incl. digest), br6_mxcsr x1, br7 x2, br3_wiring x3 (`with_the_router_off_an_injected_router_is_never_called`, `with_the_router_off_outputs_are_byte_identical_to_a_run_without_a_router`, scale-0.5), br3_warn x1, br5 x4 (`a_correct_injected_router_file_builds_...`, `an_injected_router_file_with_another_digest_...`, both `analytics_lines_*`), br5_profile x3, br1 x1, br4 x4, br8 x2. All assert what their names claim. Two minor notes:
- NIT `br5_router_cli.rs:573` `analytics_lines_print_no_router_row_when_the_router_did_not_run`: comment says "the pre-existing rows are unchanged" but only the `detect` row is in the fixture (ocr/mask/denoise rows not exercised). Name itself is honest.
- NIT `br3_router_wiring.rs:268` "byte-identical to a run without a router" compares two runs of the NEW code (off+panicking router vs off+none); "unchanged vs before the feature" rests on the pre-existing suite staying green, which it does. Name honest.

## 2. Process findings
- **P1 IMPORTANT.** WORKSTATE has no entry after (15): T4 (93b14cf) and T5 (b6f320a) transitions, their bar results, the T5 brief's required 3-page real sanity run and the residual-check measurement are recorded only in commit messages or nowhere (CLAUDE.md: update after every transition). Orchestrator, mechanical.
- P2 NIT. T4 brief said "`PipelineOptions` carries the router"; implementation injects through `PipelineCtx::with_router` (better: ctx is the existing injection seam). Check the T4 report disclosed it.
- P3 (inherited, NIT). Bundled ORT version (1.24.2) is still asserted from binary strings, not an API call (WORKSTATE (15) says so honestly).

## 3. Counts
Blocker 0 | Important 5 (MC3, F6a, F7a, F7b, P1) | Nit 9 (F6b, F6c, F6d, timeout comment, no-onnx order, 2x MC8, P2, P3).
Design calls: MC3 (small API seam), F7a (changes a frozen control -> joint-architect exit), F7b (WARN or not). Everything else mechanical.
Verified clean: MC1, MC2, MC4 literal, MC5 all amendments, cuda compile, full bar counts, T3g parity reproduction.
