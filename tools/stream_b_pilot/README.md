# Stream B fine-tune pilot (research only, out of the product)

Scratch tooling for WORKSTATE (23)/(24). Nothing here is built by Cargo or shipped.
- `stream.py`: streams the head of the dataset's first archive part and extracts whole chapters (needs `pip install zstandard`).
- `build_tiles.py`: picks text-free 256 px tiles of busy art (thresholds in the file) from the extracted chapters.
- `synth.py`: renders synthetic lettering over a tile and its exact mask. Needs a `fonts/` folder (not committed: copy a few open-licence bold fonts).
- `train.py`: fine-tunes the AOT-GAN generator. It imports `aot_arch.py`, which is NOT in this repo: it is a copy of `manga_translator/inpainting/inpainting_aot.py` (lines 36-274 plus the usual torch imports) from zyddnys/manga-image-translator at commit 89d7a8ead7fc6f9b21236a6c51d3854ccfe0acbf, a GPL-3.0 repository. Do not commit that copy here.
- Weights: `ogkalu/aot-inpainting` `inpainting.ckpt` at commit 42ffc84ff1bd46dd95f1c5a41e83ee7e98f39189, sha256 878d541c68648969bc1b042a6e997f3a58e49b6c07c5636ad55130736977149f (MIT per its page).
- Data licence: the dataset's artwork is copyrighted by third parties (its card: CC BY-NC covers only the annotations). Tiles and any checkpoint trained on them stay private and research-only.

## harness/ (copied from the session scratchpad; paths NOT portable)
Reference copies of the out-of-tree evaluation scripts used for WORKSTATE (20)-(26): `run_aot.py` (ONNX AOT on the 102 regions with the proxy mask), `run_f.py` (torch AOT/fine-tuned, `check` and `all` modes), `build3.py` (3-arm blind items), `score_3arm.py`, `score_mask_test.py`, `run_obj.py` + `analyze.py` (objective synthetic-text check). Each hard-codes a session-specific `SC=/tmp/claude-0/.../scratchpad` and reads inputs (page sets `c2d`/`c2f`/`rt`, `sb/pool.json`, `ft/pkg`, ...) that exist only in that scratchpad; to reuse, re-point the paths and rebuild the inputs. They are evidence of method, not a runnable tool.
