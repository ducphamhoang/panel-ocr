# Stream B (text that is not in a balloon): research note v01, 2026-12-05

Status: **research only. Nothing was run or measured for this note, no code changed.** Third-party facts come from search
summaries of public pages read 2026-12-05 and were not opened or re-run here; anything marked *unverified* must be checked
on the source before it is relied on. Our own numbers are from `docs/WORKSTATE.md` (11)-(17) and
`docs/20261205_panel-ocr_sfx_solution-research_v01.md`.

## What Stream B has to solve (our own evidence)
The router (§16.59) only decides what NOT to clean. Removing free text (SFX, signs, credits, floating thoughts) is two problems:
1. **Mask precision.** On the v01 digital sample, 9 of the 12 major failures were leftover SFX lettering (WORKSTATE (5)-(6)); our
   text mask is a coarse detector mask and stylised glyphs (thick strokes, outlines, effects) are not fully inside it. A better
   inpainting model cannot remove letters the mask does not cover.
2. **Inpainting over busy art.** Where the mask is right, LaMa-style fill over screentone, gradients or line art leaves smears or
   invented strokes (items 127, 134 of the v01 sample).
Baseline to beat, measured: among the 39 "other" regions (neither in a balloon nor in a caption box), major damage 15 (38.5 %) without
routing; with routing 30 of 39 are left untouched and 3 are major (WORKSTATE (12), one artist, English, emulation).
Not measured at all: floating thought text with no balloon (manga/webtoon style) - the router will likely treat it as free text and
leave it (WORKSTATE (17) chat, the maintainer's own point); and manga.

## Mask precision: what exists
- Our detector has no stroke-level mask for stylised text. Literature on text removal reports that finer, tighter masks give better
  erasing and preserve more background, and that removal quality is sensitive to mask-profile perturbation (arXiv 2504.04687 and a
  2025 mask-perturbation paper found by search; *not opened*).
- Datasets: COO (comic onomatopoeia, polygons on Manga109; academic licence) gives boxes/polygons, **not** pixel strokes. WAS
  (artistic text segmentation, arXiv 2408.00106) provides stylised-text masks for non-comic artistic text: *unverified* usefulness for SFX.
- Cheapest idea that needs no new model: grow or refine the mask for blocks the router sends to Stream B only (an annotation-style
  refinement of the existing mask), then measure leftover letters with the same rubric. This is a hypothesis, untested.

## Inpainting candidates (all unmeasured here)
| Candidate | Why it is relevant | Licence / provenance (as reported) | Cost on our hardware |
|---|---|---|---|
| Current `lama-manga.onnx` (registry) | already a manga-oriented LaMa; the baseline | see the registry entry and `docs/` model notes; **not re-checked here** | measured in earlier work (CPU) |
| Manga-specific inpainting (Xie et al., SIGGRAPH 2021, `msxie92/MangaInpainting`) | splits structure (lines) and screentone (ScreenVAE) inpainting; designed for manga | repo says most manga training images are copyrighted and recommends restored Manga109; code licence *unverified* | two-stage model, likely slower; no ONNX known |
| Comic inpainting papers (Tex Willer western-comics adaptation, Visual Computer 2024; an ICONIP 2024 dual-stream paper with a dataset/code link) | trained on comic masks including sound effects | *unverified* (papers found by search, not opened) | unknown |
| Diffusion text removal (DiffSTR, training-free removers) and FLUX-based editors (FLUX-Text is for editing, not removal) | handle large busy regions | FLUX family licences are restrictive for some variants: *unverified*; diffusion with an empty prompt is reported to hallucinate text (OmniText) | GPU class; unrealistic on 4 CPU cores |
No dedicated sound-effect-removal model or benchmark was found (COO is detection/recognition only).

## Fine-tuning an inpainting model for manga: the maintainer's idea, assessed
Opinion (mine, for the maintainer to accept or reject): **worth a small, measured pilot, not a commitment.**
- **Dataset by "before/after from image-editing models": not recommended as the ground truth.** An editor's output is a pseudo-label:
  the fine-tuned model would learn that editor's artifacts and its failures on exactly the busy-art cases we care about, and we could
  not tell "better than LaMa" from "closer to the editor". Use editors only to *filter or pre-screen*, not to define the target.
- **Recommended recipe (standard in the literature):** take *clean* pages (the target is the real art) and **paste synthetic lettering on
  top** (fonts, outlines, effects, SFX-style warps), so the pair is (page with text, original clean page) with a known pixel-exact mask.
  The text-in-manga paper generated synthetic pairs from filtered Danbooru2019 this way, and the 2025 OTR benchmark synthesises overlay
  text for removal (both found by search, *not opened*).
- **Where clean art comes from is the real problem (licence):** Manga109 and the "cleaned webtoon dataset" (full strips with text-free
  versions and masks) are reported as non-commercial research only: they could train a research model but **not a shipped default**.
  Pepper&Carrot (CC BY 4.0) is licence-friendly but it is **our evaluation set** and one artist: training on it would invalidate
  the measurements. A shippable route needs openly licensed clean art with several styles (to be found; *unverified*).
- **Compute and team reality:** this environment has 4 CPU cores and no GPU; a LaMa fine-tune needs GPU-hours (order of days on one
  consumer GPU for a small run - *unmeasured estimate*), a licence-clean dataset and a held-out evaluation. For a 4-person team it
  is a multi-week side project with a real chance of no gain over `lama-manga`. A pilot should be bounded: a few hundred synthetic
  pairs, a short fine-tune, then the blind rubric below against the current model on held-out real SFX regions.

## Proposed rubric for Stream B (to freeze before any measurement)
Same none/minor/major damage scale as the frozen digital rubric, plus **leftover-lettering** as its own grade (the main failure mode):
`text_left`: none / faint / readable, graded on the region's original-vs-result pair by 3 blind graders (median), regions drawn
with a fixed seed from the router's `skipped_not_balloon` rows. A candidate is "better" only if, on the same regions, major damage
and readable-text-left are both no worse than the current pipeline and at least one is lower, with Wilson intervals reported;
partial removal counts as worse than no removal (the v01 evidence). Pre-register thresholds before running.

## Default until something is measured
Leave free text untouched (what §16.59 does). Do not ship an SFX remover that has not beaten "leave it" on this rubric.

## Smallest next steps (each needs a go; none needs the full finetune)
1. (hours, no GPU) Build the regions set: the 39 "other" regions plus new ones; freeze the rubric and a pre-registered rule.
2. (a day) Test the mask hypothesis: refined/grown mask for routed-out blocks with the current LaMa, graded with the rubric.
3. (a day, if licences allow) Run one off-the-shelf comic/manga inpainting candidate from the table on the same regions, out of tree.
4. Only if 2-3 fail to beat "leave it": decide on the bounded fine-tune pilot above, with a licence-clean clean-art source first.

## Sources (found by search, summaries only)
- [Unconstrained Text Detection in Manga (synthetic pairs from Danbooru2019)](https://arxiv.org/pdf/2010.03997)
- [OTR: Synthesizing Overlay Text Dataset for Text Removal](https://arxiv.org/pdf/2510.02787)
- [cleaned webtoon dataset (Hugging Face, non-commercial per the page summary)](https://huggingface.co/datasets/Vasyanator2/cleaned_webtoon_dataset)
- [MangaInpainting (Xie et al., SIGGRAPH 2021)](https://github.com/msxie92/MangaInpainting/blob/main/README.md)
- [COO: Comic Onomatopoeia dataset](https://arxiv.org/pdf/2207.04675)
- [WAS: artistic text segmentation](https://arxiv.org/pdf/2408.00106)
- [Comic localisation with inpainting (Visual Computer 2024)](https://link.springer.com/article/10.1007/s00371-024-03440-0)
- [DiffSTR](https://ar5iv.labs.arxiv.org/html/2410.21721), [OmniText](https://arxiv.org/html/2510.24093), [FLUX-Text](https://arxiv.org/html/2505.03329v4)
