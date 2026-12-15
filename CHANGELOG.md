# Changelog

All notable user-facing changes to `panel-ocr` are recorded here, in the style of
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions before 1.6.0 are not
backfilled here — see `README.md`'s [Roadmap](README.md#roadmap) section for that
history; this file starts from the last tagged release (`v1.5.0`) forward.

Internal-only work (spec ratifications, test-suite cleanups, and inconclusive
investigations with no shipped code) is not listed here even when it produced commits —
see `docs/WORKSTATE.md` and `docs/PIPELINE_SPEC_V1.md` for that record.

## [Unreleased]

### Added
- **`ocr --format csv` now has a `kind` column** (`balloon` | `free_text`), so a translation
  tool can choose which detected boxes to typeset onto the cleaned page. The CSV lists every
  box that survives preprocessing (not only balloons) in input order with columns
  `filename,startx,starty,endx,endy,text,kind`.
- **`ocr` and `clean` share one detector pass per page.** The detector (and balloon router)
  output is kept in a store under the cache directory, so `ocr` then `clean` (or the reverse)
  does not run detection twice; `panel-ocr cache clear --images` removes it, and
  `clean --no-cache` turns it off for that run (`ocr` always uses it).
- **`clean` and `ocr` offer to fetch missing models themselves.** Every run with the real
  (`onnx`) detector first checks the required models on disk (size and sha256; no network when
  all are present). If any is missing or broken, it prints their names and total size to stderr
  and asks `Download now? [y/N]`; it fetches them only on `y` / `yes`. It asks only when stdin
  and stderr are both a terminal and the `CI` environment variable is unset, empty, `0` or
  `false`: without a terminal (a script, a pipe), or in a CI job (`CI=true`, even with a
  pseudo-terminal such as `docker run -t`), it downloads nothing and refuses (exit 1), naming the
  models, their size and `panel-ocr models download`, which is the unattended way to fetch them
  (it never asks). A `n`, an empty answer, or a failed download
  without a network also stops the run before any page (exit 1) and names
  `panel-ocr models download`. `PANEL_OCR_SKIP_MODEL_CHECK=1` (or `true`, any letter case; any
  other value, `0` and `false` included, leaves the check on) turns the check off (models are
  then looked up only when a run reads them, as before). With a detector override
  (`--model-path` or the profile's `model_path`) the managed detector is not checked or
  downloaded, and an override path that does not exist is refused before any download.
  `clean --help` and `ocr --help` describe the check.

### Changed
- **The balloon router model is now a required model.** A plain `panel-ocr models download`
  fetches it (931,568,442 bytes for the five required models, up from 763,086,911),
  `panel-ocr models verify` reports it (`MISSING` when absent) and `--include-optional` now
  covers only the two Latin OCR files. Error messages about a missing router name the plain
  `panel-ocr models download`.
- **`ocr --format csv` now needs the balloon router model** (to label each box; csv is the
  default format). `ocr --format txt` needs no router. A box whose OCR read fails is kept as a
  row with empty text and a warning instead of being dropped from the CSV.
- **`ocr` (csv and txt) now splits long strips the way `clean` does.** Both commands detect
  each segment and reuse the same detector entries, so a strip is detected once. The boxes
  and texts `ocr` reports for a long strip can differ from 1.8.0 (detection now happens at
  segment resolution instead of on a downscaled whole strip); ordinary pages are unchanged.

## [1.8.0] — 2026-12-10

### Added
- **GPU (NVIDIA CUDA) release archives.** Tagged releases now also publish a separate
  `…-cuda` archive for Linux and Windows x86_64 next to the existing CPU ones, which are
  unchanged. It bundles the CUDA provider libraries (they must stay next to the executable)
  and a `README-GPU.txt`; you still install the CUDA 12 runtime libraries and cuDNN 9
  yourself and set `device = "cuda"`. Without a working CUDA setup it stops with an error
  rather than falling back to CPU. No macOS GPU build exists (`ort` ships none). The Windows
  `-cuda` archive is best-effort and unverified on real Windows GPU hardware.

### Fixed
- README wrongly said building the GPU binary needs the CUDA toolkit; it needs neither the
  toolkit nor a GPU to build (only to run).

## [1.7.1] — 2026-12-04

### Fixed
- **The Linux `onnx` release binary of 1.7.0 did not start on Ubuntu 24.04** (it required
  glibc 2.43; `GLIBC_2.43 not found`). The Linux release binaries are now built on Ubuntu 24.04
  and need glibc 2.39. No code change; the other platforms' binaries are unaffected.

## [1.7.0] — 2026-12-04

### Added
- **Optional confidence rescue for the text-box filter** (`[text_detector]
  confidence_rescue_threshold`, `0.0` = off, range 0–1). By default a detected text box
  whose mask covers less than 10% of its area is dropped. With a threshold set (say
  `0.7`), such a box is also kept when the detector is at least that confident, so that
  sparse text — ellipsis dots, narrow vertical lines, a lone `!` — is no longer skipped.
  Measured on manga it cut text left behind on cleaned pages from 11 blocks to 3 across
  10 pages, at the cost of some leftover leader dots; on English/Spanish comics it gave no
  clean gain (and once repainted part of a drawn pattern), so it is off by default.
  The default behaviour is unchanged.
- **Optional Latin OCR engine for the `ocr` command** (`[preprocessor] ocr_engine = "latin"`,
  CPU only), tested on English and Spanish lettering (other Latin-alphabet languages are
  untested). The two model files (about 10.5 MB, hosted on Hugging Face) are fetched by
  `panel-ocr models download --include-optional` (README, "Optional: Latin OCR engine"); `clean` refuses this setting while OCR is on. The default
  (`"manga_ocr"`) is unchanged.

### Changed
- **The recommended profile** (`profiles/…recommended-tight-fill-and-small-text_v01.toml`)
  now sets `confidence_rescue_threshold = 0.7`; its header and the README describe the
  effect and the measurements. The aged-print profile names the key at `0.0` (off) on
  purpose; set `0.7` there to opt in. Use the recommended profile for manga and the
  aged-print profile for aged English/Spanish comics (README, "Which profile should I use?").

## [1.6.0] — 2026-08-17

### Added
- **`panel-ocr inpaint`** — a standalone subcommand that inpaints a user-supplied
  RGBA mask directly onto an image with LaMa, with no cache/uuid state and no
  dependency on the detector or OCR. Useful for touch-up work outside the normal
  `clean` pipeline (paint your own mask, get the region filled).
- **`panel-ocr residual-check`** — a non-gating diagnostic that re-runs the text
  detector over an already-cleaned image and reports any text it still finds, as an
  objective replacement for eyeballing whether a cleaned page "looks done." Never
  fails the process on a detection; it reports numbers.

### Improved
- **OCR is faster on CPU.** The beam-search decode loop now batches all 4 beams into
  one decoder call per step instead of one call per beam per step — real, measured
  speedup of **~1.1×–1.6×** (degrading with sequence length; shorter text sees the
  smaller end of that range). Output is bit-identical to the unbatched path; this is a
  performance change only.

### Fixed
- **A real batch-mode CPU regression is fixed: 1.66×–5.3× slower than it should have
  been.** Root-caused to a denormal-float flag (`flush_denormals`) whose effect could
  silently leak or fail to reapply depending on which ONNX session initialized first —
  an order-dependent bug, not a flat regression, which is why it was inconsistent
  across runs. Fixed with a scoped guard that reapplies the flag on every inference
  call rather than relying on a process-wide once-flag. Verified bit-identical output
  across every thread count and both flush states against real cached weights.
- **Fixed a build failure on every non-x86_64 target** (macOS Apple Silicon, aarch64
  Linux) — a `#[cfg(target_arch = "x86_64")]` mismatch between a function's signature
  and one of its call sites, introduced alongside the denormal-flush fix above. Caught
  by this release's own build matrix before publishing; x86_64 builds (including the
  ones most people run) were never affected.

### Internal
- Build config: `[profile.dev] debug = "line-tables-only"` to curb `target/` disk
  growth during development (no effect on release builds or shipped behavior).
- Right-sized the CI verification bar for lower-risk changes (see `CLAUDE.md`) — no
  user-visible effect.
- A staged-pipeline redesign for overlapping OCR and LaMa-inpaint execution was
  investigated (joint design + a real hardware measurement) and **parked, not
  shipped** — the measured benefit couldn't be distinguished from this machine's own
  run-to-run noise and hardware topology at the depth this pass measured. No code
  changed as a result; see `docs/PERFORMANCE_BACKLOG.md` if picking this back up.

[1.7.1]: https://github.com/ducphamhoang/panel-ocr/compare/v1.7.0...v1.7.1
[1.7.0]: https://github.com/ducphamhoang/panel-ocr/compare/v1.6.0...v1.7.0
[1.6.0]: https://github.com/ducphamhoang/panel-ocr/compare/v1.5.0...v1.6.0
