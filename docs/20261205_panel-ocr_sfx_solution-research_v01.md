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
