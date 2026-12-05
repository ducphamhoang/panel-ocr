# SFX (sound-effect lettering): what exists, what it would take (research note v01, 2026-12-05)

Status: **research only. Nothing measured on this repo's pipeline, no code changed.** Everything below about third-party
models comes from their public pages (read 2026-12-05) and was not re-run here; items marked *unverified* are claims I
could not confirm from the pages.

## Why this is a separate pipeline (measured, our own data)

- Our text detector (`comictextdetector.pt.onnx`) gives boxes and a text mask with **no class**: it cannot say "this is SFX".
- On the v01 digital sample, 18 of 160 regions were SFX-only (both blind taggers) and **9 of those 18 were graded major**:
  partial removal over busy art is worse than leaving the SFX or removing it completely (items 127, 134: letters left,
  smeared). See `docs/WORKSTATE.md`, entries of 2026-12-05.
- On the v02 fresh set the non-balloon majors were mostly signs, a cover plate and banners, not only SFX: the same
  "text with no balloon around it" family.

## Candidates found

| Candidate | What it gives | Licence (as stated on the page) | Notes |
|---|---|---|---|
| `ogkalu/comic-text-and-bubble-detector` (Hugging Face) | RT-DETR-v2 r50vd, 42.9 M params, about 11 k manga/webtoon/manhua/**western comic** images; classes `bubble`, `text_bubble` (text inside bubbles), `text_free` (text **outside** bubbles) | Apache-2.0 | No SFX class, but `text_free` is exactly our "balloon vs other" split. Page carries an ONNX tag; **ONNX file name/size/IO not stated (unverified)**. Training size 640. No metrics on the page. |
| `DevilishDaoSaint/koharu-layout-rfdetr` (ONNX export of mayocream's koharu layout model) | RF-DETR 2XL, one ONNX file, 136,227,882 B, input [1,3,768,768]; classes `text`, **`onomatopoeia`**, `bubble`, `panel`, `background` | metadata "other"; card says usage must follow **Manga109 academic / non-commercial** terms | Has a real SFX class, but trained on Manga109 segmentation (Japanese manga): Western comics unknown; licence blocks shipping it as a default. |
| `mnemic/comic_speechbubble_yolov8` | YOLOv8 detecting speech bubbles **and sound effects** | page text: Marvel-derived training data, not for commercial use (as reported by the search summary; page not opened by me) | Licence-poor. |
| COO (Comic Onomatopoeia dataset, ECCV 2022, `ku21fan/COO-Comic-Onomatopoeia`) | Onomatopoeia polygons on Manga109 pages for detection/recognition | academic; asks for citation | An evaluation resource, not a removal model. |
| Deep Manga Translator | lists "separating text segmentation between sfx and actual text" as a feature | not checked | *unverified how it works.* |

No dedicated SFX-**removal** model or removal benchmark turned up. Removal itself would still be an inpainting problem
on busy art (our LaMa fill), so detection is the cheap half and removal quality is the unknown half.

## The cheapest design that fits "optional, most users do not care"

1. **Default stays as is** (nothing changes for users who never enable it).
2. **Optional model entry**, same pattern as the Latin OCR models (`Requirement::Optional`, `models download
   --include-optional`): a bubble/free-text detector (the Apache-2.0 candidate first).
3. **Policy, off by default, a profile key:** for each detected text box, if it is not inside any `bubble`
   (or the model labels it `text_free`), then either (a) leave it untouched, or (b) hand it to a separate SFX path.
   Option (a) needs no new inpainting work and would also avoid the signs/banners/cover failures seen in v02; its cost is
   that free text (including SFX and signs a translator wants removed) stays uncleaned.
4. The maintainer's own idea (compare OCR output against balloon detection) is a second signal; it needs a measured
   test before it is trusted, because OCR confidence on stylised lettering is low in both directions.

## Smallest next step (about a day, out of tree, no repo change; needs a go)

- Download the Apache-2.0 detector, confirm it has a usable ONNX export and its real file size and licence file.
- Run it on the 82 + 70 Pepper&Carrot pages already processed (scratch), compare its `text_free` / `text_bubble` call
  against the 200 + 200 regions the blind model-taggers labelled "other"/"balloon". Caveat: those labels are model
  judgments, not ground truth; a human spot check of the disagreements is the honest control.
- Decide only then whether policy (a) is worth a spec entry.

## Not covered / open

- Manga (Japanese) behaviour of any of this; Western-comic coverage of the koharu model.
- Whether the maintainer's workflow ever wants SFX removed (it decides between policy (a) and a removal path).
- Licences were read from model cards, not from the licence files in the repositories.

## Check results (2026-12-05, same day; out of tree, scratch scripts, nothing committed but this note)

**What was run.** `ogkalu/comic-text-and-bubble-detector` at commit `16e8a622f91fabc6b5b65c96d32d1183f8843546`, licence
Apache-2.0 on the model page. Files listed by the Hugging Face API: `detector.onnx` 168,481,531 B (sha256
`065744e91c0594ad8663aa8b870ce3fb27222942eded5a3cc388ce23421bd195`), `detector_int8.onnx` 43,838,857 B,
`detector-v4-s_int8.onnx` 11,120,765 B (the two int8 files were NOT tested), `model.safetensors` 171,543,900 B. The fp32 ONNX
takes `images` [N,3,H,W] (RGB, resized to 640x640, scaled by 1/255, **no** mean/std normalisation, per its preprocessor config)
and `orig_target_sizes` [N,2] given as **[[W, H]]**; it returns `labels`, `boxes` (already in original-page pixels) and
`scores`. CPU time with onnxruntime 1.32: about 0.6-0.8 s per 1200-px page (45 s for 70 pages, 30 s for 39 pages).

**Test 1 - does its class call agree with our blind taggers? (200 regions of the v03 fresh set, `c2f`).** The region's class is the
detection (score >= 0.5 for `text_bubble`, >= 0.3 for `text_free`) that covers at least half of the region's box.

| tagger label (v03) | model: balloon | model: text_free | model sees nothing |
|---|---|---|---|
| balloon (143) | 137 | 3 | 3 |
| other, both taggers (45) | 2 | 28 | 15 |
| split between taggers (12) | 6 | 3 | 3 |

(The 0.3 score for `text_free` is a post-hoc variant chosen after a first run with 0.5 for both classes, which gave "other"
recall 0.53 because 5 of the missed regions had a `text_free` score between 0.3 and 0.5. With 0.5 for both: "other"
precision 0.92, recall 0.53, balloon recall 0.99.) The 15 "other" regions the model sees nothing in are mostly credits, logos
and score digits near the page edge; the model does not call them text at all. Tagger labels are model judgments, not ground
truth; the disagreement cases were not spot-checked by a person.

**Test 2 - what would "touch only text the model calls `text_bubble`" have avoided? (damage grades already on file).** Damage is the
median of three blind graders on the unchanged v1.7.1 pipeline; "skipped" regions are ASSUMED undamaged (nothing was re-run with
a skip), so this is an upper bound on the benefit, not a measurement of it.

| set | regions | kept (model: balloon) | major in kept | skipped | major in skipped |
|---|---|---|---|---|---|
| v01 digital, all kinds of text (`c2d`) | 160 | 122 | 1 (0.8 %) | 38 | 11 of the 12 majors |
| v03 fresh, balloon-tagged only (`c2f`) | 155 | 143 | 0 | 12 | all 3 majors (50, 55, 120) |

On v01 the 38 skipped regions contain all 18 regions both SFX-taggers called SFX (none leaked into "kept") and 20 other regions
the same taggers called dialogue (credits, signs, banners and similar). **Cost:** those 20 regions' text would stay on the page
(12.5 % of v01's regions); the 12 skipped regions of v03 are balloon-tagged text the user would have wanted cleaned (about 8 %).

**What this does and does not show.**
- It shows the detector is a usable "is this text inside a bubble" signal on Pepper&Carrot-style pages, at a licence that
  allows shipping, with a cheap ONNX file, and that a leave-the-rest policy would, by this accounting, have avoided almost all
  of the major damage seen so far (11 of 12 on v01; 3 of 3 on v03).
- It does NOT show the policy works in the pipeline: the avoided damage assumes untouched regions stay clean, the kept
  regions' results could shift, and nothing was re-run end to end. Both sets are one artist, one tool version, English; v01
  is the set the ideas were formed on, so it is not independent evidence; the score thresholds (0.5 / 0.3) were fixed after
  looking at v03 and applied unchanged to v01. Printed/aged books, manga and other digital styles were not tested.
- It leaves the SFX-removal question untouched: this only decides what NOT to clean. SFX removal remains an unsolved
  inpainting problem with no dedicated model found.

**Suggested next steps (each needs a go).** (1) End-to-end test: add the model as an optional detector stage that drops
non-`text_bubble` boxes before masking, run on the same pages, regrade a sample blind; (2) a different digital style and one
manga set before any default changes; (3) decide whether the 8-12 % of balloon text lost to "model sees nothing/free" is
acceptable or needs a lower-threshold fallback. The spec impact (a new optional model entry, a new profile key, a new stage
before masking) makes this Spec-sensitive.
