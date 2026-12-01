# Latin-script OCR for the translation step — experiment log and decision sheet (v01, 2026-11-29)

Why this exists: the port's only OCR is manga-ocr (Japanese). The maintainer will translate English and Spanish comics, so a Latin OCR is needed that reads text from boxes the pipeline already detects. This file is the single place that records what was tried, with numbers, so the choice can be made without re-reading the session. It is evidence, not a spec: nothing here is ratified and no product code changed.

## 1. Decision

**Maintainer decision 2026-11-29: option A** (PP-OCRv5 Latin recogniser + PP-OCRv3 mobile line detector through `ort`); not started, see §7. The original question follows.

Pick the Latin OCR route to build (or defer it). Candidates and their measured standing are in §4 and §5; the options are in §6.

## 2. Experiments run (all out-of-tree; scripts and per-crop results in `docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/`)

| ID | What | Inputs | Headline result | Main caveat |
|---|---|---|---|---|
| E0 | Web survey of candidates (subagent, no downloads) | licences, ONNX routes, sizes | Shortlist: PP-OCRv5 Latin recogniser through `ort`; Tesseract 5 as baseline. EasyOCR / docTR / TrOCR / Florence-2 dropped (weight licence unclear, no ONNX route found, or too heavy for CPU) | Page summaries, several items UNVERIFIED; no published comic benchmark found |
| E1 | PP-OCRv5 Latin vs Tesseract 5, naive line splitter | 31 hand-read crops from 3 pages | PP: clean digital lettering 0.2 % CER (ES) but 88 % on tilted hand lettering; Tesseract 1.3–1.5 % / 37 % | The 88 % was the naive splitter (5 empty outputs), not the model |
| E2 | Same, with proper line boxes: Tesseract's own line boxes, CRAFT word boxes grouped into lines | 54 crops from 6 pages | PP + Tesseract lines **7.0 %**, PP + CRAFT lines 10.9 %, Tesseract alone 10.5 %, naive splitter 50.9 % | Best variant still needs Tesseract at run time. First run scored 100 % because of a harness bug (missing `configs/`), fixed and rerun |
| E3 | PP-OCR's own ONNX text-line detector (DB) as the line source: v5 server (88 MB) and v3 mobile (2.4 MB) | same 54 crops | **v3 mobile: 6.6 %** (best of all); v5 server 12.1 % and 5× slower | Parameters fixed before the run; DB post-processing is my own simplified version (axis-aligned boxes) |
| E4 | Sensitivity of E3 to scale / unclip / threshold (6 settings) | same 54 crops | v3 mobile 3.5–7.1 % in every setting; v5 server 9.4–12.9 % | Run after seeing E3 on the same crops (not a held-out test) |
| E5 | Samples and pipeline run (cleaning, not OCR) | 16 round-3 pages | Cleaning works on modern and 1950s dialogue; fails on *Little Nemo* 1905 (tiny text) | By eye, thumbnails |

Reference transcriptions (ground truth) are my own reading of the crops, one reader; punctuation on 2–3 crops uncertain; SFX ("Clap"), clipped and ambiguous crops excluded. Crops come from six pages: *Pepper&Carrot* ep. 06 EN p4/p5 and ES p4 (CC BY 4.0, David Revoy), *Grandes Detectives* 023 ES p4/p9 and *Red Sun* (BusterBrown005) EN p4 (public domain / CC BY asserted by the uploader on archive.org). CER = edit distance / reference characters, case-insensitive, hyphen line-breaks joined.

## 3. Setup facts (to reproduce)

