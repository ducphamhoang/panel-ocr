# Latin OCR comparison scripts (out-of-tree experiment, 2026-11-29)

Not part of the build. See `docs/20261129_panel-ocr_latin-ocr_experiment-log_v01.md` for what was run and the conclusions.
Run order: `make_crops.py` (crops from detector boxes) -> `craft_crops.py` (needs EasyOCR + its CRAFT weights; only for the CRAFT-lines variant) -> `ocr_cmp.py <workdir>` (needs onnxruntime, numpy, Pillow, opencv; Tesseract 5 on PATH; downloaded model files under `<workdir>/dl_*`, see the log for URLs and sha256). Environment variables for `ocr_cmp.py`: `SCALE`, `UNCLIP`, `DB_THRESH`, `BOX_THRESH`, `ONLY` (substring filter on engine names), `TAG`.
`ocr_cmp.py` contains the hand-written reference transcriptions (ground truth). `results_main_run.json` is the per-crop output of the main run. The page images are not stored here (licences are uploader-asserted except Pepper&Carrot, CC BY 4.0, David Revoy).
