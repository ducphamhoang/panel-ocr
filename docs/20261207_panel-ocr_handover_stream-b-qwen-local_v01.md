# TEMPORARY HANDOVER - delete when consumed (CLAUDE.md: one-off continuation scaffolding)

Written 2026-12-07 by the cloud session that did the router and Stream B work, for the **next session, which runs on the
maintainer's own machine** (GPU, local Qwen image-edit). It is a pointer file, not a source of truth: reconcile against git,
`docs/WORKSTATE.md` and the spec before acting (CLAUDE.md). Delete this file once the Qwen test (section 3) is under way and
WORKSTATE carries the live state.

## 1. State of the repo (verify, do not trust)
- Branch `claude/zealous-keller-zg8la1`, HEAD `e244144` at the time of writing, pushed; `main` has none of these commits
  (`git rev-list --count origin/main..HEAD` = 39 when written). Merging to `main` and releasing are the maintainer's calls and
  were not requested. Last release tag in this repo: v1.7.1 (CHANGELOG); the maintainer pushes tags and edits release bodies.
- Done and on the branch: the balloon/free-text router (spec §16.59, `DEVIATION(34)`, key `[text_detector] balloon_router`,
  new profile `profiles/20261205_..._recommended-tight-fill-and-small-text_v02.toml`; `_v01` unchanged; manga stays on `_v01`),
  all verified at the time with the full four-command bar (test 1724/0, onnx tier 1814/0, clippy clean, fmt clean).
- Verification bar to re-run on the new machine before trusting anything: `cargo test --workspace`;
  `cargo test --workspace --all-targets --features pc-cli/onnx`; `cargo clippy --workspace --all-targets --all-features -- -D warnings`;
  `cargo fmt --all --check`. A diff touching only `.md` needs only the first (CLAUDE.md).
- Models are NOT in git. Registry in `crates/pc-models/src/lib.rs`; fetch with `panel-ocr models ...`. The router model is an
  OPTIONAL pinned upstream file (`ogkalu/comic-text-and-bubble-detector` `detector.onnx`, commit 16e8a622f91fabc6b5b65c96d32d1183f8843546,
  168,481,531 B, sha256 065744e91c0594ad8663aa8b870ce3fb27222942eded5a3cc388ce23421bd195, not mirrored). The LaMa file is
  `lama-manga.onnx` (sha256 50a1abae0d73bd46d08eae36c8590cd59ad09029494c9698702b050ef00b0100).
- `cargo test --workspace` overwrites `target/debug/panel-ocr` with a non-onnx build; use a copied onnx build for real runs
  (`docs/COOKBOOK.md` section 11).

## 2. Stream B in one paragraph, and where each result lives
Free text outside speech balloons (SFX, signs, credits) is left un-cleaned by the router (§16.59 default) because the existing
cleaning damages art there. Three cheap attempts to clean it did not beat the current LaMa path by their pre-registered rules:
mask growth/refine (WORKSTATE (20)), the AOT-GAN inpainter (22), a fine-tune pilot on synthetic lettering (24). An objective
check on held-out synthetic text (26) showed the fine-tune did learn (L1 -0.91 vs its init, tied with LaMa), so the human-test
null is most likely the test (a proxy mask that leaves baseline-missed lettering in every arm; grader noise ~9 regions on a 5-region
gate) plus the synthetic-vs-real lettering gap. Entries (23)-(26) hold protocols with numbers; `docs/20261207_panel-ocr_stream-b_dataset-requirements_v01.md`
is the dataset proposal; `docs/20261205_panel-ocr_stream-b_research-note_v01.md` the research note. Pilot tooling is in
`tools/stream_b_pilot/` (harness copies in `harness/` are reference only: they hard-code the old scratchpad paths).

## 3. The next work: Qwen image-edit test (maintainer's request; no protocol is ratified yet)
Agreed shape (proposed by the previous session, accepted by the maintainer in outline, not pre-registered):
1. The maintainer supplies comic pages (target about 30 pages, 6+ titles, random third-party pages for fine-tuning; at least ~10 pages
   reserved for evaluation; split BY PAGE, eval pages never trained on). The count and delivery method were asked and NOT answered.
2. Detect text with the project's detector + router (non-balloon blocks), cut ~768 px windows with exact masks and a manifest.
3. Run local Qwen image-edit on the windows (fixed prompt, fixed seed, one pass, no cherry-picking). The maintainer's runtime
   (ComfyUI vs diffusers) and VRAM were asked and NOT answered. Composite the result back ONLY inside the dilated mask.
4. Arms for blind human grading with the frozen rubric (none/minor/major damage + `text_left` none/faint/readable, 3 graders, median):
   B = the pipeline's own cleaning WITHOUT the router (`_v01` profile; with `_v02` these regions are deliberately left alone),
   F = the fine-tuned AOT (`G_8000.ckpt`, the maintainer has it; sha256 of the re-zipped file in (24)), Q = Qwen. Qwen is an
   extra ARM to find the ceiling; it is NOT ground truth for scoring the others.
5. Register the decision rule BEFORE grading (WORKSTATE entry), as in (21)/(23)/(25). Only after that, optionally: QC'd Qwen-cleaned
   crops become clean art for new synthetic pairs (dataset path).
Cautions carried over: B's major count moved 10 -> 19 -> 14 between layouts on the same regions (noise ~9), so an effect under ~9
regions on ~100 is not evidence; re-grade B in the same layout as any new arm; check the Qwen build's licence terms for using outputs
to train models (not checked); the previous session did not look at the actual Qwen build.

## 4. What is NOT in git (lost with the cloud session's scratch; rebuild only if needed)
The 102-region pool (`pool.json`) and its page sets, all graders' result files, the tiles package (about 3,300 text-free webtoon tiles
extracted from the first 2.5 GB of `Vasyanator2/cleaned_webtoon_dataset`), the extracted dataset, `inpainting.ckpt`/AOT files. The
maintainer holds the package zip, `G_8000.ckpt` and `train_log.txt`. Nothing here is needed for the Qwen step, which uses new pages.
Out-of-tree sources, for reference: AOT weights `ogkalu/aot-inpainting` commit 42ffc84ff1bd46dd95f1c5a41e83ee7e98f39189 (MIT per its
page), architecture from `zyddnys/manga-image-translator` commit 89d7a8ead7fc6f9b21236a6c51d3854ccfe0acbf (GPL-3.0 repo; never copy it into this repo).

## 5. Open items not about Stream B (from WORKSTATE (17), none started)
A human derivation review of the E01P01 literals if CLAUDE.md's rule covers them; the `DEVIATION(34)` comment at `BalloonRouterMode`;
code/test comments still saying "pending ratification"; the `test-onnx` comment in `.github/workflows/ci.yml`; a CHANGELOG `[Unreleased]`
line (currently empty); a NOTICE/licence check before a release; measuring the router on manga before recommending it there; floating
thought text with no balloon (likely left un-cleaned by the router, unmeasured); pages at scale != 1.0 and split strips (unmeasured).

## 6. Working agreements in force
Vietnamese with the maintainer; ask clarifying questions when a choice is the maintainer's; no secrets in chat (a request for the Kaggle
credential failed in the cloud session, which was too long; none was ever stored); export file names `YYYYMMDD_[domain]_[topic]_[detail]_vNN`;
commit and push to the dev branch only, merge to `main` only on explicit request; the maintainer pushes tags; right-size the pipeline
(CLAUDE.md); the North Star filter was dropped for this project at the maintainer's request.