- Recogniser: `monkt/paddleocr-onnx` `languages/latin/rec.onnx` (PP-OCRv5 latin mobile, 7.9 MB, sha256 `614ffc2d6d3902d360fad7f1b0dd455ee45e877069d14c4e51a99dc4ef144409`), `dict.txt` (502 lines; contains ¿ ¡ á é í ó ú ñ and capitals; charset = blank + dict + space = 504 classes). Input height is **48** (the model's `config.json` says 32). Preprocess: BGR, (x/255 − 0.5)/0.5, width = 48·w/h; CTC greedy decode.
- Line detector: `monkt/paddleocr-onnx` `detection/v3/det.onnx` (PP-OCRv3 mobile det, 2.4 MB, sha256 `ee40e80071ba3a320d4efda75f3e22047a7d049e9bf7bcaaf9daea23fc21b935`) and `detection/v5/det.onnx` (PP-OCRv5 server det, 88 MB, sha256 `61824840edf6e74581898930b8091b1b2318f4b2705a2e8a40ad3de7ac480133`). Pre: pad 16 px white, scale ×2 (≤960), round to multiples of 32, BGR with ImageNet mean/std. Post: probability map > 0.3, contours, score ≥ 0.6, unclip 1.5, axis-aligned boxes sorted by (y, x).
- Tesseract 5.3.4 (Ubuntu), `tessdata_fast` `eng`/`spa` (the distro data gave byte-identical output), `--psm 6`. onnxruntime 1.32 on CPU. All models are community ONNX conversions of PaddleOCR weights (Apache-2.0 stated on the Hugging Face card); provenance of the conversion is unverified.

## 4. Main-run results, CER (letters + digits only, %; lower is better)

| Crop set | PP naive lines | PP + Tesseract lines | PP + CRAFT lines | PP + DB v5 server | **PP + DB v3 mobile** | Tesseract alone |
|---|---:|---:|---:|---:|---:|---:|
| Pepper&Carrot EN p4 | 4.0 | 0.0 | 0.0 | 0.0 | **0.0** | 1.5 |
| Pepper&Carrot ES p4 | 0.2 | 0.9 | 0.2 | 0.7 | **1.1** | 1.3 |
| Pepper&Carrot EN p5 | 0.3 | 0.0 | 0.0 | 0.3 | **0.0** | 0.6 |
| Grandes Detectives p4 (tilted hand lettering) | 88.4 | 23.5 | 37.7 | 17.1 | **29.3** | 37.4 |
| Grandes Detectives p9 | 79.3 | 16.3 | 39.4 | 25.1 | **27.6** | 36.9 |
| Red Sun p4 (all caps) | 98.6 | 7.3 | 8.2 | 23.7 | **0.8** | 6.0 |
| **All 54 crops** | 50.9 | 7.0 | 10.9 | 12.1 | **6.6** | 10.5 |

Time for the 54 crops (CPU, includes everything but model loading): PP alone ≈ 1.7 s; + Tesseract lines 9.0 s; + DB v3 mobile 4.6 s; + DB v5 server 21.9 s; Tesseract alone 6.9 s. Not measured inside the real pipeline.

Sensitivity of E3 (letters + digits, all 54 crops, %; main setting = scale 2, unclip 1.5, threshold 0.3):

| Setting | DB v3 mobile | DB v5 server |
|---|---:|---:|
| main | 6.6 | 12.1 |
| scale 1 | 4.6 | 9.4 |
| scale 3 | 3.5 | 10.7 |
| unclip 1.0 | 6.1 | 11.5 |
| unclip 2.0 | 7.1 | 12.9 |
| threshold 0.2 | 6.6 | 12.0 |
| threshold 0.4 | 6.1 | 12.2 |

## 5. What the evidence supports

- PP-OCRv5 Latin reads clean digital lettering very well (≤ 1.1 % CER on 3 sets, including Spanish accents and ¿ ¡), and is at least as good as Tesseract everywhere measured once it is given proper line boxes.
- The weak spot is tilted hand lettering (*Grandes Detectives*, 16–29 %): large in absolute terms for every variant; Tesseract alone is worse (37 %).
- The Tesseract-free combination **PP-OCRv5 Latin recogniser + PP-OCRv3 mobile line detector** (about 10 MB of models, no Python, both ONNX) matched or beat every variant that used Tesseract, and beat Tesseract alone (6.6 vs 10.5 %). The server-size v5 detector was worse here and much slower.
- Not established: anything about other fonts, handwriting, other Latin languages, bigger test sets, text in the real pipeline's crop quality, GPU, or throughput. One reader made the reference; the sensitivity grid was run on the same crops after seeing the main result, so the best grid cell (3.5 %) must not be quoted as the expected performance.

## 6. Options

| Option | What it means | For | Against |
|---|---|---|---|
| A. PP-OCRv5 Latin rec + PP-OCRv3 mobile det, via `ort` | Port the DB post-processing (contours, score, unclip) and CTC decode to Rust; two small ONNX files | Best measured accuracy; no Python/C dependency; fits "everything through ort"; ~10 MB | Community ONNX conversion (verify or re-convert from official weights); weak on tilted hand lettering; own post-processing code to write and test |
| B. Tesseract 5 only | FFI to libtesseract, `--psm 6` per box | Already a deferred v1.5 item in the spec; handles layout; Spanish out of the box | Measured worse than A on all six crop sets (e.g. Red Sun 6.0 vs 0.8, Grandes Detectives 37 vs 28–29, Pepper&Carrot ES 1.3 vs 1.1); native C dependency; breaks "all ort" |
| C. A for clean lettering, Tesseract as fallback | Run both, pick by confidence | Possibly best on tilted lettering | Two engines to maintain; no evidence yet that a fallback helps |
| D. Defer | Wait for the real translation material first | No wasted work if Latin comics turn out rare | Translation step stays blocked |

## 7. Suggested next steps if A is chosen (not started)

1. Re-run E3 on a held-out set (new pages, new reader) before trusting the numbers.
2. Verify the models' provenance: convert the official PaddleOCR v3 mobile det and v5 Latin rec weights ourselves and compare outputs bit-for-bit or within tolerance against the community files.
3. Spec work: this is a new OCR stage path (Spec-sensitive tier in CLAUDE.md terms) — a plan, test freeze, and ratification would be needed before implementation.
EOF
echo done
## 8. Acceptance criteria for option A, to be fixed BEFORE the held-out run (PROPOSED 2026-11-29; the numbers are proposals, not ratified — the maintainer confirms or changes them first)

Why: the dev results (§4–§5) are one reader, 54 crops, and a grid read after the fact. A fixed default for end users must be chosen once, and judged on pages that played no part in choosing it.

**8.1 Procedure**
1. *Dev set* = the 54 crops above. *Held-out set* = new pages never viewed during tuning: at least 3 pages per language (EN, ES), at least 100 crops in total, at least 3 lettering styles (clean digital, printed caption, hand-lettered), and a reference transcription made by someone other than whoever set the parameters (a second reader if possible; otherwise a reader who has not seen any engine output).
2. Select the default parameters on the dev set only, **separately for each candidate detector** (the grid of §4 for v3 mobile and v5 server; the v5 server run in §4 used the settings fixed for v3, so its result is not a fair verdict on it). Freeze the chosen values in a committed file before any held-out scoring.
3. Score the held-out set once with the frozen values. If any threshold in 8.2 is changed after seeing held-out results, that held-out set is spent and a new one must be collected.

**8.2 Gates (all measured on the held-out set; CER = edit distance / reference characters, letters + digits, case-insensitive, characters pooled)**

| # | Gate | Proposed threshold | Dev reference |
|---|---|---|---|
| G1 | Overall CER of A | ≤ 8 % | 6.6 % |
| G2 | A vs Tesseract 5 alone (`--psm 6`, same crops) | A better overall by ≥ 2 points, and not worse by > 2 points on any single style | 3.9 points better; better on all 6 sets |
| G3 | Clean digital lettering (style subset) | ≤ 2 % | ≤ 1.1 % |
| G4 | Hand-lettered / tilted lettering | **reported, not gating** (known weak point) | 28–29 % |
| G5 | Robustness: re-score with each of six one-step perturbations (scale ×1 and ×3, unclip 1.0 and 2.0, threshold 0.2 and 0.4) | overall CER ≤ 1.5 × the frozen-setting value in every perturbation, and no single style worse by > 10 points | 3.5–7.1 % vs 6.6 % |
| G6 | Empty-output rate (crops with reference text where A returns nothing) | ≤ 2 % of crops | 0 of 54 for A (the naive splitter had 5) |
| G7 | Speed (detector + recogniser, one box, CPU, one thread, inside the real pipeline) | median ≤ 0.3 s per box | about 0.12 s per crop outside the pipeline |
| G8 | Model provenance: official PaddleOCR v3 mobile det and v5 Latin rec weights converted by us, compared with the community files | same decoded text on ≥ 99 % of held-out lines; licence of each weight file confirmed from the official repository in writing | not done |

**8.3 Conditional additions (adopted only if they pass their own test)**
- *Scale normalisation by text height* (instead of one fixed scale): adopt only if it cuts the worst-case CER across the six G5 perturbations by ≥ 25 % without raising the frozen-setting CER by more than 0.5 points.
- *Confidence-based re-run* (lower CTC confidence or an unusual line count triggers a second pass at another scale): adopt only if overall held-out CER improves by ≥ 1 point and G7 still holds.
- *Two-scale detection merge* and a *careful-check mode* (opt-in, off by default): no gate; reported with their cost.

**8.4 Outcomes**
- All gates G1–G3, G5–G8 pass: proceed to plan, test freeze and ratification (Spec-sensitive).
- G1, G2 or G5 fail: do not build; reconsider option C (Tesseract as a fallback) or collect more data.
- Only G8 fails (provenance or licence): fix the source of the models first; accuracy results stand.

## 9. Held-out results (run once, 2026-11-29, with the parameters frozen in `heldout_frozen_v01.json`, committed before any reference existed: commit `9ca8ce2`)

Set: 19 pages from sources not used for the dev crops; 131 crops (≈66 EN, ≈65 ES; seeded cap of 10 per page). Two independent readers (Opus and Sonnet), neither shown any engine output; reader B read mostly from reduced contact sheets and said so. A crop is scored only if both mark it "text" and agree within 2 %: **99 of 131 scored**. The 32 excluded: 16 where both readers agree the crop is not scoreable (11 both "unreadable", 5 both "sfx"), 12 where the readers disagree on the status, 4 where both read text but the transcriptions differ by more than 2 %. Median crop height kept 62 px vs excluded 57 px, so the filter does not simply drop the small crops. Kept/total by style: handlettered 58/73, printed 30/42, digital 11/16. Scores only are stored in `heldout_scores_v01.json`.

| Run | ALL | digital | printed | handlettered | EN | ES | empty | median s/crop |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| **A: PP-OCRv5 Latin + DB v3 mobile (frozen)** | **4.88** | 1.26 | 4.58 | 5.89 | 2.87 | 8.26 | 0 % | 0.094 |
| A, scale ×1 | 5.61 | 2.23 | 4.58 | 6.82 | 4.48 | 7.51 | 0 % | 0.066 |
| A, scale ×3 | 5.16 | 1.53 | 4.10 | 6.44 | 3.28 | 8.31 | 0 % | 0.113 |
| A, unclip 1.0 | 4.92 | 1.39 | 4.29 | 6.02 | 3.31 | 7.63 | 0 % | 0.091 |
| A, unclip 2.0 | 5.57 | 1.53 | 5.62 | 6.54 | 3.21 | 9.52 | 0 % | 0.086 |
| A, threshold 0.2 | 4.90 | 1.26 | 4.58 | 5.92 | 2.87 | 8.31 | 0 % | 0.081 |
| A, threshold 0.4 | 4.84 | 1.26 | 4.48 | 5.85 | 2.84 | 8.20 | 0 % | 0.084 |
| PP rec + DB v5 server (dev-best setting) | 19.37 | 2.65 | 22.97 | 22.20 | 19.54 | 19.09 | 0 % | 0.168 |
| PP rec + Tesseract lines | 7.56 | 2.37 | 13.92 | 6.54 | 5.91 | 10.32 | 1.0 % | 0.166 |
| Tesseract 5 alone (psm 6) | 10.98 | 3.07 | 11.25 | 12.84 | 10.93 | 11.07 | 1.0 % | 0.129 |

(CER = edit distance / reference characters, letters + digits, characters pooled; lower is better.)

**Gate verdicts (thresholds as written in §8.2, unchanged):**

| Gate | Result | Verdict |
|---|---|---|
| G1 overall ≤ 8 % | 4.88 % | pass |
| G2 better than Tesseract alone by ≥ 2 points overall, not worse by > 2 on any style | better by 6.1 points; better on digital (1.26 vs 3.07), printed (4.58 vs 11.25), handlettered (5.89 vs 12.84) | pass |
| G3 clean digital ≤ 2 % | 1.26 % (Quirquincho 0.0 %, Supermegatopia 2.3 %; only 11 crops) | pass |
| G4 hand-lettered (reported only) | 5.89 % (Zorro, Annie Oakley, Taberna, ComicCel) | reported |
| G5 each perturbation ≤ 1.5 × 4.88 = 7.32 %, no style worse by > 10 points | worst perturbation 5.61 %; largest style change +1.0 point | pass |
| G6 empty outputs ≤ 2 % | 0 % | pass |
| G7 ≤ 0.3 s per box, CPU, one thread, inside the real pipeline | 0.094 s median in the harness (ONNX Runtime default threads, outside the pipeline) | indicative only, not measured as specified |
| G8 provenance and licence | not part of this run | not done |

**What the errors are (looked at the worst crops; this is analysis, not a change to the frozen run):** the biggest errors of A are mostly **reading order and line splitting, not wrong characters.** Spanish is worse than English (8.26 vs 2.87 %) because of two *ComicCel* pages with slanted hand lettering (19 % and 44 % on those pages): the detected line boxes are sorted by (y, x) and slanted or fragmented lines come out in the wrong order ("COSAS HACER TO DAS LAS PUEDO CELULARES Los QUE HACEN" for "PUEDO HACER TODAS LAS COSAS QUE HACEN LOS CELULARES"; Tesseract's whole-box read got a similar line right). Other pages score 0–6.6 % (Zorro 1.6–5.0, Monje 2.9–6.0, Taberna 10–11, Quirquincho 0.0). A better line-grouping and ordering step is therefore the first thing to design; because that would be tuned on this set, it needs a new held-out set before its effect can be claimed.

**Caveats:** 99 scored crops from 19 pages; reference by two model readers, one of which read mostly from reduced sheets; 16 genuine-disagreement crops excluded; the v5-server detector was run only at its dev-best setting (it did much worse here, 19.4 %, so dev-best did not transfer); G7 and G8 not properly evaluated; hand-lettered sets differ from the tilted *Grandes Detectives* style of the dev set (that style was not in the held-out set, so G4 says nothing about it).

**Outcome per §8.4:** the accuracy gates (G1–G3, G5, G6) pass on the held-out set. Per the rule "all of G1–G3 and G5–G8 pass → proceed", the decision is **conditional**: G7 must be measured inside the real pipeline and G8 (re-converted official weights, licence in writing) must be done before planning and ratification. G1, G2 and G5 do not fail, so no fallback to option C or more data collection is indicated by this run.

## 10. G8 — provenance and licence (run 2026-11-29)

Method: downloaded the **official** PaddlePaddle model repos on Hugging Face (`PaddlePaddle/latin_PP-OCRv5_mobile_rec`, `PaddlePaddle/PP-OCRv3_mobile_det`, both `license: apache-2.0` in the model card front matter; PaddleOCR repository `LICENSE` is Apache-2.0), converted them ourselves (Python 3.12 venv; paddlepaddle 3.3.1, paddle2onnx 2.1.0, opset 11), and compared with the community files used so far. Scripts and numbers: `docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/g8/`.

File hashes (sha256): official rec `inference.json` / `inference.pdiparams` / our converted ONNX: 820b2ee8e5072de5156c3d55124c2b03c82ef278d59f453f857c0789bacb4da1 / 53cdc8b481a7394bb108f96d0fb3432b0a8f392e22c7d18f06dbb2d42b8b25f9 / 81296a50560c324fc698ec3885551124fbaada5bff2f967b4a0993b01a163c5c. Official det `inference.json` / `inference.pdiparams` / converted ONNX: 26c59bd5c5bea8b63efecb9115c35b7eea300081bd8703dc464da4aa19825b98 / 7e9518c6ab706fe87842a8de1c098f990e67f9212b67c9ef8bc4bca6dc17b91a / 803077781e618a57491d288d7c19454aeb2025b04f4f51dfa78a8811d6b33512.

**Findings**
1. **The community line detector is the official PP-OCRv3 mobile detector.** Probability-map max abs difference 8.3e-5 on 195 real crops, **identical line boxes on 195 of 195 crops**, 273 of 293 weight tensors byte-identical (the rest differ through the converter's constant folding). Scoring community-rec + official-det gave exactly the same held-out result as community-rec + community-det (4.88 %).
2. **The community "latin" recogniser is NOT the official `latin_PP-OCRv5_mobile_rec`.** Output classes 504 (dictionary 502 lines) vs 838 (official dictionary 836 lines, identical in size to PaddleOCR's current `ppocrv5_latin_dict.txt`); only **58.5 % of 674 lines** decode to the same text. Its real identity is unknown. Every dev-set and held-out result in §4–§9 that used `monkt/paddleocr-onnx` `languages/latin/rec.onnx` therefore describes that unidentified model, not the official one.
3. **Gate G8 (≥ 99 % same decoded text) fails for the community recogniser; the fix is to use our own conversion of the official weights.** The official pair was run once through the frozen held-out protocol (same 99 crops, same frozen detector parameters, nothing re-tuned):

| Run (held-out, CER letters+digits %) | ALL | digital | printed | handlettered | EN | ES | empty |
|---|---:|---:|---:|---:|---:|---:|---:|
| **Official rec (838 classes) + official det, frozen** | **4.56** | 1.39 | 5.05 | 5.16 | 2.05 | 8.77 | 0 % |
| scale ×1 | 6.62 | 1.67 | 11.82 | 5.96 | 2.97 | 12.73 | 0 % |
| scale ×3 | 4.35 | 1.53 | 3.62 | 5.30 | 1.98 | 8.31 | 0 % |
| unclip 1.0 | 3.83 | 1.53 | 3.24 | 4.61 | 1.91 | 7.05 | 0 % |
| unclip 2.0 | 6.34 | 1.26 | 10.30 | 6.16 | 1.95 | 13.70 | 0 % |
| threshold 0.2 | 4.56 | 1.26 | 4.77 | 5.30 | 2.02 | 8.83 | 0 % |
| threshold 0.4 | 4.65 | 1.39 | 5.05 | 5.30 | 2.08 | 8.94 | 0 % |
| PP rec + DB v5 server (dev-best setting) | 23.68 | 0.84 | 40.80 | 23.13 | 19.03 | 31.48 | 1.0 % |
| PP rec + Tesseract lines | 5.95 | 2.37 | 10.87 | 5.06 | 4.07 | 9.12 | 1.0 % |
| Tesseract 5 alone | 10.98 | 3.07 | 11.25 | 12.84 | 10.93 | 11.07 | 1.0 % |

Gates for the official pair: G1 pass (4.56 %); G2 pass (better than Tesseract by 6.4 points; better on every style); G3 pass (1.39 %); G5 pass (worst perturbation 6.62 % ≤ 1.5 × 4.56 = 6.84 %; largest single-style change +6.8 points, printed at scale ×1, below the 10-point limit); G6 pass (0 %); G7 still only indicative (about 0.1 s per crop in the harness); **G8 pass for the official files** (licence Apache-2.0 per the official model cards, files converted by us from the official release).
Observation, not a change: the official recogniser is **more sensitive** to scale and unclip on printed captions than the community one (printed 3.2–11.8 % across the grid vs 4.1–5.6 %); unclip 1.0 and scale ×3 were better on this set, but that is post-hoc on the spent held-out set and must not be adopted as the default without a new held-out set (§11).

**Decision consequence:** the shipped artifact must be our conversion of the official weights (recorded hashes above); `monkt/paddleocr-onnx` `languages/latin/rec.onnx` must not be used. Do not quote the dev-set percentages of §4 as results of the official model.

## 11. Line ordering and rectification (design set results and a pre-registered held-out-2 test)

**Problem (from §9):** the pipeline's reading-order step (axis-aligned line boxes sorted by (y centre, x)) scrambles slanted hand lettering; reading order dominated the remaining errors.

**Candidates (implemented in `docs/experiments/…/order/ocr_order.py`; all use the official recogniser and the official v3 detector with the frozen settings):**
- O1 = current: axis-aligned boxes, sort by (y centre, x).
- O2 = axis-aligned boxes, grouped into lines by vertical overlap, then sorted.
- O3 = PaddleOCR-style: rotated minAreaRect crops (perspective-rectified), sort by (y, x) with a 10 px same-row swap.
- O5 = rotated crops, ordered by clustering on coordinates rotated by the median box angle.

**Design-set results (CER letters+digits %; dev = the 54 dev crops; the held-out-1 column is the SPENT set and is diagnostic only, not evidence):**

| Variant | dev (54 crops) | held-out 1 (99 crops, diagnostic) | of which ComicCel (slanted) |
|---|---:|---:|---:|
| O1 current | 6.20 | 4.60 | 37.6 |
| O2 line clustering | 5.35 | 3.66 | 17.6 |
| O3 rotated + (y, x) | 5.15 | 2.63 | 10.0 |
| **O5 rotated + tilt-aware order** | **5.15** | **2.33** | **3.6** |

O3 and O5 tie on the design set; O5 was chosen as the candidate to test because it is the only one that handles tilt in the ordering step itself (decision made on the design set and on principle, before held-out 2 existed in transcribed form).

**Held-out 2 (pre-registered; frozen in `order/heldout2_frozen_v01.json` and committed before any crop is transcribed):** 32 new pages from sources not used so far (15 EN: *Hungry Heart*, *Blazing Comics 3*, *Captain Aero*; 17 ES: *Gatinguis*, *Mampato*, *Lorenzo y Pepita*, *Titanes Planetarios*, *Luis Ciclón*), cap 6 crops per page, seed 20261201, two independent model readers as in §9. **Licence caveat:** only *Hungry Heart* (CC BY 4.0) and *Gatinguis* (CC BY 3.0) have a creator-stated CC licence; *Captain Aero* and *Blazing Comics* rest on an uploader's CC BY 3.0 / public-domain mark on 1940s US comics; four Spanish sources (*Mampato*, *Lorenzo y Pepita*, *Titanes*, *Luis Ciclón*) rest on an uploader's public-domain mark and are probably still in copyright. They are used for local testing only; no images or reference texts are committed.

Gates for O5 (proposed now, before scoring; thresholds not to be changed after the held-out-2 results are seen):

| # | Gate | Threshold |
|---|---|---|
| H1 | Overall CER of O5 | ≤ 8 % |
| H2 | O5 vs the current O1 | O5 overall CER ≤ O1 − 0.5 points |
| H3 | No style (digital / printed / handlettered) worse with O5 than with O1 | by more than 1.0 point |
| H4 | Slanted pages (labelled in the frozen file) | O5 better than O1 by ≥ 1.0 point |
| H5 | O5 under the six perturbations (scale ×1/×3, unclip 1.0/2.0, threshold 0.2/0.4) | each ≤ 1.5 × the frozen-setting value; no style > 10 points worse |
| H6 | Empty outputs | ≤ 2 % of crops |
| H7 | O5 vs Tesseract alone | better by ≥ 2 points overall |
| H8 | Speed (harness, indicative) | median ≤ 0.3 s per crop |

Outcomes: H1–H7 pass → adopt O5 as the ordering/rectification design for the implementation plan. H2 or H3 fails → keep O1 for now and re-think (O2/O3 are the fall-backs; they would need their own held-out test). H1 or H5 fails → the ordering step is not the bottleneck and the whole design needs review.

## 12. Held-out 2 results for the ordering/rectification candidate O5 (run once, frozen protocol of §11, official models)

Set: 32 pages, 182 crops cut (cap 6 per page, seed 20261201); two independent readers (Opus and Sonnet; both read crops individually, enlarged). **157 scored** (24 excluded because the readers disagree on whether the crop is scoreable text or because it is not text, 1 because both read text that differs by more than 2 %); 5,261 reference characters. Scores only are stored in `order/heldout2_scores_v01.json`.

| Run | ALL | digital | printed | handlettered | slanted pages | upright | EN | ES | empty | median s/crop |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **O1 current (frozen settings)** | 2.36 | 1.44 | 2.36 | 3.02 | 2.60 | 2.14 | 2.03 | 2.62 | 0 % | 0.080 |
| **O5 rotated + tilt-aware (frozen settings)** | **1.94** | 0.17 | 2.40 | 2.53 | 1.71 | 2.14 | 1.90 | 1.97 | 0.64 % | 0.083 |
| O5, scale ×1 | 2.28 | 0.68 | 2.36 | 3.33 | 2.20 | 2.36 | 1.68 | 2.75 | 0 % | 0.067 |
| O5, scale ×3 | 1.82 | 0.25 | 1.99 | 2.71 | 1.83 | 1.82 | 1.29 | 2.24 | 0 % | 0.107 |
| O5, unclip 1.0 | 2.03 | 0.34 | 2.48 | 2.59 | 1.79 | 2.25 | 2.16 | 1.94 | 0.64 % | 0.090 |
| O5, unclip 2.0 | 1.98 | 0.25 | 2.44 | 2.53 | 1.71 | 2.21 | 1.90 | 2.04 | 0 % | 0.088 |
| O5, threshold 0.2 | 1.96 | 0.25 | 2.40 | 2.53 | 1.71 | 2.18 | 1.90 | 2.00 | 0.64 % | 0.087 |
| O5, threshold 0.4 | 1.98 | 0.17 | 2.52 | 2.47 | 1.67 | 2.25 | 2.07 | 1.90 | 0.64 % | 0.086 |
| Tesseract 5 alone | 11.25 | 0.85 | 12.76 | 16.52 | 10.90 | 11.56 | 16.26 | 7.31 | 0.64 % | 0.130 |

**Gate verdicts (thresholds exactly as frozen in §11):**

| Gate | Result | Verdict |
|---|---|---|
| H1 overall ≤ 8 % | 1.94 % | pass |
| **H2 O5 ≤ O1 − 0.5 points** | O1 2.36, O5 1.94: improvement **0.42** | **fail (by 0.08)** |
| H3 no style worse by > 1.0 point | digital −1.27, printed +0.04, handlettered −0.49 | pass |
| **H4 slanted pages improved by ≥ 1.0 point** | 2.60 → 1.71: improvement **0.89** | **fail (by 0.11)** |
| H5 six perturbations ≤ 1.5 × 1.94 = 2.91 %, no style > 10 points worse | worst 2.28 % | pass |
| H6 empty outputs ≤ 2 % | 0.64 % (1 of 157 crops, `en-blazing3-p48_03`) | pass |
| H7 better than Tesseract alone by ≥ 2 points | by 9.3 points | pass |
| H8 speed (harness, indicative) ≤ 0.3 s per crop | 0.083 s | pass (indicative) |

**Per §11's outcome rule, H2 fails, so the rule says: keep O1 for now and re-think; O2/O3 would need their own held-out test.**

**What the numbers say beyond the verdict (analysis after the fact, not a change to the gates):**
- The improvement is small and not distinguishable from zero at 95 %: paired bootstrap over crops (5,000 resamples) of O1 − O5 overall = median +0.39 points, 95 % interval [−0.05, +1.07]; slanted subset (83 crops) median +0.82, interval [−0.05, +2.32]. Per crop: O5 better on 16, worse on 12, equal on 129 (edits 124 → 102 of 5,261 characters).
- The baseline O1 is already good on this set (2.36 %). The very large ordering errors of held-out 1 (ComicCel, 37.6 → 3.6 %) are not representative: here the biggest single gain is one Gatinguis strip box (14 → 1 edits), and a Lorenzo y Pepita box where two phrases were swapped.
- Where O5 is worse: small effects (one extra stray character, one empty output); no crop got badly worse.
- Consequence for the decision: ordering errors matter on severely slanted/curved lettering (seen on held-out 1) but are a minor effect on typical pages. Whether the extra machinery (rotated-box crops, tilt estimation, perspective warps in Rust) is worth it depends on how much slanted lettering the maintainer's material has.

**Options (the maintainer decides; the rule's default is the first):**
1. Keep O1 (current behaviour) in the implementation plan, record O5 as a possible later addition. Costs nothing extra.
2. Adopt O5 anyway, explicitly overruling the failed gate (a recorded maintainer decision, not a pass): its effect is small but not negative on any style, and it fixes the severe cases.
3. Collect more slanted-lettering pages for a third held-out set to decide with a tighter interval (the interval's lower end is −0.05, so roughly double the slanted crops would be needed to resolve a 0.4–0.9 point effect).

## 13. Detector recall study (criteria frozen BEFORE any candidate box is generated or reviewed)

**Question.** How much text does the current detector miss on Latin-script comics, and can PP-OCR's DB line detector run on the whole page, plus a recogniser-confidence filter, recover it without too many false positives? Until now the evidence is by eye on a handful of pages (28 % of Vietnamese dialogue missed on 5 pages; boxless captions and tiny text missed on a few EN/ES pages); there is no measured miss rate.

**Method (pooled estimate, no full-page labelling).** (1) Run the PP-OCRv3 mobile DB detector (official conversion) on 51 EN/ES pages (the held-out 1 and 2 pages), plus 4 *Little Nemo* pages (tiny-text stratum) and 5 Vietnamese manga pages (separate stratum), scale min(2.0, 1920/longer side), settings as frozen. (2) A DB line is *covered* when ≥ 50 % of its area lies inside the current detector's boxes; otherwise it is a *new candidate*. (3) For every new candidate, the official recogniser gives a text and a confidence (mean over non-blank CTC steps of the max softmax); the filter passes confidence ≥ 0.8 with ≥ 3 letters/digits. (4) All new candidates (if > 300, a seeded sample of 150 filter-pass + 150 filter-fail, seed 20261202, weighted back) are labelled by two independent model readers as *text*, *sfx_or_title*, *not_text* or *unclear*; disagreements are *disputed* and reported as a range. Everything is frozen in `docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/detect/detect_frozen_v01.json`; strata labels are those of §§9–12 (digital / printed / handlettered) plus *tiny* and *vietnamese*, reported separately and not gating.

**Quantities.** Missed-text lines = new candidates labelled *text*. Covered lines are taken as text (they overlap a detector box; that assumption is a limit of this study).
- **M1 miss rate of the current detector** = missed-text lines / (covered lines + missed-text lines), EN/ES strata pooled and per stratum.
- **M2 precision of the filter** = (filter-pass candidates labelled *text*) / (filter-pass candidates), disputed excluded; range with disputed counted as not-text / text.
- **M3 recall of the filter** = (filter-pass candidates labelled *text*) / (all candidates labelled *text*).
- **M4 false-positive burden** = filter-pass candidates labelled *not_text* per page (weighted).

**Decision rules (fixed now).**
| # | Rule | Reading |
|---|---|---|
| D1 | M1 (EN/ES pooled, pessimistic end of the range) ≥ 5 % | detection is a real problem: continue to D2. M1 (optimistic end) < 2 %: not worth pursuing, stop. In between: the maintainer decides |
| D2 | If D1 says continue: M2 ≥ 85 % (pessimistic end), M3 ≥ 60 %, M4 ≤ 0.5 per page | adding "DB lines passing the recogniser filter" is a viable detection supplement: proceed to plan it. Otherwise it is not viable as specified; consider other candidates (a different detector, fine-tuning) before building anything |
| D3 | *tiny* and *vietnamese* strata | reported only; they inform scope (e.g. whether tiny text needs a different approach) but do not decide D1/D2 |
Limit stated in advance: a miss that the DB detector also misses is invisible to this study; M1 is therefore a lower bound on the true miss rate.

## 14. Detector recall study: results (run once, protocol of §13; `detect/study_results_v01.json`)

Data: 60 pages; PP-OCRv3 mobile DB found 2,296 lines in the EN/ES + tiny + Vietnamese strata combined, of which 248 were *new* (< 50 % inside a detector box) and all 248 were labelled by two independent model readers (labeller agreement 89.1 %: consensus text 76, sfx/title 41, not-text 88, unclear 16, disputed 27). Both labellers viewed the crops on enlarged contact sheets of 12 (a deviation from the brief, which asked for one image per crop). No sampling was needed (248 ≤ 300). Ranges are "disputed counted as not-text … counted as text".

| Group | pages | covered DB lines | new | consensus text (+ disputed text) | **M1 miss rate of the current detector** | filter pass | pass labelled text | M2 precision | M3 recall | M4 pass-not-text per page |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| **EN/ES pooled (gating)** | 51 | 1567 | 152 | 22 (+3) | **1.38 – 1.57 %** | 37 | 19 (+1) | **51.4 – 54.1 %** | 76 – 87 % | 0.00 |
| EN/ES digital | 13 | 170 | 31 | 4 (+0) | 2.3 % | 9 | 4 | 44.4 % | 100 % | 0.00 |
| EN/ES printed | 17 | 688 | 39 | 9 (+0) | 1.3 % | 10 | 9 | 90.0 % | 100 % | – |
| EN/ES handlettered | 21 | 709 | 82 | 9 (+3) | 1.25 – 1.66 % | 18 | 6 | 33.3 – 38.9 % | 50 – 70 % | – |
| tiny (Little Nemo, not gating) | 4 | 1086 | 34 | 4 (+3) | 0.4 – 0.6 % | 2 | 0 | 0 % | 0 % | 0.00 |
| Vietnamese (not gating) | 5 | 358 | 62 | 50 (+1) | **12.3 – 12.5 %** | 25 | 24 (+1) | **96 – 100 %** | 47 – 49 % | 0.00 – 0.20 |

Other cutoffs (descriptive, EN/ES): confidence ≥ 0.6: 39 pass, precision 51.3 – 53.8 %, recall 80 – 91 %; ≥ 0.9: 31 pass, precision 54.8 %, recall 68 – 77 %.

**Decision rules of §13 applied as written:**
- **D1:** the EN/ES miss rate is 1.38 – 1.57 %; the optimistic end (1.38 %) is below the 2 % "not worth pursuing" line and even the high end (1.57 %) is far below the 5 % "real problem" line. **Rule outcome: stop; no detector replacement or supplement is justified by this study for EN/ES.** (Note on the frozen wording: "pessimistic end" was ambiguous for D1; both ends of the range are below 2 % so the reading does not matter here.)
- **D2** is not reached for EN/ES. For information only: the filter's precision on EN/ES is 51 – 54 % (< 85 %), so it would not pass D2 anyway. The low precision is not art false positives (0.00 pass-not-text per page) but confident reads of non-story text (sfx/titles/unclear are labelled "not text" for this purpose).
- **D3 (reported only):** on the Vietnamese manga pages the same DB + confidence filter is clearly useful (precision 96 – 100 %, ≈ 0.2 false boxes per page at worst, recall 47 – 49 % of the missed lines) while the current detector misses about 12 % of the lines there.

**Where the EN/ES misses are:** 25 consensus + disputed missed lines on 51 pages; 11 of the 22 consensus lines sit on two pages (*Buck Jones* p15: boxless typeset captions, 6; *ComicCel* p12: hand lettering, 5); 5 more on *Blazing Comics* pages. 97.4 % of the missed text lines lie completely outside any detector box (only 2.6 % are partly inside).

**Limits (stated before, repeated):** (a) the denominator counts every DB line that overlaps a detector box as text, so M1 is a **lower bound** (non-text lines inflate the denominator; text that the DB detector also misses is invisible); (b) this measures *detection* only, not whether the pipeline then cleans the text: *Little Nemo* shows 22–36 detector boxes per page yet almost nothing was cleaned, and *Buck Jones* p05's caption was detected but its mask fit failed, so end-to-end residual text is a separate, larger problem not measured here; (c) one pair of model labellers, 27 disputed crops, labels from contact sheets; (d) 51 EN/ES pages from 16 sources, mostly short pages; (e) the Spanish sources include four whose public-domain status is doubtful (local testing only).

**Conclusion for the decision at hand:** the current detector is good enough on EN/ES that more detector research is not justified by this study; the evidence for a real detection gap is on the Vietnamese pages (the same case that started this investigation), where a DB + confidence supplement looks viable (D3, informational). The larger measured weakness for EN/ES is downstream of detection (mask fitting, fill, coverage filter, tiny text), which a separate end-to-end study should quantify.

## 15. End-to-end cleaning study (criteria frozen BEFORE any page of this study is cleaned or scanned)

**Question.** After `panel-ocr clean` with the recommended profile, how much story text is still readable on Latin-script pages, how much art is damaged where text was removed, and where in the pipeline do the surviving lines get lost? §14 measured detection only; *Little Nemo* (22–36 detector boxes per page, almost nothing cleaned) and *Buck Jones* p05 (caption detected, mask fit failed) show that detection recall is not the whole story.

**Method.** (1) Clean the 60 pages of §13's strata with the onnx build, recommended profile, `--keep-cache`. (2) On each original page take the PP-OCRv3 mobile DB lines (settings as §13); a line is *readable* when the official recogniser reads it with confidence ≥ 0.8 and ≥ 3 letters/digits. (3) A readable line is *residual-flagged* when the same box on the cleaned page still reads with confidence ≥ 0.8, ≥ 3 letters/digits and ≥ 0.5 similarity to the original reading. (4) Review sample (frozen sizes, seed 20261203): all flagged EN/ES lines if ≤ 250 else 250; plus 150 unflagged readable EN/ES lines; tiny and Vietnamese strata reported separately with smaller samples. Each item is one image (original crop | cleaned crop, 12 px margin) labelled by two independent model readers: *story_text_remaining*, *story_text_cleaned*, *sfx_or_title* (kept by design, not a failure), *not_text*, *unclear*; and for *story_text_cleaned* a damage grade *none / minor / major* (minor = visible smudge or thinning but the picture reads normally; major = missing or distorted art a reader would notice). (5) Cause attribution for flagged lines from the run's cache artefacts: **A** no `#raw.json` box covers the line (detection miss); **B** covered by a raw box dropped before masking (preprocess/coverage filter); **C** covered by a text box whose masking region has `failed = true` (mask fit failed); **D** covered by a text box with a non-failed region (mask/fill left the text).

**Quantities and rules (fixed now; weighted back to the population; ranges = disputed counted as remaining / as cleaned).**
- **E1 residual rate** = story_text_remaining / (story_text_remaining + story_text_cleaned), EN/ES pooled and per stratum.
- **E2 damage** = share of story_text_cleaned items graded minor, and major.
- **E3 cause shares** among story_text_remaining items (A/B/C/D), EN/ES pooled.
- **E4 pages with at least one remaining story line.**

| # | Rule | Reading |
|---|---|---|
| C1 | E1 (EN/ES pooled, high end of the range) | ≤ 5 %: cleaning is adequate on EN/ES. 5–15 %: worth improving, work on the largest E3 cause first. > 15 %: serious, needs design work before shipping a translation workflow |
| C2 | E2 major damage (EN/ES pooled, high end) | ≤ 2 % acceptable; > 2 % is a defect to fix independently of E1 |
| C3 | E2 minor damage | ≤ 10 % acceptable; above that, report and discuss |
| C4 | tiny and Vietnamese strata | reported separately, not gating |
Limits stated in advance: (a) only lines the DB detector sees on the original page are in the population; text it misses is invisible (§14: a lower bound again); (b) *readable* uses the recogniser, so text it cannot read (stylised lettering) is not counted; (c) the flag uses the same recogniser on the cleaned crop: partly removed text that no longer reads is counted as cleaned; (d) two model labellers; (e) cause attribution is mechanical from the cache and is not a diagnosis.
Frozen in `docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/e2e/e2e_frozen_v01.json`.

## 16. End-to-end cleaning study: results (run once, protocol of §15; `e2e/e2e_results_v01.json`)

Data: 60 pages cleaned with the onnx build at commit `2d0f5fe` and the recommended profile; 1743 readable lines found on the original pages by the full-page DB detector (76 of them flagged as still readable after cleaning); 286 before/after items reviewed (all 76 flagged lines + 150 + 30 + 30 unflagged samples, weighted back); two independent model labellers, 97.9 % agreement on the story label (but see damage below). The labellers viewed four pairs per sheet (a deviation from the brief). Ranges = disputed counted as cleaned … as remaining.

| Group | pages | weighted story lines | **E1 residual rate** | E3 cause among remaining lines | E4 pages with a remaining story line | **E2 major damage among cleaned lines** | minor or major |
|---|---:|---:|---:|---|---:|---:|---:|
| **EN/ES pooled (gating)** | 51 | 1,383 | **1.5 – 2.4 %** | **A (no detector box) 100 %** (21 lines) | 11 of 51 | **1.4 – 9.7 %** | 13.8 – 26.2 % |
| tiny (Little Nemo, not gating) | 4 | 165 | 1.8 % | A 67 %, C (mask fit failed) 33 % (3 lines) | 2 | **90 – 97 %** | 100 % |
| Vietnamese (not gating) | 5 | 121 | **20.7 %** | A 100 % (25 lines) | 4 | 0 % | 3 – 7 % |

Labeller disagreement on the damage grade is large (20 % of the EN/ES cleaned lines have different grades), so the damage ranges are wide: EN/ES minor-only 4.8 % (both labellers) – 16.6 % (either labeller); major 1.4 % – 9.7 %; both labellers saw no damage on 73.8 %. Any-vote major damage is concentrated on the printed (aged-paper) pages: printed 15.5 %, digital 5.3 %, handlettered 3.6 %; the pages with most such items are *Blazing Comics* p46 (4), p19 (3), p48 (2).

**Rules of §15 applied as written (EN/ES pooled, high end of the range):**
- **C1 residual rate: 2.38 % ≤ 5 % → cleaning is adequate on EN/ES as far as this study can see.** Every one of the 21 remaining story lines is a detector miss (cause A): no line was lost in preprocessing (B), by a failed mask fit (C), or left by the fill (D). This matches §14 (detector misses of 1.4 – 1.6 % of lines).
- **C2 major damage: high end 9.7 % > 2 % → by the rule, a defect to investigate independently of E1; the consensus value (1.4 %) is under the limit.** The two labellers disagree strongly on what counts as "major". The Orchestrator looked at 7 of the high-end items (*Blazing Comics* p19, p46): about 2 looked like real damage (a grey smudge in a caption box, ghost strokes left in a strip), the rest were smoothing of the paper texture or faint lines inside balloons (minor). This is a post-hoc look and does not change the verdict: C2 is **not met at the high end** and needs a better grading before it can be judged.
- **C3 minor damage ≤ 10 %:** consensus 4.8 % passes; the any-vote value 16.6 % does not (report and discuss).
- **C4 (not gating):** *Little Nemo* is severely damaged where text was "removed" (90 – 97 % major: balloon outlines vanish, art is distorted, per the labellers); the Vietnamese pages leave 20.7 % of their readable story lines (all detector misses, §14).

**What this says in plain terms:** for EN/ES pages that the detector handles, the pipeline removes nearly all story text (97.6 – 98.5 % of lines) and the residual lines are detector misses, not later-stage failures; the open issues are (1) art damage around removed text on aged, printed pages, which is real in a minority of cases but subjectively graded, (2) the *Little Nemo* case (tiny text on a dense colour page), and (3) detection on Vietnamese-diacritic text. **Limits:** population = lines the DB detector reads on the original (§14 lower bound again); the "remaining" flag needs the recogniser to still read the line, so smeared leftovers that no longer read are counted as cleaned and appear under damage, not under E1; labels by two models with large disagreement on damage; one run, 51 EN/ES pages from 16 sources; four sources of doubtful status (local testing only).

## 17. Damage re-grading (criteria frozen before the third reader grades anything and before the pixel metric is computed)

**Why.** §16 left art damage between 1.4 % (both labellers say major) and 9.7 % (either says major) because two model labellers disagree on severity. This study replaces opinion by a majority of three and adds an objective pixel measure as corroboration.

**Method.** Population: the 145 EN/ES items that both labellers marked *story_text_cleaned* (weights as in §16). (1) A third independent reader (fresh Opus agent) grades damage none/minor/major on the same before/after images with a written rubric and nine anchor items (3 per grade, chosen from items both earlier labellers graded identically; the third reader never sees earlier grades or the flag). (2) Final grade = median of the three readers' grades (none < minor < major). (3) Pixel metric CC: in the ring 6–18 px outside the line box (minus the page's other readable text boxes dilated by 6 px), the percentage of pixels that were dark and became light (original < 110, cleaned > 160) or were light and became dark (original > 160, cleaned < 110). It is a corroboration only: Spearman correlation with the final grade and the median CC per grade. The rubric is in `e2e/damage_frozen_v01.json`.

**Rules (fixed now), applied to EN/ES pooled, weighted, using the final (median-of-three) grades:**
| # | Rule | Reading |
|---|---|---|
| C2′ | major share | ≤ 2 %: acceptable. 2–5 %: a small defect, list the pages. > 5 %: serious, art damage needs work before shipping |
| C3′ | minor share | ≤ 10 %: acceptable. Above 10 %: report and discuss |
| C5 | pixel metric | reported; if Spearman ρ < 0.3 with the final grade, the metric is not a usable proxy and is dropped from the discussion |
Limits stated in advance: three model readers, not human; the grade is of a before/after crop, not of the whole page at reading size; the ring metric cannot see damage inside the removed-text area.

## 18. Damage re-grading: results (run once, protocol and rules of §17; `e2e/damage_results_v01.json`)

Population: the 145 EN/ES items that both earlier labellers marked *story_text_cleaned* (weighted to 1,362 lines). Third reader: a fresh Opus agent with the rubric and **8** anchors (3 none, 2 minor, 3 major; a deviation from the 9 planned: only 2 items outside EN/ES had been graded minor by both earlier labellers). Final grade = median of the three readers' grades.

| Reader | none | minor | major |
|---|---:|---:|---:|
| A (earlier) | 108 | 23 | 14 |
| B (earlier) | 124 | 19 | 2 |
| C (third) | 107 | 28 | 10 |
| **Final (median of three)** | 113 | 23 | 9 |

All three agree on 109 of 145 items (75 %); pairwise agreement A=B 116, A=C 126, B=C 121. Reader B is the most lenient (2 major), reader A the strictest (14).

**Weighted EN/ES shares (final grades): none 77.9 %, minor 15.9 %, major 6.2 %** (bootstrap 95 % interval, 5,000 resamples: major 2.8 – 10.3 %, minor 10.3 – 22.1 %; the probability that the major share exceeds 5 % is about 0.68). By stratum: digital major 5.3 % (11 items), printed 9.9 %, handlettered 1.8 %.

**Rules of §17:**
- **C2′ major share 6.2 % > 5 % → "serious, art damage needs work before shipping"** as the rule reads; the interval straddles the 2–5 % band, so the verdict is borderline, not robust.
- **C3′ minor share 15.9 % > 10 % → report and discuss** (interval lower end 10.3 %).
- **C5 pixel metric: Spearman ρ = 0.146 < 0.3 → not a usable proxy; dropped.** Median CC per final grade: none 0.0, minor 0.0, major 0.333 (the ring metric cannot see damage inside the removed-text area).

**Post-hoc analysis (not pre-registered, descriptive): where the damage is.** Joining each item to the run's `#mask_data.json`: **8 of the 9 final-major items sit in regions whose mask fit failed** (`failed = true`: noise std-dev above `mask_max_standard_deviation` 15; such regions skip the flat fill and are left to LaMa alone). By fit status: **failed-fit regions (65 items, 611 lines): major 12.3 %, minor 30.8 %, none 56.9 %; fitted regions (80 items, 751 lines): major 1.2 %, minor 3.8 %, none 95.0 %.** Final-major items by page: *Blazing Comics* p19 (3), p46 (2), p30 (1) (aged, printed paper), *El Monje Loco* p07, *Titanes Planetarios* p16, *Hungry Heart* p08 (the only one in a fitted region).

**Reading.** Art damage on EN/ES is real but concentrated: about 45 % of the removed lines in this sample come from failed-fit regions (65 of 145 items), and those carry nearly all of the damage; where the fit succeeds the damage is rare (major 1.2 %). This ties together three earlier observations: *Buck Jones* p05 (caption detected, fit failed, smear), the "mask fitting failed" warnings seen from the first real runs, and the earlier finding that loosening `mask_max_standard_deviation` made things worse. The largest lever for EN/ES quality is therefore not detection or OCR but what happens to regions on noisy or textured backgrounds (aged paper, halftone) when the flat fill is unavailable.
**Limits:** three model readers, 75 % unanimous; before/after crops, not full pages at reading size; one run, 51 EN/ES pages; the region join is by overlap with the largest region; the post-hoc table is hypothesis-generating.

## 19. Text-complexity audit (criteria frozen BEFORE any tag is assigned and before any feature is joined with the grades)

**Question (maintainer's idea).** If text can be sorted into complexity classes (plain single text on a plain background, two balloons close together, unusual balloon shapes, …), would class-specific handling be more accurate than one profile for everything? §18 found damage concentrated in regions whose mask fit failed (major 12.3 % vs 1.2 %); this audit asks whether *other* classes also matter and whether the classes can be recognised automatically at run time.

**Population and outcome.** The 145 EN/ES items of §17 (both labellers: story text cleaned); outcome = the median-of-three damage grade (none / minor / major); weights as before.

**Tags (two independent model taggers, shown a context image with a 60 px margin, the line outlined in red; consensus or "disputed").** *Background*: plain / textured / art. *Container*: regular (rectangle, oval) / irregular (burst, cloud, wavy, very elongated) / boxless. *Neighbours*: single / adjacent (another balloon, box or text block within about 15 px). Definitions are in `e2e/complexity/complexity_frozen_v01.json`.

**Automatic features (what a pipeline could compute at run time; fixed now).** F1 region noise (`std_deviation` and the `failed` flag of the overlapping masking region); F2 nearest gap in px to another text box, and the number of other text boxes within 40 px and within 256 px (the tile size); F3 the covering block's `mask_coverage`; F4 aspect (height / width) of the covering text box. Automatic classes: *noisy* = fit failed; *adjacent* = nearest gap ≤ 40 px; *tall* = aspect ≥ 2.0.

**Rules (fixed now).**
| # | Rule | Reading |
|---|---|---|
| K1 | A tag class (or automatic class) is **hard** if its share of items graded minor-or-major is ≥ 20 % **and** at least 2× the share in the rest of the population, with ≥ 15 items | reported per class |
| K2 | The hard classes together hold ≥ 70 % of the weighted *major* items | otherwise class-specific handling would leave most of the damage untouched |
| K3 | An automatic proxy is **usable** for a tag if its AUC for that tag is ≥ 0.75 (F1 vs background, F2 vs neighbours, F3 and F4 vs container; direction-free: AUC' = max(AUC, 1 − AUC)), or if the automatic class itself meets K1 | |
| K4 | **Decision.** At least one hard class meets K1 and K2 with a usable automatic proxy (K3) → propose a class-specific handling study for those classes (own pre-registered held-out test). Otherwise: no class-based handling; fall back to the cheap option in K5 | |
| K5 | **Flag-for-review alternative**, reported regardless: flagging the *noisy* class (fit failed) for manual review catches X % of the weighted major items at a cost of Y % of all removed lines flagged | gives the simplest policy its price |
Limits stated in advance: tags by two model readers on small crops with context (unusual shapes are subjective); 145 items from 51 EN/ES pages; classes rarer than 15 items cannot qualify as hard; the audit says nothing about *how* to handle a class.

## 20. Text-complexity audit: results (run once, rules of §19; `e2e/complexity/complexity_results_v01.json`)

Population: 145 EN/ES items (1,362 weighted lines; minor-or-major 22.1 %, major 6.2 %). Two taggers (Opus, Sonnet): agreement background 85.5 %, container **69.0 %**, neighbours 87.6 %. Deviations: tagger B looked at images four to a sheet at reduced size; tagger A saw about the first 45 images only at the time of tagging (it noted its tags immediately and re-tagged 5); A used no "art" tag (B: 4).

| Class | items | % of lines | minor-or-major % | (rest) | major % | share of all major | K1 hard? |
|---|---:|---:|---:|---:|---:|---:|---|
| background = plain | 27 | 18.6 | 18.5 | 22.9 | 3.7 | 11.1 % | no |
| background = textured | 97 | 66.9 | 26.8 | 12.5 | 8.2 | 88.8 % | **yes** |
| container = regular | 60 | 41.4 | 13.3 | 28.2 | 6.7 | 44.5 % | no |
| container = irregular | 37 | 25.5 | 40.5 | 15.7 | 5.4 | 22.2 % | **yes** |
| neighbours = single | 73 | 50.3 | 13.7 | 30.6 | 2.7 | 22.2 % | no |
| neighbours = adjacent | 54 | 37.2 | 33.3 | 15.4 | 9.3 | 55.6 % | **yes** |
| auto: noisy (fit failed) | 65 | 44.8 | 43.1 | 5.0 | 12.3 | 88.8 % | **yes** |
| auto: adjacent (gap ≤ 40 px) | 88 | 60.7 | 27.3 | 14.0 | 10.2 | 100 % | no (27.3 < 2 × 14.0) |
| auto: tall (aspect ≥ 2) | 1 | 0.7 | – | – | – | – | no (n < 15) |
(background = art 0 consensus items, container = boxless 3, "disputed" rows omitted.)

**Rules of §19 applied as written:**
- **K1** hard classes: background = textured, container = irregular, neighbours = adjacent, auto noisy (fit failed).
- **K2** union of the hard classes holds 100 % of the weighted major items, **but it covers 81.4 % of all lines**: the rule as written does not require the hard classes to be selective, so this pass carries little information. Individually: noisy 88.8 % of major in 44.8 % of lines; textured 88.8 % in 66.9 %; adjacent 55.6 % in 37.2 %; irregular 22.2 % in 25.5 %.
- **K3** proxies: F1 (std) vs background AUC 0.76 (just over the 0.75 bar); F2 (gap) vs neighbours **0.94**; F3 / F4 vs container **0.60 / 0.58 (fail)**. The container shape has no usable automatic proxy, and the two taggers agree on it only 69 % of the time.
- **K4 decision:** by the rule, class-specific handling is worth a pre-registered study for the classes that meet K1 and K2 with a usable proxy: the **noisy / textured-background** class (the noisy class is already computed by the pipeline: the mask-fit `failed` flag) and the **adjacent** class. The **irregular-container** class cannot be recognised automatically with the features tried, so it is not actionable.
- **K5 flag-for-review price:** flagging the noisy (fit-failed) regions catches 88.9 % of the weighted major items but flags 44.8 % of all removed lines, and only 12.3 % of the flagged lines are actually graded major (43.1 % minor-or-major): too many to review by hand, too imprecise to be an efficient policy.

**Post-hoc (not pre-registered; descriptive).** Crossing noise with adjacency separates the two effects: fit-failed and adjacent 42.3 % minor-or-major / 15.4 % major (52 items); fit-failed and not adjacent 46.2 % / 0.0 % (13 items); fitted and adjacent 5.6 % / 2.8 % (36 items); fitted and not adjacent 4.5 % / 0.0 % (44 items). **Noise is the driver:** among fitted regions adjacency changes almost nothing (5.6 vs 4.5 %); the extra *major* damage of adjacent items appears only inside noisy regions (15.4 vs 0.0 %, the latter on 13 items). The median background std is 27.4 for fit-failed regions and 7.9 for fitted ones; of the 97 items the taggers called textured, 49 failed the fit and 48 did not, so "textured" by eye is not the same as the pipeline's failure criterion (6 of the 27 "plain" items also failed).

**Reading.** The audit supports the maintainer's idea, but narrows it: one automatically computable class (noisy background, i.e. failed mask fit) explains nearly all the damage, and the "two close balloons" and "unusual shape" classes add little independent evidence (adjacency matters only inside noisy regions; shape has no proxy and poor tag agreement). A first class-specific study should therefore target the noisy class (alone, then noisy × adjacent). **Limits:** two model taggers, container tag agreement 69 %; 145 items from 51 pages; K2 as written is weak; the 2 × 2 table has small cells (13, 36, 44, 52); the audit says nothing about *how* the noisy class should be handled (an earlier experiment found that simply loosening `mask_max_standard_deviation` was worse).

## 21. Handling of fit-failed (noisy) regions, stage 1: screening (criteria frozen BEFORE any variant is rendered or graded)

**Question.** §18 and §20: damage concentrates in regions whose mask fit failed (65 of the 145 EN/ES items: 43 % graded minor-or-major, 12.3 % major, vs 5 % / 1.2 % in fitted regions). Does a different way of filling the text in those regions give visibly less damage? Loosening `mask_max_standard_deviation` is already known to be worse (§ earlier; a flat fill on hatching smears), so the variants below keep the failure criterion and change only the fill.

**Variants** (frozen in `e2e/failedfit/failedfit_frozen_v01.json`): V0 baseline (the pipeline's output); V1 Telea inpainting (OpenCV, radius 3) on the text mask; V2 Navier–Stokes (radius 3); V3 flat fill of each text component with the median colour of a 4 px ring around it; V4 the pipeline's own LaMa call with a minimal fill (radii 1/2/0.01/1/1). All variants use the text mask (raw mask in the failed regions, +1 px) and are computed from the original page; the baseline's LaMa fill inside each failed region's rectangle (+8 px) is replaced by the variant, the rest of the page stays V0.

**Review.** The 65 items (26 pages); for each, one image with the original crop and five candidates in a seeded random order, A–E; two independent model readers (Opus, Sonnet) blind to which variant is which; per candidate: damage none / minor / major (rubric of §17) and whether any of the story text is still readable (yes / no). Scores: S = mean ordinal damage (0/1/2) over readers and weighted items; major share; text-remaining rate.

**Rules (fixed now).** A variant **beats the baseline** if all of: (L1) S is lower than V0's by ≥ 0.20; (L2) its major share is lower by ≥ 4 percentage points; (L3) its text-remaining rate is not higher than V0's by more than 3 points; and a paired sign test over items (mean reader score per item, ties dropped) has the variant better in ≥ 60 % of the non-tied items. If at least one variant beats the baseline → stage 2: a held-out confirmation on new pages that contain fit-failed regions (own pre-registration). If none → keep the baseline; simple fill alternatives do not fix the failed-fit class and other directions (e.g. a better fit criterion) are the next question.
Limits stated in advance: 65 items from 26 pages (printed aged pages dominate: *Blazing Comics* 26 of them); two model readers; the variants are screened outside the Rust code (OpenCV, the pipeline binary for V4), so a winner still needs an implementation and its own tests; before/after crops rather than full pages.

## 22. Handling of fit-failed regions, stage 1: results (run once, rules of §21; `e2e/failedfit/failedfit_results_v01.json`)

65 items / 26 pages / 610.6 weighted lines (printed 44 items, handlettered 19, digital 2); two blind model graders (Opus, Sonnet; damage agreement 89.2 % over 325 candidates each). Both graders reported losing some earlier images from their context and re-viewing or relying on first-view notes for part of the set (grader B: a few items in 44–64 rest on a first view only). V4 was rendered with the pipeline's own LaMa call (onnx build of commit `2d0f5fe`).

| Variant | S (mean damage, 0–2; lower = better) | major % | minor % | text still readable % |
|---|---:|---:|---:|---:|
| V0 baseline | 0.846 | 30.0 | 24.6 | 8.5 |
| V1 Telea (r = 3) | 0.977 | 4.6 | 88.5 | 6.2 |
| V2 Navier–Stokes (r = 3) | 1.000 | 4.6 | 90.8 | 6.2 |
| V3 median-colour flat fill | 1.062 | 12.3 | 81.5 | 13.8 |
| **V4 LaMa, minimal fill (radii 1/2/0.01/1/1)** | **0.538** | **11.5** | 30.8 | 10.8 |

Versus V0: V1 S better by −0.131 (worse; 95 % interval [−0.354, +0.100]), major 25.4 points lower, text-remaining 2.3 lower, better/worse/tied items 24/33/8; V2 −0.154, 25.4 points, −2.3, 23/33/9; V3 −0.216, 17.7 points, +5.3, 21/34/10; **V4 +0.308 (interval [+0.092, +0.515]), major 18.5 points lower, text-remaining +2.3, better/worse/tied 29/10/26 (74.4 % of non-tied items better)**.

**Rules of §21:** V1, V2 and V3 fail L1 (their mean damage is higher than the baseline's because nearly every result is graded *minor*, even though their major share is far lower); V3 also fails L3 (+5.3 points of readable text) and the sign test. **V4 meets L1 (+0.308 ≥ 0.20), L2 (18.5 ≥ 4 points), L3 (+2.3 ≤ 3) and the sign test (74.4 % ≥ 60 %): V4 beats the baseline.** By stratum (mean damage S, V0 → V4): printed 0.830 → 0.455 (44 items), handlettered 0.895 → 0.658 (19), digital 0.75 → 1.25 (2 items, not interpretable).

**Reading.** In fit-failed regions the least aggressive LaMa fill (a hole hardly larger than the text strokes) removes most of the *major* defects of the baseline at a small cost in readable remnants (+2.3 points, within the limit), while the classical fills (Telea, Navier–Stokes) avoid major defects too but leave a faint defect on almost every item (88–91 % minor), and flat median fill leaves more text. The result points at fill *size*: the baseline's fill area in these regions reaches into the surroundings and LaMa invents structure there; a minimal fill damages less. Calibration note: the absolute rates here (baseline 30 % major) are not comparable with §18's (12.3 %): the graders compared five candidates side by side, which makes defects more visible; only the differences between variants are meaningful.
**Limits:** 65 items from 26 pages (printed aged pages dominate: *Blazing Comics* about a third); two model graders who both lost images from context; the screening ran outside the Rust code (a winner needs its implementation: separate fill radii for failed-fit regions, a change to `inpaint_page`/profile semantics, i.e. Spec-sensitive); only failed regions were varied, so nothing is known about applying the minimal fill to fitted regions; before/after crops, not full pages.
**Outcome per §21:** stage 2 is due for V4: a held-out confirmation on new pages that contain fit-failed regions, with its own pre-registration (new pages; the same variants V0 and V4, plus a check that the minimal fill does not harm fitted regions if it were applied globally).

**Post-hoc subgroup look at stage 1 (not pre-registered; small cells; hypothesis-generating only).** Among the 65 fit-failed items, V0 → V4 (S = mean damage, major %; V4 better/worse/tied items):
| Subgroup | items | V0 S, major % | V4 S, major % | V4 better/worse/tied |
|---|---:|---|---|---|
| failed and adjacent (nearest text box ≤ 40 px) | 52 | 0.87, 31.7 % | 0.44, 6.7 % | 25 / 6 / 21 |
| failed and isolated (gap > 40 px) | 13 | 0.77, 23.1 % | 0.92, 30.8 % | 4 / 4 / 5 |
| container regular (both taggers) | 22 | 0.73, 25.0 % | 0.52, 9.1 % | 10 / 5 / 7 |
| container irregular (both taggers) | 20 | 1.12, 40.0 % | 0.50, 5.0 % | 13 / 1 / 6 |
| background std ≥ 25 | 47 | 0.90, 34.0 % | 0.57, 16.0 % | 22 / 8 / 17 |
| background std < 25 | 18 | 0.69, 19.4 % | 0.44, 0.0 % | 7 / 2 / 9 |
Reading: V4's benefit is concentrated in the failed-and-adjacent and irregular-container items; on the 13 failed-and-isolated items it shows no benefit (text remnants 0 → 15 %). With n = 13 this may be noise, but it is the first hint that the failed-fit class itself may split into sub-classes that want different handling, which is what stage 2 should test with enough items per class.

## 23. Failed-fit handling, stage 2: class-aware confirmation on new pages (criteria frozen BEFORE any stage-2 page is cleaned, scanned or rendered)

**Aim (maintainer's direction: handle by class, not one global profile).** Confirm on new pages what §22 found on 65 items and test the class structure suggested by its post-hoc look: which fill to use for (a) fitted regions, (b) fit-failed and adjacent regions, (c) fit-failed and isolated regions; and whether a single global setting would do (a control that shows whether classification is needed at all).

**Pages.** 45 new pages from sources not used before (`e2e/stage2/stage2_frozen_v01.json`): 34 aged-printed (EN: *Abbott and Costello* #2, *Daredevil Comics* #1, *America's Greatest Comics* #1, *Atomic War!* #3; ES: *Dick Tracy* N°91, *Lorenzo y Pepita* N°249 and N°85) and 11 modern-digital *Pepper&Carrot* pages (control). Licences: only *Pepper&Carrot* is creator-stated (CC BY 4.0); the others are uploader-asserted public-domain marks, probably still in copyright: local testing only, only scores are committed.

**Runs and candidates.** B0 = `clean` with the recommended profile; B1 = the same profile with the minimal fill radii (1/2/0.01/1/1) for everything (a full pipeline run); V4c = B0 with every failed region's rectangle replaced by the V4 rendering (§21); V4a = like V4c but only for failed regions classed adjacent. All with the onnx build of `2d0f5fe`, `--keep-cache`.

**Items and classes.** Items = DB lines readable on the original page (confidence ≥ 0.8, ≥ 3 letters/digits) that overlap a B0 masking region. Class **fit** = region not failed; **fa** = failed and adjacent (the region's text box(es) lie within 40 px of a text box outside the region); **fi** = failed and isolated. Up to 60 items per class (all if fewer; seed 20261207), weights = population / sample. If class *fi* has fewer than 30 items, more pages are added (only pages, before any grading).

**Review.** Two independent blind model readers; each image = original crop + the four candidates in a seeded random order; per item *applicable* (original shows story text) and per candidate damage (none/minor/major, §17 rubric) and *text remaining*. Scores S, major share, text-remaining rate, sign test: as §21.

**Rules (fixed now).** *Beats baseline* (as §21): S lower by ≥ 0.20, major share lower by ≥ 4 points, text-remaining not higher by > 3 points, ≥ 60 % of non-tied items better.
- **R1 (fit class):** B1 does **not harm** fitted regions if S(B1) − S(B0) ≤ 0.10, major share not higher by > 2 points, text-remaining not higher by > 3 points.
- **R2 (fa class):** V4 (V4c = V4a here) beats B0.
- **R3 (fi class):** V4c beats B0 → V4 for all failed regions; if it does not, keep B0 for isolated failed regions (V4a).
- **R4 (control, modern pages):** none of B1, V4c, V4a is worse than B0 by ΔS > 0.10.
- **Decision.** (P) If R1 holds and B1 beats B0 on both failed classes → a profile-only change (global minimal radii) suffices; classification is unnecessary. (C) Else if R2 holds → class-specific handling (V4 for failed regions per R3; baseline for fitted regions): an implementation task, Spec-sensitive. (N) Else no change.
Limits stated in advance: model readers; aged pages are 34 of 45 and cover 7 issues; the V4 renderings come from outside the Rust code; classes are the pipeline's own flags and a 40 px gap, nothing more.

## 24. Failed-fit handling, stage 2: results (run once, rules of §23; `e2e/stage2/stage2_results_v01.json`)

45 new pages (34 aged-printed, 11 modern *Pepper&Carrot* control), B0 and B1 full `clean` runs (onnx build of `2d0f5fe`; the environment restarted twice during the first attempts and the runs were redone in resumable batches, no result affected). Readable text lines overlapping a B0 masking region: **1,511**; by class **fit 450, fa 693, fi 368** (so on these aged pages 70 % of such lines fall in fit-failed regions; the extension rule was not triggered). Sample 60 per class (180 items); 173 items were judged applicable (story text) by both blind model graders; damage agreement 78 % over candidates. Both graders reported that older images were pruned from their context (grader B recorded grades at first view for items 0–131 and 135–136).

| Class | items | B0 → B1 (global minimal) | B0 → V4c | B0 → V4a |
|---|---:|---|---|---|
| **fit** (fitted regions) | 57 | S 0.105 → 0.105; major 0.9 → 0.9 %; text 1.8 → 1.8 %; 0 better / 0 worse / 57 tied | S 0.105 → 0.140; major 0.9 → 2.6 % | same as V4c |
| **fa** (failed, adjacent) | 58 | **S 1.371 → 0.741; major 50.9 → 13.8 %; text 5.2 → 0.9 %; 42 better / 6 worse / 10 tied (87.5 %)** | S → 0.612; major → 6.9 %; text → 2.6 %; 95.2 % better | S → 0.603; major → 5.2 %; 95.2 % better |
| **fi** (failed, isolated) | 58 | **S 0.853 → 0.586; major 23.3 → 7.8 %; text 2.6 → 2.6 %; 25 / 13 / 20 (65.8 %)** | S → 0.707; major → 12.9 %; 22 / 19 / 17 (53.7 %) | S → 0.828; major → 22.4 %; 6 / 3 / 49 |
| control (modern, 13 items) | 13 | no change (S 0.04 → 0.04) | S 0.04 → 0.104 | no change |

**Rules of §23:**
- **R1 (B1 does not harm fitted regions): met.** B1 changed nothing on the 57 fitted items (all tied).
- **R2 (V4 beats B0 on fa): met** (V4c/V4a: S better by 0.76 / 0.77, major 50.9 → 6.9 / 5.2 %, 95.2 % of non-tied items better).
- **R3 (V4c beats B0 on fi): not met** (S better by 0.147 < 0.20, 53.7 % < 60 %); V4a leaves isolated regions essentially unchanged.
- **B1 beats B0 on both failed classes: yes** (fa: S +0.629, major −37.1 points, 87.5 % better; fi: S +0.267, major −15.5 points, 65.8 % better, text-remaining unchanged).
- **R4 (control, modern pages): met** (no candidate worse than B0 by more than 0.10).
- **Decision matrix → (P): a profile-only change (global minimal fill radii) suffices; classification is not needed for this setting.** B1, the full-pipeline run with radii 1/2/0.01/1/1 for everything, beat the baseline on both fit-failed classes, left fitted regions untouched, and did at least as well as the class-specific V4 renderings (better than V4c on the isolated class).

**Reading.** On these aged EN/ES pages the baseline is much worse than on the earlier 51-page sample (fit-failed and adjacent items: 50.9 % graded major), and a minimal fill removes most of it. The maintainer's class idea held for the *description* (fit-failed regions are the damaged class; adjacency amplifies it) but not for the *remedy*: the same minimal-fill setting is better or equal in every class, so no class-specific handling is required for this lever. **Limits:** model graders (agreement 78 %, images dropped from context); the new pages are mostly aged US and Latin-American comics; the numbers are about crops of removed lines, not whole pages at reading size; B1 was run only on EN/ES pages: **nothing is known about radii 1/2 on the Japanese/Vietnamese manga pages on which the recommended profile's current radii (3/6) were chosen**; the earlier opt-in profile therefore stays unchanged until that is checked; absolute damage rates depend on side-by-side grading and are not comparable with §16/§18.

## 25. Do the minimal fill radii harm manga? (criteria frozen BEFORE any manga page is cleaned with the aged-print profile or graded)

**Question.** §24 measured the minimal fill (radii 1/2/0.01/1/1, now the aged-print profile) on English/Spanish pages only. The recommended profile's radii (3/6/0.05/3/2) were chosen on manga. Does the minimal fill harm manga?

**Pages.** The 15 manga pages used so far (`e2e/manga/manga_frozen_v01.json`): 10 pages of one Japanese series (`jp-page17…41`, the pages on which the recommended profile was tuned) and 5 pages with Vietnamese text (`vi-page101…105`). **Runs:** B0 = `clean` with the recommended profile (`--keep-cache`); B1 = `clean` with the aged-print profile; onnx build of `2d0f5fe`.

**Items and review.** The pipeline's own text boxes from the B0 cache; a seeded random sample of up to 80 (seed 20261209), weights = population / sample; the failed flag of the covering region is recorded. One image per item (original crop, then B0 and B1 in a seeded random order, 12 px margin); two independent blind model graders; per item *applicable* (story text), per candidate damage (none / minor / major, §17 rubric) and *text remaining*.

**Rules (fixed now).** **M1 (no harm)**, overall and in the failed-region subgroup (if it has ≥ 10 items): S(B1) − S(B0) ≤ 0.10, major share not higher by more than 2 points, text-remaining rate not higher by more than 3 points. **M2:** if M1 holds, the recommended profile's five radii are changed to 1/2/0.01/1/1 (one profile; the aged-print profile becomes redundant). **M3:** if M1 fails, the recommended profile stays and the aged-print profile remains a separate opt-in for printed/aged EN/ES comics.
Limits stated in advance: model graders; crops, not whole pages; the Japanese pages are the ones the current radii were tuned on, so a no-harm result there is a conservative test for B0 and a fair one for B1; the Vietnamese pages are 5 only.

## 26. Manga check of the minimal fill radii: results (run once, rules of §25; `e2e/manga/manga_results_v01.json`)

15 manga pages (10 Japanese, 5 Vietnamese), B0 = recommended profile (radii 3/6/0.05/3/2), B1 = aged-print profile (1/2/0.01/1/1); the pipeline's own text boxes: population 128, 80 sampled (15 in failed-fit regions), 75 judged applicable by both blind model graders (damage agreement 93.3 %). Grader A wrote its output file to the scratchpad root instead of the requested path (verified: valid, 80 entries, ids match, written during its run; copied).

| Subgroup | items | S B0 → B1 | major % B0 → B1 | text remaining % B0 → B1 | B1 better / worse / tied | M1 no harm |
|---|---:|---|---|---|---|---|
| **overall** | 75 | 0.113 → 0.247 (+0.133) | 2.7 → 8.7 | 2.7 → 8.0 | 4 / 9 / 62 | **no** |
| **failed-fit regions** | 14 | 0.571 → 1.321 (+0.750) | 14.3 → 46.4 | 0.0 → 28.6 | 3 / 9 / 2 | **no** |
| fitted regions | 61 | 0.008 → 0.000 | 0.0 → 0.0 | 3.3 → 3.3 | 1 / 0 / 60 | yes |
| Japanese | 53 | 0.104 → 0.226 (+0.123) | 1.9 → 6.6 | 0.0 → 4.7 | 3 / 7 / 43 | no |
| Vietnamese | 22 | 0.136 → 0.295 (+0.159) | 4.5 → 13.6 | 9.1 → 15.9 | 1 / 2 / 19 | no |

**Rule M1 fails** (overall S +0.133 > 0.10, major +6.0 points > 2, text remaining +5.3 > 3; in the failed-fit subgroup much worse). **Decision (M3): the recommended profile stays unchanged; the aged-print profile remains a separate opt-in for printed/aged English and Spanish comics.** On manga the minimal fill is as good as the larger one where the fit succeeds (fitted regions unchanged) but **worse where the fit fails** (14 items: major 14.3 → 46.4 %, text left 0 → 28.6 %): on manga the same lever that helps aged paper makes the fill too small to cover the text and its screentone surroundings.

**Reading.** The best fill size for fit-failed regions depends on the content: small on aged printed paper (§24), larger on manga (§§ earlier: the 3/6 radii were chosen on these pages). So the maintainer's class idea returns, but one level up: not "adjacent vs isolated" but *which kind of noisy background* the failed-fit region sits on. A future study could try to tell the two apart automatically (for example by the statistics of the surrounding noise: low-contrast paper grain versus high-contrast screentone), or simply let the user choose the profile per book, which is what the two profiles do today. **Limits:** 14 failed-fit items on manga (small); model graders; the Japanese pages are the ones the recommended radii were tuned on (a conservative test for B1 only in the sense that B0 is at its best there).

## 27. One profile that picks the fill size by background type: feasibility (criteria frozen BEFORE the 7 extra manga items are graded and before any feature is computed)

**Question (maintainer, 2026-12-01: "research #3 and find a way to implement it").** §24 and §26: in fit-failed regions the minimal fill (B1, radii 1/2/0.01/1/1) is much better on aged printed paper, the recommended fill (B0, 3/6/0.05/3/2) is better on manga. Can a rule on the background statistics of the failed region choose between B0 and B1 *per region*, so that a single profile gets the better of both?

**Data.** Fit-failed items with grades for both settings: *aged* = the stage-2 `fa`/`fi` items judged applicable (about 116, 7 issues); *manga* = all 22 manga text boxes lying in failed regions (15 already graded in §26 plus the 7 not sampled then, which are rendered and graded now by the same two blind graders and protocol as §26; sources: Japanese series, Vietnamese pages). Outcome per item: d = S(B1) − S(B0) (S = mean of the two graders' damage, 0/1/2).

**Features (fixed now).** Computed on the original page over the region's background patch (the failed region's rectangle minus the raw text mask dilated by 3 px): F1 ink fraction (grey < 100), F2 edge density (mean Sobel magnitude), F3 tonal range (p95 − p5), F4 periodicity (maximum normalised autocorrelation of the mean-removed patch at lags 3–12 px; screentone/hatching regularity), F5 the pipeline's own region `std_deviation`.

**Rule form and evaluation.** Per feature one threshold and one direction (B1 on one side, B0 on the other), chosen on the training sources to minimise the source-averaged S of the choice; leave-one-source-out cross-validation over the 9 sources; reference points always-B0, always-B1 and the per-item oracle. AUC of each feature for "B1 better" vs "B1 worse" is also reported.

**Gate G-A.** For the best feature (lowest pooled cross-validated S), the cross-validated mean S on **each** content type is within 0.05 of the better fixed setting for that type (aged: ≤ S(always-B1) + 0.05; manga: ≤ S(always-B0) + 0.05). Both → feasible: go on to the implementation experiment (an out-of-tree, env-gated Rust patch choosing radii per region, run end to end and graded blind as in §24/§26, with its own pre-registration). Otherwise not feasible: keep the two profiles.
Limits stated in advance: 22 manga items from 2 sources (the weakest part); model graders; simulated choice (it reuses the B0 and B1 grades of the same item, which is exact for a per-region choice except for interactions between neighbouring regions); features are cheap proxies, not a model.

## 28. Adaptive fill size: result of the feasibility step (gate G-A) and a second, "try-and-check" idea (criteria frozen BEFORE any new feature is computed)

**Result of §27 (run once; scripts and table in `e2e/adaptive/`).** 137 fit-failed items with grades for both settings (116 from the aged stage-2 pages, 21 manga; 10 sources: the 7 aged issues, 2 manga sources, plus 2 items from a *Pepper&Carrot* page that the stage-2 classes had included; two manga items were not judged applicable). Reference (mean damage S, lower = better): aged — always-B0 1.112, **always-B1 0.664**, per-item oracle 0.539; manga — **always-B0 0.548**, always-B1 1.381, oracle 0.429.
Leave-one-source-out cross-validated S of the rule "pick B1 on one side of a threshold" (aged / manga / source-balanced): F1 ink fraction 0.707 / 0.786 / 0.717; F2 edge density 0.789 / 0.976 / 0.811; F3 tonal range 0.845 / 1.381 / 0.926; F4 periodicity 0.733 / 1.381 / 0.832; F5 region std 0.737 / 1.333 / 0.812. AUC for "B1 better vs worse": F1 0.74, F2 0.73, F5 0.66, F3 0.56, F4 0.50.
**Gate G-A fails:** the best feature (F1) is within 0.05 of always-B1 on the aged pages (0.707 ≤ 0.714) but **not** within 0.05 of always-B0 on manga (0.786 vs 0.548 + 0.05). Even *in-sample* (best threshold fitted on all the data, not cross-validated) no single feature gets both within 0.05: F1 gives aged 0.746 / manga 0.643; F2 aged 0.793 / manga 0.548; F5 (the pipeline's own noise measure) cannot separate them (median 29 on aged, 54 on manga, broad overlap). **Reading: background statistics of the failed region (ink fraction, edge density, tonal range, periodicity, noise level) do not tell aged-paper regions from manga regions well enough; with 21 manga items from 2 sources the data are also thin.** Per §27's gate: not feasible, so the "implementation experiment" that depended on it is not started.

**Second idea (from the failure mode).** On manga the minimal fill fails because it is too small to cover the text (text left 0 → 28.6 %, major damage 14 → 46 %). Instead of classifying the background, *try the small fill first and check whether the text survived*: if a clearly visible part of the original text strokes is still dark in the result, fall back to the larger fill. This needs no classifier, only a render-and-check step per failed region (about twice the LaMa work for those regions).
**Frozen now (`e2e/adaptive/adaptive_check_frozen_v01.json`):** F6 survival = among the pixels of the item's region that belong to the raw text mask and were dark in the original (grey < 110), the share still dark in the B1 output; F7 untouched = the share of text-mask pixels whose grey value changed by less than 30. Same table, same one-threshold rule, same leave-one-source-out and the same gate (G-B = G-A applied to the better of F6/F7): aged within 0.05 of always-B1 **and** manga within 0.05 of always-B0.

## 29. Adaptive fill size: result of the try-and-check idea (gate G-B, run once; `e2e/adaptive/adaptive_results_v01.json`)

Same 137-item table (116 aged, 21 manga, 10 sources), features F6 and F7 computed from the B1 outputs. Leave-one-source-out cross-validated S (aged / manga / source-balanced): **F6 survival 0.733 / 0.810 / 0.687**; F7 untouched 0.763 / 1.214 / 0.834. Reference: always-B1 0.664 on aged, always-B0 0.548 on manga. **Gate G-B fails**: aged 0.733 > 0.664 + 0.05, manga 0.810 > 0.548 + 0.05 (the best feature, F6, is not within 0.05 on either content type; AUC for "B1 better vs worse" 0.64). Descriptive: F6 is almost the same where B1 was better than B0 (median 0.000, 71 items) and where it was worse (median 0.001, 33 items); aged median 0.000, manga median 0.006. **The dark text strokes do not survive the minimal fill even on manga**: the damage and the readable remnants graded on manga come from something the dark-pixel check does not see (lighter ghost strokes, altered tone or hatching around the removed text).

**Conclusion of the adaptive-fill study.** Neither automatic signal tried (background statistics of the failed region: §28; text survival after the small fill: this section) lets one profile choose the fill size per region and match the better setting on both aged printed comics and manga. The implementation experiment that depended on a passed gate is **not started**. What remains valid: the choice of fill size depends on the material, and the two profiles (recommended; aged-print) with the README guide let the user pick per book. **Possible later directions, not started:** (a) a page-level choice (for example colour versus grayscale, or script) rather than a region-level one, which needs its own pre-registered test; (b) a learned region classifier on more manga data (21 manga items from 2 sources are too few); (c) another per-region signal not tried here (seam/edge continuity between the filled area and its surroundings; consistency with the neighbouring screentone). **Limits:** 21 manga items; model graders; the simulated choice reuses the grades of the same item (exact for a per-region choice up to interactions between neighbouring regions).

## 30. Confidence gate 0.7: what does it add, and how often is that not text? (criteria frozen BEFORE the gate runs and before any rescued block is seen)

**Question (maintainer, 2026-11-30: "how do we know when to use 0.7?").** The gate keeps a detector block whose confidence is ≥ 0.7 even when its mask coverage is < 0.1 (which the fixed rule drops). It is automatic per block, so the practical question is whether leaving it on is safe: how many of the blocks it adds are not text? On the Japanese series it added 10 blocks, all real text (dot ellipses, "!", single kana, narrow vertical columns, thin-stroke dialogue); on 5 Vietnamese manga pages it added nothing; nothing is known for English/Spanish.

**Method** (`e2e/gate/gate_frozen_v01.json`). Detection only, no inpainting, on 115 pages: 96 EN/ES pages (the 51 pages of §13 plus the 45 stage-2 pages), 10 Japanese manga pages, 5 Vietnamese pages and 4 *Little Nemo* pages. G0 = the experiment build with the environment unset (current behaviour); G1 = the same binary with `PC_CONF_GATE=0.7` (keep when coverage ≥ 0.1 **or** confidence ≥ 0.7); recommended profile; rescued blocks = blocks in G1 not in G0. All rescued blocks (a seeded sample of 300 if more) are labelled by two independent blind model graders: *text* (story lettering, even a single character or punctuation mark), *sfx_or_title*, *not_text*, *unclear*; consensus or "disputed" (a range).

**Quantities and rules (fixed now).** P1 precision (EN/ES: share of rescued blocks labelled text), P2 false-positive burden (EN/ES: rescued blocks labelled not-text per page), P3 rescued blocks per page, P4 per stratum.
- **A (always on, proposed as default in the recommended profile):** EN/ES has ≥ 20 rescued blocks, P1 pessimistic end ≥ 85 %, P2 pessimistic end ≤ 0.3 per page, and manga_jp P1 pessimistic end ≥ 85 % (if it has ≥ 10 blocks).
- **B (profile key, off by default):** otherwise, if P1 pessimistic end ≥ 60 %.
- **C:** otherwise do not pursue.
- **D (underpowered):** fewer than 20 rescued blocks on EN/ES: no conclusion for EN/ES; the gate stays unscheduled.
Limits stated in advance: model graders; a rescued block labelled "text" is a gain only if cleaning then removes it (not measured here; on manga §5 of the earlier table showed residual 11 → 3 with the gate); the experiment binary was built from an earlier commit with the same detection code; whether the gate helps is a different question from whether it is safe.

## 31. Confidence gate 0.7: results (run once, rules of §30; `e2e/gate/gate_results_v01.json`)

Detection-only runs G0 (current rule) and G1 (`PC_CONF_GATE=0.7`) on 115 pages (all 115 runs completed, no errors). **The gate added 23 blocks in total**: EN/ES (96 pages) **9**, manga_jp (10 pages) **10**, *Little Nemo* (4 pages) **4**, Vietnamese (5 pages) **0**. All 23 were labelled by two blind model graders (agreement 95.7 %).

| Group | pages | blocks added | per page | text | sfx/title | not text | disputed | P1 precision (pess–opt) | blocks labelled not-text per page |
|---|---:|---:|---:|---:|---:|---:|---:|---|---|
| **EN/ES (gating)** | 96 | 9 | 0.09 | 3 | 5 | **0** | 1 | 33.3 – 44.4 % | 0.00 |
| manga_jp | 10 | 10 | 1.00 | **10** | 0 | 0 | 0 | 100 % | 0.00 |
| tiny (Little Nemo) | 4 | 4 | 1.00 | 3 | 1 | 0 | 0 | 75 % | 0.00 |
| Vietnamese | 5 | 0 | 0 | – | – | – | – | – | – |

**Rule outcome: D (underpowered): the gate adds fewer than 20 blocks on EN/ES (9), so the frozen rules give no conclusion for EN/ES.** What the numbers do say: (1) on EN/ES the gate hardly ever fires (0.09 blocks per page); (2) of the 9 blocks it added, none was drawn art mistaken for text (0 of 9 labelled not-text) but five were sound effects, titles or logos (*Lorenzo y Pepita* title block, *Atomic War!* and *Daredevil* lettering, a *Monje* sign) and only 3 were dialogue (with 1 disputed): its "precision" for story text is low on EN/ES simply because it mostly finds display lettering there; (3) on manga it fires about once per page and all 10 additions were story text (dot ellipses, "!", single kana, narrow columns, thin-stroke dialogue), the case for which it helps; (4) the added blocks that were sfx/title had mask coverage near zero (0.0002 – 0.0017 on four of five), the text blocks 0.044 – 0.083 — a hint (not tested, not pre-registered) that a small lower coverage bound alongside the confidence test would drop most display lettering.

**Reading for "when to use 0.7".** It is an automatic per-block rule; no per-book decision is needed to *use* it. The measured risk is low (no art false positives in 23 blocks), the measured benefit is concentrated in manga with sparse text, and on EN/ES it mostly touches display lettering whose cleaning is a policy decision (sound effects have been left alone so far). Whether to adopt it by default is therefore a maintainer judgement, not something the frozen rules settle. Implementing it would still need a new config key (`min_mask_coverage` is a fixed constant today) plus a change to the detector's filtering: Spec-sensitive. **Limits:** 9 EN/ES blocks only; model graders; whether a rescued text block is then cleaned well was not measured here (earlier, manga: residual text 11 → 3).

## 32. Are the "rescued" blocks really sparse text, or merged/loose boxes? (criteria frozen BEFORE any rescued block is re-measured)

**Why.** After the §31 example image the maintainer noticed that one rescued block (`mg__jp-page17`, box 482,98–531,395, coverage 0.072) is really three or four separate text clusters inside one tall box; each cluster alone has coverage 0.116 / 0.15 / 0.12 and would pass the 0.1 rule. If that is common, "the 0.7 gate rescues sparse text" (§31) was a mis-description: the gate would be compensating for boxes that are too large, and the cheaper fix would be box splitting or tightening, not a confidence rule. Disclosure: that one block, and the gap value 6 px I used on it, were seen before this freeze; no other rescued block has been re-measured.

**Method** (`e2e/gate/split_frozen_v01.json`, `e2e/gate/split_rescued.py`). Population: all 23 rescued blocks of §30 (9 EN/ES, 10 manga, 4 Nemo), no sampling. For each, take the detector's raw mask (before the coverage filter; regenerated with the dump build, the gate-run caches are gone) inside the box and split the box along its longer side wherever the mask is empty for at least 6 px (sensitivity 3 and 10); specks under 20 mask pixels are ignored; a cluster's coverage = mask pixels / (cluster length × full box width). Categories, in this order: **E** no mask pixels; **M** ≥ 2 clusters, all with coverage ≥ 0.1; **P** ≥ 2 clusters, some but not all ≥ 0.1; **L** the tight bounding box of the block's mask pixels has coverage ≥ 0.1; **S** none of these (genuinely sparse).

**Rules (fixed now; primary gap 6 px only).** *shape_problem* if (M + L) ≥ 50 % of N; *genuinely_sparse* if S ≥ 50 % of N; otherwise *mixed*. The 3 and 10 px runs are sensitivity only; if the verdict differs at either, the result is reported as unstable. No significance test (N = 23): counts are reported as counts. No text labels are re-graded; §31's labels stand.

**Limits stated in advance:** a cluster passing 0.1 after splitting is not proof that the detector *would* split there (it is a property of the mask, not of the detector); the 20 px and gap values are chosen by me, not tuned; 23 blocks; nothing here changes the product.

## 33. Amendment to §32: the first run used the wrong coverage formula (criteria for the corrected run frozen BEFORE it is run)

**What happened.** The §32 run (`split_rescued.py`, frozen commit c3146c5) gave E 9, M 1, P 4, L 5, S 4, verdict *mixed*. A sanity check I had not frozen showed it is not valid: the script binarised the detector mask at > 127, but the detector's coverage is `mean(mask)/255` on a soft grey mask (`crates/pc-detect/src/lib.rs:56`). For 9 of the 23 blocks the binarised mask reproduced neither the recorded coverage nor the 0.1 comparison (e.g. Nemo p340: recorded 0.0745, binarised 0.0), so the E/L/S categories of §32 are **not usable and are not used for any conclusion**; the file `split_results_v01.json` is kept as a record of the flawed run.

**Corrected method** (`e2e/gate/split_frozen_v02.json`, `e2e/gate/split_rescued_v02.py`). Same 23 blocks, same categories and verdict rules as §32. Every coverage (block, cluster, tight box) now uses the detector's own formula; a presence threshold (mask ≥ 64; sensitivity 16 and 128) is used only to locate clusters and the tight box; gap 6 px. An **instrument check** is part of the run: each block's recomputed whole-block coverage must equal the recorded coverage within 0.002, otherwise the block is category X and excluded from the verdict.

**Disclosure.** The v01 counts and the page17 numbers were seen before this freeze, so this is not blind; the presence threshold 64 and its sensitivities were fixed here without looking at the soft-mask distribution of any rescued block. Limits as in §32.

## 34. Result of the corrected split run (§33): is the gate compensating for bad boxes?

Instrument check passed for all 23 blocks (recomputed coverage = recorded within 0.002; X = 0). Counts, primary presence threshold 64 (sensitivity 16 / 128), `e2e/gate/split_results_v02.json`:

| | E (no mask) | M (all clusters ≥ 0.1) | P (some clusters ≥ 0.1) | L (tight box ≥ 0.1) | S (sparse) | M + L |
|---|---|---|---|---|---|---|
| T = 64 (primary) | 5 | 2 | 4 | 10 | 2 | **12 / 23** |
| T = 16 | 3 | 1 | 3 | 8 | 8 | 9 / 23 |
| T = 128 | 9 | 1 | 4 | 8 | 1 | 9 / 23 |

By stratum at T = 64: EN/ES E 4, M 1, L 3, S 1; manga E 1, M 1, P 3, L 4, S 1; Nemo P 1, L 3.

**Frozen verdict:** *shape_problem* at the primary threshold (12 of 23 = 52 %, 12 is the minimum that passes the 50 % rule), but **unstable**: at both sensitivities the verdict is *mixed* (9 of 23 = 39 %). Read together:
- About **40–50 % of the rescued blocks** (the M and L categories) would be kept by the plain 0.1 rule if the detector's box were split into its clusters (M) or tightened to the ink (L): for them the 0.7 gate repairs a box that is too large or too loose, not sparse text. The maintainer's page17 observation generalises, but only to about half, not to "all".
- **P (3–4 blocks):** after splitting, some clusters still fail 0.1; the gate would still be needed for part of the block.
- **S (1–8 blocks, depends on the threshold):** genuinely sparse even in a tight box.
- **E (3–9 blocks, depends on the threshold; 4–5 EN/ES at the primary):** the box contains almost no mask. These are blocks the detector sees with confidence ≥ 0.7 but the mask does not support; whether they are text the mask missed or detections without text was **not** re-checked here (§31 labels: EN/ES 3 dialogue, 5 sfx/title/logo, 1 disputed). They are the blocks for which the confidence rule is the only thing that would keep them.
- Sensitivity moves the answer a lot (S from 1 to 8 as the presence threshold goes from 128 to 16), so the honest summary is a range, not the primary count alone.

**What this does and does not change.** It corrects §31's wording: "the gate rescues sparse text" is true for roughly the P/S/E blocks only; about half are box-shape effects. It does **not** show the gate is unsafe (§31's 0/23 art false positives stands) and it does not show a split/tighten step would work: that is a property of the mask, not of the detector (limit stated in §32); implementing box splitting would be a detector change (Spec-sensitive) and was not tried. The two decisions in the backlog remain open and are now three: adopt 0.7; tighten/split boxes instead or as well; or leave both.

## 35. Splitting into 2-D connected clusters instead of 1-D strips (criteria frozen BEFORE the run)

**Why.** §34 splits a box into strips along its longer side only; text laid out in two directions in one box (several vertical columns side by side in a wide box) is not separated. The maintainer asked what happens with a method that also separates clusters across the short side.

**Method** (`e2e/gate/split_frozen_v03.json`, `e2e/gate/split_rescued_v03.py`). Same 23 blocks and detector masks as §34. Present pixels = mask ≥ 64; dilate with a (2r+1)² square, r = 3 px; label 8-connected components; each present pixel takes its component's label; components with < 20 present pixels are dropped. Cluster coverage = the detector's formula over the cluster's rectangle, under two conventions reported side by side: **tight** (bounding box of the cluster's present pixels; primary) and **padded** (tight grown by 4 px per side, clipped to the block; closer to a real detector box). Categories E/M/P/L/S as §32, with L meaning exactly one cluster ≥ 0.1. Instrument check as §33 (X excluded). Sensitivity, one parameter at a time: threshold 16 or 128; radius 1 or 6. Verdict rule as §32 applied to the primary (tight, r 3, T 64) only.

**Stated in advance.** Tight boxes are ink-dense, so the tight convention is expected to push most blocks into M/L and to overstate how fixable the boxes are; the padded convention is the more realistic reading, so its counts decide how the result is worded even though the frozen verdict rule uses tight. Also reported: how many blocks change category relative to §34. The v02 results were seen before this freeze. Limits as §32: a property of the mask, not of the detector.

## 36. Result of the 2-D connected-cluster split (§35)

Instrument check 23/23 (X = 0). `e2e/gate/split_results_v03.json`. Counts (E / M / P / L / S) and M + L:

| run | tight | padded |
|---|---|---|
| primary (T 64, r 3) | 5 / 9 / 1 / 6 / 2, **M+L 15** | 5 / 9 / 1 / 4 / 4, **M+L 13** |
| T 16 | 3 / 5 / 3 / 6 / 6, 11 | 3 / 5 / 3 / 2 / 10, 7 |
| T 128 | 9 / 8 / 0 / 4 / 2, 12 | 9 / 8 / 0 / 4 / 2, 12 |
| r 1 | 5 / 10 / 0 / 6 / 2, 16 | 5 / 9 / 1 / 4 / 4, 13 |
| r 6 | 5 / 9 / 1 / 6 / 2, 15 | 5 / 9 / 1 / 4 / 4, 13 |

**Frozen verdict (primary, tight):** *shape_problem* (15 of 23 = 65 %). Wording is decided by the padded convention, as stated in advance: 13 of 23 (57 %) at the primary setting, and the verdict is *shape_problem* in 9 of 10 runs, *mixed* only at threshold 16 (11 tight / 7 padded of 23). The dilation radius (1, 3, 6) hardly matters; the presence threshold matters most (M + L from 7 to 13 across 16 / 64 / 128 in the padded convention).

**Versus the 1-D split (§34):** 10 blocks (tight) / 12 (padded) change category. The main change is that M rises from 2 to 9 and P falls from 4 to 1: blocks the strips left half-failing (several Japanese columns, one Spanish multi-line balloon, a Nemo word block) separate into clusters that each pass 0.1 once clusters are also separated across the short side. The five E blocks are unchanged.

**Caveats found in the data.** (1) Two Nemo blocks (p340, 26 × 40 and 32 × 20 px) were L under §34 but S here with no cluster: their ink is under the 20-pixel cluster minimum, so the result for very small boxes depends on that parameter. (2) The single block `es-comicel-p04` (a wide balloon) splits into five clusters but is P: two clusters pass easily, three sit at 0.06–0.17 (padded). (3) The tight convention passes more than the padded one by construction (S 2 vs 4); read the padded number as the realistic one.

**Reading.** Splitting in two dimensions supports §34's direction more strongly: roughly 55–65 % of the rescued blocks would be kept by the plain 0.1 rule if the box were split into clusters and drawn near the ink, 30–45 % would not (P, S, E). It remains a property of the mask, not of the detector; nothing has been tried inside the detector, and the product is unchanged.

## 37. End-to-end run of the shipped confidence rescue (criteria frozen BEFORE any page is cleaned with the shipped build)

**Why.** The rescue is now a profile key (commit b488470, default off, 0.7 in the two shipped profiles). Everything measured so far was detection-only or used the out-of-tree build; the reviewer's synthetic probe showed no crash for a rescued block with an empty mask, but whether a rescued block is then actually cleaned, and whether anything else on the page changes, was not measured with the shipped build and profile key.

**Method** (`e2e/rescue_e2e/rescue_e2e_frozen_v01.json`, `run_rescue_e2e.sh`, `analyze_rescue_e2e.py`). 22 pages: the 10 manga pages of the earlier out-of-tree runs (recommended profile; 3 of them have no rescued block and act as controls) and the 12 EN/ES/Little Nemo pages that contain a rescued block (aged-print profile). Arm A = the shipped profile file; arm B = the same file with exactly one line changed, `confidence_rescue_threshold` 0.7 → 0.0 (the run script asserts a one-line diff). Full pipeline, one run, no repeats.

**Metrics and rules (fixed now).** M0 instrument: A's blocks minus B's blocks over all pages equals the 23 recorded rescued blocks exactly; pages with none are identical in block list. M1: no page fails or lacks output in A but not B. M2 collateral: pixels differing between A and B outside the rescued rects grown by 136 px (128 LaMa context + 8 JPEG alignment) must be 0 on every page; control pages must be pixel-identical. M3: a rescued block is *cleaned* if ≥ 10 % of its rect pixels change by > 24 grey levels. M4: `residual-check` residual count per cleaned page, A vs B; primary reading the manga sum. M5: the orchestrator labels every rescued block on a before/B/A crop sheet: text_removed_clean / text_removed_artefact / text_unchanged / non_text_damaged. **PASS** = M0 and M1 = 0 and M2 on every page and manga residual A ≤ B and ≥ 50 % of the manga rescued blocks cleaned and 0 non_text_damaged. **FAIL** = any M1, any M2 page, manga residual A > B, or any non_text_damaged. Otherwise **MIXED**, reporting each metric as it is.

**Stated in advance.** Same ten manga pages as before, so this checks the shipped build, not a new selection (earlier out-of-tree result with the gate on these pages: residual 11 → 3, context only). EN/ES residual counts carry no rule weight (the detector residual check is not validated for aged English/Spanish lettering). M5 is author-graded and not blind. B is current behaviour, so a failure common to A and B is invisible here. 22 pages, 23 blocks.

## 38. Result of the end-to-end run of the shipped rescue (§37)

Shipped build at HEAD 1852cd4 (onnx, checked), 22 pages, arm A (shipped profiles, 0.7) vs arm B (same files, rescue line 0.0). Frozen formulas applied once (`e2e/rescue_e2e/rescue_e2e_results_v01.json`); M5 labels in `rescue_e2e_m5_labels_v01.json` (author-graded, not blind; crop sheets not committed, licence).

| metric | result |
|---|---|
| M0 instrument (A minus B blocks = the 23 expected) | **holds** |
| M1 failures | **0** |
| M2 changes outside the rescued zones | **fails on 4 of 22 pages** (manga p17 5271 px, manga p40 761, Nemo p140 1845, Lorenzo y Pepita 11160); the 3 control pages are pixel-identical |
| M3 "cleaned" (>= 10 % of the rect changed by > 24) | manga **1 / 10**, other 0 / 13 |
| M4 residual (detector), manga | **A 3, B 11** (EN/ES+Nemo: A 25, B 27, no rule weight) |
| M5 visual labels, all 23 | clean 5, artefact 6, unchanged 12, **non-text damaged 0** |

**Verdict by the frozen rules: FAIL** (M2 on 4 pages; M3 below the 50 % bar). Everything below is reported next to it, not instead of it.

**Post-hoc diagnostics (looked at after seeing the numbers):**
- *M3 is a badly chosen metric.* A rescued block has mask coverage < 0.1 by definition, so text ink is under 10 % of its rect and "≥ 10 % of the rect changed" is almost unreachable (measured fractions 0.05–0.14 on blocks visibly cleaned). It is the same kind of instrument error as §33. The visual labels are the usable reading: on manga **5 of 10 cleaned cleanly, 3 more were removed with leftovers (a few leader dots), 2 untouched** (an isolated "!" and a "<" with an empty mask); on EN/ES/Nemo **0 of 13 clean, 3 removed with artefacts (a curved title with end remnants, small copyright print smeared, a lettering smear), 10 unchanged**.
- *M2 differences are small and sit inside ordinary neighbouring blocks.* In every one of the 4 pages the differing pixels lie inside a different, normally kept block (not the rescued one), with maximum grey difference 27, 55, 23 and 78 and only 1, 13, 0 and 169 pixels above 24 levels; amplified diffs show faint noise and the A and B crops look the same. My zone (rescued rect + 136 px) assumed the LaMa context window; the cause (shared fill context between neighbouring regions) is a hypothesis, not tested. So the rule failed as written, but no visible damage was found.
- *Residual 11 → 3 on manga reproduces the earlier out-of-tree result* (same pages), now with the shipped build and profile key.

**What this means.** For manga the rescue does what §31/§34 suggested and the shipped path works: no crash, no damage to non-text, residual text down from 11 to 3, with a known cost (leftover leader dots). For aged English/Spanish/Nemo pages the rescue touched 3 of 13 blocks and every touched block was degraded (partial smear or remnants) while none was cleanly improved; that is a reason to reconsider turning it on in the aged-print profile (it adds titles, sound effects and fine print, which are also a policy choice). Limits: 22 pages, one run, author-graded visuals, residual-check unvalidated on aged lettering, arm B is the current behaviour so a defect shared by A and B is invisible.

**Maintainer decision (2026-11-30), after §38:** turn the rescue off in the aged-print profile (`confidence_rescue_threshold = 0.0`, key kept in the file so the choice is visible; set 0.7 to opt in). The recommended (manga) profile keeps 0.7. The frozen test `both_recommended_profiles_turn_rescue_on_at_0_7` of this same feature (cr1) asserted 0.7 for both files; it was changed by the maintainer's decision, not to get green: it now covers the recommended profile only, and a new test pins the aged-print file at an explicit 0.0 with every other detector setting at its default.

## 39. Does the rescue help on new English pages? (criteria frozen BEFORE any new page is cleaned)

**Why.** §38 found no clean gain from the rescue on 12 EN/ES/Little Nemo pages (13 added blocks: 0 clean, 3 degraded, 10 unchanged) and the aged-print profile now ships with it off. That sample is small and was assembled for earlier studies. The maintainer asked for an end-to-end run on a few more English pages to see whether the "no gain on English" reading holds.

**Method** (`e2e/rescue_en2/rescue_en2_frozen_v01.json`, `run_rescue_en2.sh`, `analyze_rescue_en2.py`). About 14 English pages not used in any earlier measurement, fetched by an agent by type and source only (quota: 8 aged printed pages from at least 5 books, 3 modern digital, 3 display-lettering pages), local-only because of licences. Arm A = the aged-print profile with the rescue line changed 0.0 → 0.7 (one-line diff asserted), arm B = the shipped aged-print file (rescue off). Full pipeline, one run. The page list and file hashes are frozen in a second commit after the download and before the run.

**Metrics.** M0 instrument: B's blocks ⊆ A's blocks, and every added block has confidence ≥ 0.7 and mask coverage < 0.1. M1 failures. M2: pixels changed outside the rescued zones (rescued rects + 136 px); pages without a rescued block must be pixel-identical. M3 "touched" (≥ 5 pixels inside the rect differ by > 24 grey levels) is reported only; the §37 "cleaned" fraction is not used. M4 residual-check counts, reported only. M5: the orchestrator labels every rescued block on a before/B/A sheet (text_removed_clean / text_removed_artefact / text_unchanged / non_text_damaged).

**Rules (fixed now).** ENABLE_WORTH_REVISITING: ≥ 8 rescued blocks, clean ≥ 60 %, artefact + non-text damage = 0, no M1 failure. CONFIRMS_OFF: ≥ 8 rescued blocks and (clean ≤ 25 % or any non-text damage). UNDERPOWERED: fewer than 8 rescued blocks (no conclusion from the new pages alone). Otherwise MIXED. Pooled counts with the 13 non-manga labels of §38 are reported with no rule weight.

**Stated in advance.** §31 found only 9 EN/ES rescued blocks over 96 pages, so UNDERPOWERED is a real possibility, not a formality. M5 is author-graded and not blind; B is the shipped behaviour, so a defect common to both arms is invisible; residual-check is not validated on aged English lettering; a page may be dropped only if unreadable or not English, with the reason listed before the run.

## 40. Result of the new-English-pages rescue run (§39): UNDERPOWERED, and the first drawn-art false positive

14 pages (8 aged printed from 8 books, 3 modern, 3 display lettering), arm A (aged-print with the rescue at 0.7) vs arm B (shipped aged-print, off). Frozen formulas applied once (`e2e/rescue_en2/rescue_en2_results_v01.json`); labels in `rescue_en2_m5_labels_v01.json` (author-graded, not blind; sheets not committed, licence).

| metric | result |
|---|---|
| M0 instrument | holds (B's blocks ⊆ A's; every added block has confidence ≥ 0.7 and coverage < 0.1) |
| M1 failures | 0 |
| rescued blocks | **3**, on 2 of the 14 pages (crime-does-not-pay p14: 2, love-tales p17: 1); the 12 other pages are pixel-identical between A and B |
| M2 collateral | fails on 1 of 2 pages with a rescue: love-tales p17, 30,370 px differ outside the rescued zone (max grey difference 54, 39 px above 24 levels, faint noise inside neighbouring cleaned balloons as in §38) |
| M3 touched | 2 of 3 |
| M4 residual (detector) | A 10, B 10 |
| M5 labels | text_removed_artefact 1, text_unchanged 1, **non_text_damaged 1**, clean 0 |

**Frozen verdict: UNDERPOWERED** (3 rescued blocks, fewer than 8): no conclusion from the new pages alone. The rescue added far fewer blocks than on the earlier pages (3 over 14 pages, 0.21 per page).

**What the 3 blocks show.** (1) A narrow caption strip on a coloured ground: lettering partly erased and garbled, partly left. (2) A "HELP!" balloon with mask coverage 0.0: nothing changed. (3) **A box on a drawn, patterned sleeve (confidence 0.852, coverage 0.040): it is not lettering, and A repainted part of the pattern with dark smudges.** This is the first rescued block found to be drawn art in all measurements so far (§31: 0 of 23 labelled not-text; §38: 0 non-text damaged in 23 blocks), now 1 of 26 rescued blocks overall. Pooled with the 13 non-manga labels of §38 (0 clean, 3 artefact, 10 unchanged): 0 clean, 4 artefact, 11 unchanged, 1 non-text damaged, of 16; no rule weight.

**What this means.** (a) It adds a second independent line of evidence for keeping the rescue off in the aged-print profile: still no clean gain on English, and now one case of damage to drawn art. (b) It shows the failure mode exists at a high confidence (0.852) on a pattern; the recommended (manga) profile, which keeps the rescue on at 0.7, has 20 rescued manga blocks (§31, §38) with no such case, so this is a reason to watch, not yet a measured risk there. (c) Limits: 14 pages, one run, author-graded labels, sparse rescue (3 blocks), the three display pages were chosen from thumbnails, no western or standalone war comic, an unverified-rights source set (local only).

## 41. More English and Spanish pages for the rescue (two stages; criteria frozen BEFORE any new page is detected or cleaned)

**Why.** §38 and §40 together give only 16 non-manga rescued blocks (0 cleanly cleaned, 4 degraded, 1 drawn-art damage, 11 unchanged) and §40 was UNDERPOWERED. The maintainer asked for more English/Spanish pages. Because the rescue fires rarely on those pages (9 blocks on 96 pages in §31, 3 on 14 in §40), a full cleaning run on every page would be wasteful: the study runs in two stages.

**Method** (`e2e/rescue_en3/rescue_en3_frozen_v01.json`, `run_rescue_en3_stage1.sh`, `select_stage2.py`, `run_rescue_en3_stage2.sh`, `analyze_rescue_en3_stage2.py`). About 60 new pages (target: 28 English aged from ≥ 12 books, 20 Spanish vintage from ≥ 7 books, 12 modern digital 6+6, at least 8 display-lettering pages inside those), none from a book used before, fetched by an agent by type and source only, local-only. Arm A = aged-print with the rescue line at 0.7 (one-line diff asserted), arm B = shipped aged-print (off). **Stage 1:** detection only on every page, both arms; rescued = in A, not in B; rescue rate per page and per group with Wilson 95 % intervals. **Stage 2:** the full pipeline, both arms, on every page that has a rescued block plus three control pages without one (first three in file-name order), analysed as §39–§40, every rescued block labelled on a before/B/A sheet.

**Rules (new pages only, fixed now).** ENABLE_WORTH_REVISITING: ≥ 12 rescued blocks, clean ≥ 60 %, artefact + non-text damage = 0, no M1 failure. CONFIRMS_OFF: ≥ 12 rescued blocks and (clean ≤ 25 % or any non-text damage). UNDERPOWERED: fewer than 12. Otherwise MIXED. **Reported without rule weight:** the non-text-damage count with a rule-of-three upper bound when it is zero and the pooled count with the 16 earlier blocks; for every rescued block its mask coverage, confidence and label, and what a lower coverage bound would have excluded (descriptive only; no floor is adopted or tested for adoption here).

**Stated in advance.** About 60 pages are expected to give roughly 6–12 blocks, so UNDERPOWERED is a real possibility; labels are author-graded and not blind; arm B is the shipped behaviour so a common defect is invisible; page list and hashes are frozen in a second commit after the download and before stage 1; pages are not committed (licences).

## 42. Result of the larger English/Spanish rescue run (§41): UNDERPOWERED again, and a coverage floor would not separate the cases

60 new pages (34 English, 26 Spanish; 23 + 18 aged printed, 11 modern digital, 8 display), frozen at 9f126fc. Stage 1 (detection only, both arms) `rescue_en3_stage1_results_v01.json`; stage 2 (full pipeline on the 6 pages with a rescued block plus 3 controls) `rescue_en3_stage2_results_v01.json`; labels `rescue_en3_m5_labels_v01.json` (author-graded, not blind; sheets not committed, licence).

**Stage 1.** Instrument holds. **6 rescued blocks on 60 pages** (one on each of 6 pages): English aged 1 of 23 pages, Spanish aged 3 of 18, Spanish display 1 of 2, Spanish modern 1 of 6, English display 0 of 6, English modern 0 of 5. Pages with a rescued block: 6 of 60 (10 %, Wilson 95 % interval 4.7–20.1 %). The per-group differences rest on 1–3 blocks each and are not read as a difference.

**Stage 2.** M0 holds; no failure; **no pixel differs outside the rescued zones on any page** and the 3 controls are pixel-identical (the §38/§40 collateral failures did not recur); residual-check A 16, B 17 (no rule weight); 1 of 6 blocks touched. Labels: text_removed_clean 0, text_removed_artefact 1 (a sound effect removed except one leftover letter), text_unchanged 4 (lettering painted on a sign, a drawn object, a handwritten note, a wooden sign), non_text_untouched 1 (a drawn landscape; no lettering, no change), non_text_damaged 0.

**Frozen verdict: UNDERPOWERED** (6 rescued blocks, fewer than 12). The reading for English/Spanish is unchanged: the rescue fires rarely (about 0.1 block per page), and when it fires the block is usually left unchanged by the pipeline or degraded; none was cleaned cleanly.

**Pooled, no rule weight.** Non-manga rescued blocks measured end to end so far (§38 13, §40 3, §42 6 = 22): text_removed_clean 0, text_removed_artefact 5, text_unchanged 15, non_text_untouched 1, **non_text_damaged 1** (the §40 patterned sleeve). Drawn-art damage 1 of 22 (Wilson 95 % 0.8–21.8 %): the sample cannot exclude a rate of several percent.

**Exploratory: would a lower coverage bound on rescued blocks help?** Coverage of the EN/ES blocks that were damaged or degraded: 0.040 (the drawn-art damage) and, for the five degraded blocks, 0.061, 0.072, 0.083, 0.093 and 0.095; coverage of the five manga blocks that were cleaned cleanly (§38): 0.061, 0.072, 0.091, 0.094, 0.098. The two ranges overlap, so no single bound separates the damaged from the clean blocks; the only block a bound near 0.05 would remove is the drawn-art damage, which would also remove no clean block. One case is too few to adopt a floor, and the manga blocks that were untouched or cleaned include coverages down to 0.042. Nothing here is a test of a floor.

**What this means.** More English/Spanish pages did not change the picture: the rescue adds blocks rarely, never cleanly in this material, and once damaged drawn art. The aged-print profile keeps it off. Limits: 60 pages, one run, author-graded labels, a rare event (6 blocks), unverified rights (local only), 3 display pages and the Spanish set mostly from one country.

**Note on the threshold of 12 (added 2026-12-01, after the maintainer asked why 12).** The minimum of 12 rescued blocks in §41's rules is a judgement by the Orchestrator, not a derived power requirement and not a project convention. §39 used 8; after §40 found only 3 blocks it was raised to 12 for §41 on this reasoning: with 12 blocks and no damaged block the "rule of three" upper bound on the damage rate is 3/12 = 25 % (3/8 = 37.5 % at 8), and "clean ≤ 25 %" means at most 3 of 12. No calculation tied 12 to the rescue's observed rate of about 0.1 block per page, so reaching it needs on the order of 120 pages; two consecutive studies ended UNDERPOWERED because of it. **What the threshold does and does not decide.** It only withholds a verdict; it does not decide the shipped state: the aged-print profile is off because of all the evidence together (§38, §40, §42), and the recommended profile keeps the rescue on because of the manga evidence. **If the threshold had been 8:** §40 (3 blocks) and §42 (6 blocks) would each still be UNDERPOWERED; pooling the two new-page sets (9 blocks: 0 text_removed_clean, 2 text_removed_artefact, 5 text_unchanged, 1 non_text_untouched, 1 non_text_damaged, from the two labels files) was not pre-registered, but if it had been allowed, 9 ≥ 8 would have given CONFIRMS_OFF (clean 0 ≤ 25 %, one non-text damage), where the 12-block rule gives no verdict. The practical reading is the same either way: no clean gain on English/Spanish was observed.

## 43. G7a: is the Latin OCR path fast enough? (criteria frozen BEFORE any box is timed)

**Why.** The maintainer asked to continue with the Latin OCR work (option A). Two independent plans (architect, Senior Rust Engineer) both recommend measuring speed first because G7 (§8.2: median ≤ 0.3 s per box, one CPU thread, in the real pipeline) was only indicative (about 0.12 s per crop outside the pipeline). Nothing else is built before this number exists.

**Method** (`g7/g7a_frozen_v01.json`, `g7/g7a_latin_speed.py`). Every detector block of the 60 English/Spanish pages of §41 (shipped detection, arm B), cropped the way the pipeline crops a box (rect + 2 px, + 3 px more on the right, clamped, from the original page). The unmodified `order/ocr_order.py` functions for variant O1 (official PP-OCRv3 mobile detector + PP-OCRv5 Latin recogniser, frozen detector settings) are run with onnxruntime on ONE intra-op and ONE inter-op thread, sequential, CPU; per-box wall time around detection plus all line recognitions, model load excluded, 3 warm-up boxes not counted, nothing else running.

**Rule (fixed now).** Gate: median ≤ 0.3 s. GO if the median is ≤ 0.2 s; GO with an early in-Rust check if it is in (0.2, 0.3]; STOP and report to the maintainer if above 0.3 s (remedies such as line batching, scale 1 or quantisation each need new evidence). Reported: boxes and pages, median, mean, p90, p95, max, median by box-area class, empty-text boxes, CPU and library versions.

**Stated in advance.** This is a cloud container (Xeon 2.3 GHz, 4 cores), not the maintainer's computer, so it is a go/no-go screen, not a guarantee. It times the Python reference, not a Rust implementation; the Rust in-pipeline measurement remains a later task. Text is not read or scored here. Pages are local-only; only timings are committed.

## 44. Result of G7a (§43): GO

736 detector blocks on the 60 pages (no page skipped); one intra-op and one inter-op thread, sequential, CPU; Intel Xeon 2.3 GHz, 4 cores; onnxruntime 1.32.0, OpenCV 5.1.0, numpy 2.5.5, Pillow 13.0.0 (`g7/g7a_results_v01.json`; per-box times, no text).

| | seconds per box |
|---|---|
| **median** | **0.093** |
| mean | 0.119 |
| p90 | 0.245 |
| p95 | 0.307 |
| max | 0.838 |
| median, area < 5,000 px (202 boxes) | 0.033 |
| median, 5,000-20,000 px (427 boxes) | 0.111 |
| median, > 20,000 px (107 boxes) | 0.255 |

Empty-text boxes: 1 of 736. **Frozen rule: median ≤ 0.2 s: GO** (gate G7: median ≤ 0.3 s, passed with a wide margin). Reading: the typical box costs about a tenth of a second; the slowest 5 % of boxes (large boxes with several lines) exceed 0.3 s, which does not affect the gate (a median) but matters for a page with many large balloons. **Limits (stated before the run):** a cloud container, not the maintainer's computer; the Python reference with onnxruntime, not a Rust implementation; speed only, text not scored. The measurement inside the real Rust pipeline (G7b) remains a later task.

