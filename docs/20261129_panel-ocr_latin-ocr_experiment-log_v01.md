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
