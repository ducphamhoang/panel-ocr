# Balloon router: design proposal (v01, 2026-12-05) - PROPOSAL ONLY, not ratified, no code written

Status: Spec-sensitive (new optional model entry, new profile key, new stage before masking). Nothing here is normative until the
maintainer gives a go and the pipeline in `CLAUDE.md` is followed (joint plan, frozen tests first, fresh-reader on any spec
transcription, full verification bar). Evidence: `docs/WORKSTATE.md` entries (11)-(13) and
`docs/20261205_panel-ocr_sfx_solution-research_v01.md`.

## Goal in one line
Clean text inside speech/thought balloons and caption boxes (Stream A) cleanly and without misses, and stop damaging text that is
not in a balloon (SFX, signs, credits) by leaving it untouched.

## What the evidence supports (measured, one artist, English, v1.7.1)
- Among 161 balloon regions: major damage B0 4 (2.5 %), P2 1 (0.6 %), P1 0; readable text left B0 2, P2 4, P1 18.
- Among 39 non-balloon regions: major B0 15 (38.5 %), P2 3 (7.7 %), P1 0 (P1 leaves 97 % untouched, P2 77 %).
- Balloon text never reached: of 198 `text_bubble` detections (score >= 0.5) on the 49 pages, 0 were balloons left unchanged by B0
  (the one unchanged detection was a stamp).
- Recommended policy: **P2 (lenient)**: drop a block only if it overlaps a `text_free` detection by >= 50 % of its area and more than
  any `text_bubble` detection. P1 (strict) misses the "not above 10 % of balloons untouched" aid (10.6 %) and leaves 18 readable.

## Proposed design (smallest that fits)
1. **Model entry:** `balloon-text-router` = `detector.onnx` of `ogkalu/comic-text-and-bubble-detector` (Apache-2.0 on its page; 168,481,531 B,
   sha256 `065744e9...bd195`, commit 16e8a622...). `Requirement::Optional`, same pattern as `LATIN_OCR_*` (`models download
   --include-optional`). Hosting: pin the Hugging Face commit URL, or mirror the file in the project's own HF repo (needs the maintainer).
2. **Profile key (off by default):** `[text_detector] balloon_router = "off" | "lenient"` (a strict mode is not offered: it failed the aid).
   Default `"off"` keeps every existing result byte-identical; the recommended profile may turn it on only after a separate decision.
3. **Stage:** after text detection, before masking: run the router model once per page (640x640 RGB, /255, `orig_target_sizes` [[W,H]]);
   per block compute tb/tf as in WORKSTATE (11); drop blocks per P2; dropped blocks are not masked, denoised or inpainted, and are listed
   in the per-page report as `skipped_not_balloon` (so nothing disappears silently).
4. **Failure behaviour:** model missing while the key is on = a clear error naming `models download --include-optional` (no silent
   fallback, same stance as the Required-model rule); a page where the model returns nothing = keep all blocks (the lenient rule).
5. **Cost:** about 0.6-0.8 s per 1200 px page on CPU (measured with onnxruntime 1.32 outside the repo); +168 MB on disk when enabled.

## Tests to freeze before any implementation (each tied to a measured claim)
- Policy unit tests on synthetic detections: block inside `text_bubble` kept; inside `text_free` only dropped; tie and no-detection kept; thresholds at 0.5/0.3 boundaries.
- Router off = byte-identical output to the current pipeline on an existing frozen fixture.
- Missing optional model with the key on = the named error; key off = no model read.
- `skipped_not_balloon` appears in the report with the dropped block's box.
- Recorded-fixture rule: a recorded detector output used by a test needs the provenance/digest entry required for `tests/fixtures/recorded/`.

## Open decisions for the maintainer (not mine to take)
1. Mirror the model file in the project's own repo, or pin the upstream commit URL?
2. Should the `recommended` profile enable it, or only a new profile / explicit opt-in? (Measured only on Pepper&Carrot English; manga and
   printed books untested - `aged-print` should probably stay off.)
3. Accept that 77 % of non-balloon regions stay un-cleaned under P2 (the user must clean SFX by hand until Stream B exists)?
4. Tier: this is Spec-sensitive; confirm the full pipeline, or say which steps to drop.

## Not covered
- Manga and printed/aged books; other artists; the Rust implementation itself (validation used an emulation that edits cached raw blocks).
- Text no detector ever finds (both our detector and the router could share a blind spot); measured only as: no unchanged `text_bubble` detection that was a balloon.
- SFX removal (Stream B) - separate note.
