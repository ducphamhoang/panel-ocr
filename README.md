# panel-ocr

A from-scratch Rust rewrite of [PanelCleaner](https://github.com/VoxelCubes/PanelCleaner)
(GPL-3): detect text in comic/manga panels, mask it out, denoise/inpaint the result, and
export clean pages — no Python at runtime. [koharu](https://github.com/mayocream/koharu) is
used purely as architectural inspiration, not a dependency; panel-ocr stands on its own.

Licensed **GPL-3.0-only**, same as PanelCleaner.

## What it does

- **Detects** the text bubbles/SFX on a manga/comic page (real ONNX text detector, not a mock).
- **Cleans** them: masks the text out, then either flat-fills or **inpaints** the hole with
  generated content (LaMa) so the result looks like blank paper instead of a colored patch.
- **Extracts text** as an isolated layer and/or runs OCR over it, producing a CSV/TXT report.
- Batches over folders of images, resumes/caches between stages, and isolates per-image
  failures so one bad page doesn't kill a run.
- Runs on **CPU by default**, or on an **NVIDIA GPU** (CUDA) using the separate **`-cuda`
  prebuilt download** (Linux and Windows x86_64) or a build you make yourself — see
  [GPU acceleration](#gpu-acceleration) below.

## Installing

**Download a prebuilt binary** from the
[Releases page](https://github.com/ducphamhoang/panel-ocr/releases) — Linux, macOS
(Intel + Apple Silicon), and Windows archives are built and published for every tagged
release, each bundling the `panel-ocr` binary alongside this README and the license.
Unpack the archive and run the binary directly; no installer or runtime dependencies needed.
**Which archive?** Each release has several, told apart by the suffix in the file name:

| Suffix | What it is |
|---|---|
| `…-onnx` | **The normal build — CPU only**, real models, runs anywhere, nothing else to install. Pick this if unsure. |
| `…-cuda` | **GPU build (NVIDIA CUDA)**, Linux and Windows x86_64 only. Also runs on CPU, but you must install the CUDA 12 runtime libraries and cuDNN 9 yourself and set `device = "cuda"` — see [GPU acceleration](#gpu-acceleration). Larger (about 74 MB compressed on Linux vs about 13 MB for the CPU one, because it carries the CUDA provider library). **macOS has no GPU build.** |
| `…-default` | Pipeline-only build with no real models (mock/replay backends, for testing). Not what you want for cleaning pages. |

The Windows `-cuda` archive is built on a best-effort basis and has not been verified on a
real Windows GPU machine (same status as the Windows `onnx` build, §16.33 item 10); if it is
missing from a release, that leg failed to build.

**Or build from source (CPU):**

```
cargo build --release --features pc-cli/onnx -p pc-cli
```

Requires Rust 1.94.1+ (pinned via `rust-toolchain.toml`). The `onnx` feature is required
for real detection/OCR/inpainting; without it the binary still builds and runs, but only
against `mock`/`replay` detector backends useful for pipeline testing, not real pages. On
Windows, the `onnx` feature's build is not yet verified in CI (§16.33) — the default
(non-`onnx`) tier is fully supported there.

## Prerequisites

- **CPU (default):** nothing beyond the Rust toolchain to build, and nothing at all to run
  a downloaded binary. No GPU, no CUDA, no extra runtime libraries.
- **GPU (optional — the `-cuda` download, or a build from source):** an NVIDIA GPU with a
  current driver, the **CUDA 12.x runtime libraries** (cudart, cuBLAS, cuRAND, cuFFT) and
  **cuDNN 9**, discoverable on `PATH` (Windows) or `LD_LIBRARY_PATH` / the linker's search
  path (Linux) **at run time**. NVIDIA's libraries are not bundled in any download. Building
  the GPU binary yourself does *not* need the CUDA toolkit or a GPU (measured: the build
  succeeds on a machine with neither); only *running* it does. See
  [GPU acceleration](#gpu-acceleration) for exact steps and what happens if a library is
  missing (a loud, non-zero-exit error — never a silent fallback to CPU).
- **Either way:** the model files (~932 MB total) are downloaded once into a per-user cache
  directory, by the first `clean` or `ocr` run once you answer `y` to its prompt (or ahead of
  time with `panel-ocr models download`) — see [Quick start](#quick-start).

## Quick start

The model weights live in a per-user cache directory, not the repo. Every `panel-ocr clean` and
`panel-ocr ocr` run first checks the five required models (size and sha256, on disk, no network).
If any is missing or broken, it prints their names and total size to stderr and asks
`Download now? [y/N]`; only `y` or `yes` downloads them, anything else (or just Enter) stops the
run. It asks only on an interactive terminal: from a script, CI job or pipe (or whenever the `CI`
environment variable is set to anything but `0` or `false`) it downloads nothing and stops (exit
code 1), naming `panel-ocr models download`. When all of them are already there, nothing is asked
or downloaded. To fetch them ahead of time instead (for example before going offline):

```
panel-ocr models download            # every required model: detector, OCR encoder and decoder,
                                     # LaMa inpainter and balloon router (~932 MB in total)
```

All five are required: the LaMa inpainter because inpainting is on by default, the balloon router
because `panel-ocr ocr --format csv` (the default format) uses it to label each box `balloon` or
`free_text`, and because `balloon_router = "lenient"` profiles need it. `--include-optional` adds the
two optional model files of the Latin OCR engine (see the "Optional" sections below).
`panel-ocr models verify` checks what's already cached without downloading anything;
`panel-ocr models path` prints where the cache lives.

**Offline:** with every model already in place, a run uses no network. With one missing, answering
`n` (or `y` with no network) stops the run before any page (exit code 1) and names
`panel-ocr models download`; it never falls back to running without the model. Setting
`PANEL_OCR_SKIP_MODEL_CHECK=1` (or `true`, in any letter case; any other value, `0` and `false`
included, leaves the check on) turns the startup check off: each model is then looked up only when
a run actually reads it, and a missing one stops the run with the same command named (useful
offline to resume a run with `--skip-text-detection`, or to re-run pages the detect store already
holds). The check and the download apply only to builds with the `onnx` feature and the default
`onnx` detector. With your own detector file (`--model-path`, or `model_path` in the profile's
`[text_detector]`), the check leaves the managed detector out and checks the other four, and a path
that does not exist is reported before anything is downloaded.

Clean a folder of pages, writing output next to each input under `cleaned/`:

```
panel-ocr clean my-manga-folder/
```

Useful flags for `clean` (run `panel-ocr clean --help` for the full list):

| Flag | Effect |
|---|---|
| `--output-dir <DIR>` | Where cleaned images go (default: `cleaned`, next to each input) |
| `--extract-text` | Also write the isolated text layer (`_text.png`) |
| `--skip-inpaint` | Turn inpainting off for this run (it is on by default) |
| `--skip-denoise` | Disable denoising entirely |
| `--profile <NAME>` / `--profile-path <FILE>` | Use a specific profile instead of the default |
| `--threads <N>` | Worker thread count |
| `-v` / `-vv` / `-vvv` | Increase log verbosity |

Run OCR and write a report:

```
panel-ocr ocr my-manga-folder/ --format csv --output report.csv
```

The CSV has one row per text box that survives preprocessing, in input order, with the columns
`filename,startx,starty,endx,endy,text,kind`. Coordinates are in the input image. `kind` is `balloon` or
`free_text`: `free_text` marks a box that `clean` skips when `balloon_router = "lenient"`, so a
translation tool can choose which boxes to typeset onto the cleaned page. `ocr` and `clean` share one detector
pass per page (the detect store; both split long strips the same way), so running one after the other does not run
the detector twice; `panel-ocr cache clear --images` removes the store. `--format csv` needs the balloon router model
(a required model, see Quick start); `--format txt` does not.

Inpaint a brush mask over a single image directly — no detection, masking, or denoising
re-run, no cache:

```
panel-ocr inpaint page.png --mask brush.png --output fixed.png
```

`--mask` is an RGBA PNG the same pixel dimensions as `IMAGE`; alpha > 0 marks a painted
pixel (RGB is ignored), and disjoint painted blobs become separate inpaint regions. This is
for continuing or fixing a result without re-running the pipeline, not a replacement for
`clean`. This always runs LaMa inpainting regardless of `[inpainter].inpainting_enabled`,
and needs a build with the `onnx` feature and the LaMa model downloaded
(`panel-ocr models download`). The inpainted area extends beyond the drawn brush strokes: at
the default profile the painted silhouette is grown by `min_mask_thickness` + the inpaint
`growth` radius + a fade band (roughly 10 px wider than drawn at shipped defaults), so a UI
sizing its brush or its preview should not assume a pixel-exact result.

### Opting out of the default refinement and inpainting

Out of the box you get upstream PanelCleaner's own mask refinement and LaMa inpainting —
both are **on by default**, so nothing needs configuring to get them. The LaMa model is 207 MB of
that download — fetched whether or not you use it, since it is a required model — and
inpainting is what runs it over every eligible region.

To turn either off, opt **out** in your profile (`panel-ocr profile new my-profile.toml` to
get a starting file, then edit it and pass `--profile-path`):

```toml
[text_detector]
mask_refine_mode = "simple"       # opt out of the default "annotation"; koharu-style
                                  # refinement, a v1 addition upstream has no equivalent of

[inpainter]
inpainting_enabled = false        # opt out of the default LaMa inpainting; masked regions get
                                  # a flat fill instead of generated content
```

This project publishes no measurement ranking the four combinations; `cargo xtask mode-bench`
and [`docs/MODE_COMPARISON.md`](docs/MODE_COMPARISON.md) record what each one produced on the
same inputs and deliberately declare no winner.

`--skip-inpaint` does the second of those for a single run without editing a profile.

`panel-ocr profile show` prints the full default profile as TOML so you can see every
tunable option and its default value.

## GPU acceleration

Every stage that touches an ONNX model — the text detector, OCR, and LaMa inpainting — has
a real, measured CUDA execution path. It is **opt-in**: it needs the GPU build (the
`-cuda` release archive, or one you build yourself) **and** `device = "cuda"` in your
profile. The normal `-onnx` download never touches the GPU.

**1. Install the prerequisites** (see [Prerequisites](#prerequisites)): an NVIDIA GPU with a
current driver, the CUDA 12.x runtime libraries, and cuDNN 9. Make sure their `bin`/`lib`
directories are on `PATH` (Windows) or `LD_LIBRARY_PATH` / your linker's search path (Linux)
— cuDNN is usually a separate download you place and path yourself.

**2. Get the GPU binary — either:**

- **Download the `-cuda` archive** from the
  [Releases page](https://github.com/ducphamhoang/panel-ocr/releases) (Linux or Windows
  x86_64). Unpack it and **keep the `libonnxruntime_providers_*.so` files (Windows:
  `onnxruntime_providers_*.dll`) in the same folder as the `panel-ocr` executable** — it
  loads them from there. It runs on CPU too. `README-GPU.txt` in the archive repeats these
  requirements.
- **Or build it yourself** (any platform `ort` ships a CUDA distribution for):

  ```
  cargo build --release --features cuda -p pc-cli
  ```

  This pulls a prebuilt CUDA execution-provider distribution (~82 MB) at build time. No GPU
  and no CUDA toolkit are needed to *build*, only to *run*. The provider libraries land
  next to the binary in `target/release/`; keep them together if you copy it elsewhere.

**3. Set `device = "cuda"` in your profile:**

```toml
[general]
device = "cuda"
```

then run `panel-ocr clean --profile-path your-profile.toml ...` as usual. Everything else
about the command line is identical to the CPU case.

**What happens if CUDA can't actually register** (missing cuDNN or another CUDA library, no
GPU, driver too old, provider files not next to the executable): a loud, non-zero-exit error
naming the problem — e.g. `Failed to load library …/libonnxruntime_providers_cuda.so with
error: libcublasLt.so.12: cannot open shared object file` — **never** a silent fallback to CPU. This
project treats a silent GPU→CPU downgrade as a defect, not a convenience.

**What to actually expect, measured on real pages, not estimated:**
- CUDA execution is **not bit-identical to CPU**, run to run — small, real, non-gating
  numeric differences exist for both OCR and LaMa (documented in
  [`docs/OCR_DEVICE_DIVERGENCE.md`](docs/OCR_DEVICE_DIVERGENCE.md) and
  [`docs/LAMA_DEVICE_DIVERGENCE.md`](docs/LAMA_DEVICE_DIVERGENCE.md)). Decoded text and
  visual output matched on every real page we measured.
- **Single-page runs pay a fixed CUDA context/driver setup cost every invocation** — for one
  page with these model sizes, that fixed cost can make a single-shot GPU run *slower* than
  CPU, especially if the GPU was idle beforehand (driver cold-start adds several extra
  seconds on top).
- **Batches are where GPU wins**: measured on a real 10-page batch, GPU finished in ~12s
  against CPU's ~28s — **roughly 2.3x faster** — because the fixed setup cost is paid once
  for the whole batch, not once per page. LaMa inpainting was the single largest stage on
  both devices (~53–64% of total time), and had the clearest GPU win (~1.9x); OCR benefited
  most proportionally (~4.3x).
- If you're timing your own runs and see GPU looking *slower* than CPU on a single image,
  run it a second time back-to-back before concluding anything — the first CUDA call after
  the GPU has been idle is measurably slower than a subsequent one.

## Architecture

A stage-based pipeline, not a feature-first codebase — closer to an ETL pattern. Each
stage is a pure function behind a shared `Stage` trait, with typed input/output contracts
and disk-checkpointing between stages for batch/resume support:

```
detect → preprocess → mask → denoise → inpaint (optional) → export
```

| Crate | Role |
|---|---|
| `pc-core` | Shared types: `Rect`, `ImageHandle`, page data, the `Stage` trait, error types, the device policy resolver (CPU/CUDA) |
| `pc-config` | TOML profile/config, format-preserving via `toml_edit` |
| `pc-testkit` | Dev-only: fixture paths, image metrics (SSIM/IoU/diff), golden comparison |
| `pc-ort` | Shared `ort` execution-provider boundary — real CUDA registration, reused by every ONNX-backed stage |
| `pc-detect` + `pc-imageops` | Stage 1 — text detection (YOLO postprocess, resize/rescale, mask refinement, long-strip splitting) |
| `pc-preprocess` + `pc-ocr` | Stage 2 — box filtering, merging, reading order, OCR pass |
| `pc-mask` | Stage 3 — growth/dilation, border-color fitting, mask composition |
| `pc-denoise` | Stage 4 — non-local-means denoising (from-scratch, exact; CPU-only, no GPU path) |
| `pc-inpaint` | Stage 4b — LaMa-based inpainting for masked regions (on by default; opt out with `inpainting_enabled = false` or `--skip-inpaint`) |
| `pc-export` | Stage 5 — format coercion, compositing, OCR reports |
| `pc-pipeline` + `pc-cli` | Orchestrator + the `panel-ocr` binary |
| `xtask` | Fixture recording (`cargo xtask record-fixtures`), golden calibration (`cargo xtask calibrate-goldens`), and the Simple/Annotation/LaMa mode-comparison benchmark (`cargo xtask mode-bench`) |

The full design spec — including every algorithm, data contract, and resolved ambiguity
— lives in [`docs/PIPELINE_SPEC_V1.md`](docs/PIPELINE_SPEC_V1.md). Architecture rationale
(why Rust, why no Python at runtime, per-component tooling choices) is in
[`docs/ARCHITECTURE_DECISIONS.md`](docs/ARCHITECTURE_DECISIONS.md). Measured parity
numbers against real OpenCV/PIL references are in
[`docs/GOLDEN_CALIBRATION.md`](docs/GOLDEN_CALIBRATION.md). Mask-mode/inpainting
quality/timing comparisons are in [`docs/MODE_COMPARISON.md`](docs/MODE_COMPARISON.md).

## Building from source

```
cargo build --workspace
cargo test --workspace
```

Supported platforms: Linux, macOS and Windows for the default feature tier. The optional
`onnx` tier (real detection/OCR/inpainting) is verified in CI on Linux and macOS; on
Windows it builds but is not yet CI-verified (§16.33 item 10). The `cuda` feature builds on
any platform `ort` ships a CUDA distribution for (see [GPU acceleration](#gpu-acceleration));
the release workflow publishes it as the separate `-cuda` archive for Linux and Windows
x86_64. CI never *runs* it (hosted runners have no GPU), so GPU execution is verified by
hand on a real NVIDIA machine, not by CI.

## FAQ

**Do I need a GPU?** No. CPU is the default and fully supported, and it is all the `-onnx`
download ever uses. GPU is an optional speedup for batches, shipped as a separate `-cuda`
download — see [GPU acceleration](#gpu-acceleration).

**Why is GPU a separate download instead of one binary that does both?** The GPU build
carries the roughly 109 MB CUDA provider library and needs NVIDIA's CUDA libraries installed
to start a GPU run, so folding it into the main download would make everyone pay for it.
The `-cuda` build still runs on CPU, so it is a safe pick if you are unsure whether your
machine's CUDA setup is complete — but it is several times larger. There is also no macOS GPU
build, since `ort` ships no CUDA distribution for macOS.

**How much faster is GPU, really?** On a single page, often *not* faster — see the timing
caveats in [GPU acceleration](#gpu-acceleration). On a real 10-page batch we measured, GPU
was about 2.3x faster overall, with LaMa inpainting (the biggest single cost either way)
about 1.9x faster and OCR about 4.3x faster. Denoising has no GPU path at all — it's the
same CPU code either way.

**Is GPU output identical to CPU output?** Not bit-for-bit, run to run — small, measured,
non-gating numerical differences exist (see the linked divergence reports). Decoded text
and visual results matched on every real page tested.

**Where are the model files, and how big are they?** A per-user cache directory —
`panel-ocr models path` prints the exact location. ~932 MB total across all five required
models (detector, OCR encoder, OCR decoder, LaMa inpainter, balloon router), fetched by the first
`clean`/`ocr` run (after you answer `y` to its prompt) or by `panel-ocr models download`;
`panel-ocr models verify` checks what's already there without downloading.

**CI / unattended use.** Off a terminal, or with the `CI` environment variable set (GitHub
Actions, GitLab CI and most others set `CI=true`; `0` and `false` do not count), `clean` and `ocr`
never ask and never download: a missing model stops the run (exit code 1) naming the models, their
size and `panel-ocr models download`. The `CI` rule matters for jobs that get a terminal with
nobody typing (`docker run -t`, `ssh -t`): without it they would wait for an answer. Run
`panel-ocr models download` once as its own step instead (it never asks); to avoid re-downloading
~932 MB per job, cache the models directory between jobs (`panel-ocr models path` prints it;
`~/.cache/panel-ocr/models` by default on Linux). `PANEL_OCR_SKIP_MODEL_CHECK=1` skips the check
for a job that never reads the missing models, such as an offline `--skip-text-detection` resume,
which never reads the detector (`--detector mock` never runs the check, so it needs no switch).

**Can I import my old PanelCleaner `.ini` config?** Not yet. `pc-config` is TOML-only today;
legacy `.ini` import is deferred to a future release (see [Roadmap](#roadmap)).

**Does it export layered PSD files for editing in Photoshop?** Not yet — also deferred to a
future release. Today's output is flattened PNG/JPEG/etc. per your profile's
`preferred_file_type`.

**Inpainting looks wrong / I'd rather have a flat fill.** Set `inpainting_enabled = false`
in your profile, or pass `--skip-inpaint` for a single run. See
[Opting out of the default refinement and inpainting](#opting-out-of-the-default-refinement-and-inpainting).

**One bad page killed my whole batch — is that expected?** No — per-image failures are
isolated by design; a bad page is reported and skipped, not fatal to the batch, *except*
for run-fatal errors (a missing required model file, a device that can't be resolved at
all), which are deliberately fatal because retrying page-by-page against a broken
environment wouldn't help.

**What platforms are supported?** Linux, macOS (Intel + Apple Silicon), and Windows for the
default feature tier. The `onnx` tier (real models) is CI-verified on Linux and macOS;
on Windows it builds but isn't yet CI-verified. GPU needs an NVIDIA card on Linux or Windows
x86_64, via the separate `-cuda` download (Windows build unverified) or a build from source.

## Roadmap

### v1 — done
- [x] Text detection (YOLO-based, with resize/rescale, mask refinement, long-strip split)
- [x] Preprocessing (box filtering/merging, reading order, optional OCR pass)
- [x] Masking (growth, border-color fitting, composition)
- [x] Denoising (from-scratch non-local-means)
- [x] Export (multi-format, OCR reports)
- [x] Pipeline orchestrator + CLI, batch processing, checkpointing, per-image error isolation
- [x] Fixture recording + golden calibration tooling, with real OpenCV/PIL parity gates
      wherever the build environment allows

### v1.1 — done
- [x] Windows support for the default feature tier — config/cache root discovery, shell quoting and
      editor launching (§16.33). The optional `onnx` tier is not yet attempted on Windows CI; that
      partial is deferred by §16.33 item 10, not claimed as working.

### v1.2 — done
- [x] `Annotation` mask-refine mode — parity with upstream PanelCleaner's mask refinement,
      and the shipped default since §16.46 (`mask_refine_mode = "simple"` is the opt-out;
      DEVIATION(12), the default-value divergence, is retired by that entry)
- [x] LaMa inpainting — fills masked regions with generated content instead of a flat
      color, wired into the pipeline end-to-end and on by default (opt out with
      `inpainting_enabled = false`, or per-run with `--skip-inpaint`)
- [x] Fixed a real compositing defect (§16.45): partial-alpha regions (denoise/mask rims
      composited onto a transparent base) were darkening visibly instead of blending
      correctly — found via visual inspection of a real page, root-caused to
      `alpha_composite_over` not implementing real source-over, fixed and reviewed
- [x] `cargo xtask mode-bench` — a pinned, non-gating Simple/Annotation/LaMa comparison
      tool, with a real committed report in `docs/MODE_COMPARISON.md`

### v1.5 — done
- [x] GPU-1: device config, policy resolver, fatal-refusal wiring (§16.36)
- [x] GPU-2: real CUDA registration for the text detector, opt-in via the `cuda` feature,
      quarantined from every gate/fixture/recording (§16.47)
- [x] GPU-3: real, measured CUDA registration for OCR — manga-ocr's encoder and decoder
      (§16.48)
- [x] GPU-4: real, measured CUDA registration for LaMa inpainting, and full removal of the
      stage-scoped CUDA refusal that bridged the gap while OCR/LaMa lacked their own paths
      — every device-touching stage now has exactly one gate, `NotCompiledIn` (§16.49)
- Legacy INI config import, Lab-space coloured NLM, PSD/layered export, and DBNet
  line-polygon synthesis were originally scoped to v1.5 but are **deferred to a future
  release** by direct maintainer decision (§16.50) — see [Deferred backlog](#deferred-backlog)
  below.

### v1.6 — done
- [x] `panel-ocr inpaint` — standalone LaMa inpainting from a user-supplied mask, no
      cache/uuid state, no dependency on the detector or OCR
- [x] `panel-ocr residual-check` — non-gating diagnostic reporting text the detector
      still finds on an already-cleaned page
- [x] OCR beam-search decode now batches all 4 beams per step instead of one call per
      beam — real, measured ~1.1×–1.6× CPU speedup, bit-identical output
- [x] Fixed a real batch-mode CPU regression (1.66×–5.3× slower than it should have
      been) — an order-dependent denormal-float-flag bug, now a scoped guard reapplied
      on every inference call
- See [`CHANGELOG.md`](CHANGELOG.md) for the full, dated write-up

### Deferred backlog
Originally scoped to v1.5, now unscheduled — moved here rather than dropped, so the scope
and citations aren't lost:
- [ ] Legacy INI config import — read upstream PanelCleaner's own `.ini` profile format
- [ ] Lab-space coloured NLM (`color_filter_strength`'s real effect, vs. today's
      joint-channel RGB approximation)
- [ ] PSD / layered export
- [ ] DBNet line-polygon synthesis (line-based block splitting/merging,
      orientation/font-size estimation) — the highest-risk item in this backlog; forces a
      detector-fixture re-record + re-sign when it lands, and needs its own gate
      re-ratified first (§14 item 17)

### v2
- [ ] `egui`-based GUI, with incremental/staleness-aware recompute
- [ ] Additional ONNX execution providers (CoreML, DirectML), torch `.pt` model loading,
      multi-device dispatch (§16.22 item 1)

## Contributing

This project was built test-first: every stage has a frozen test suite tied to a spec
section, and `docs/PIPELINE_SPEC_V1.md`'s `§16.x` subsections are the running log of every
design decision and deviation from upstream PanelCleaner, with rationale. Read the spec
section for the area you're touching before changing behavior — most "obvious" choices
(rounding rules, rect inclusivity, float precision) were already litigated there.

## Optional profile (deprecated): also clean tiny text and punctuation-only bubbles

By default a text box smaller than 20×20 px (`box_min_size = 400`) and any box whose OCR text
is only dots, `!`, `?` or digits (`ocr_blacklist_pattern`) are left on the page. Those are the
spec's defaults and are unchanged. If you want them cleaned too, use
[`profiles/20261126_panel-ocr_profile_small-text-and-punct-bubbles_v01.toml`](profiles/20261126_panel-ocr_profile_small-text-and-punct-bubbles_v01.toml),
which differs from the default in exactly those two keys:

```
panel-ocr clean --profile-path profiles/20261126_panel-ocr_profile_small-text-and-punct-bubbles_v01.toml <paths>
```

Measured on 9 pages of a single manga series, this roughly halved the text blocks left behind
(18 → 9 by `panel-ocr residual-check`) and changed only the affected boxes. It has not been tried
on other material, so treat it as an opt-in, not a recommendation. A third filter (a fixed 0.1 minimum
mask coverage, not settable) also drops some real text; this profile leaves the `confidence_rescue_threshold` exception off.

### Make a profile your own default

You don't have to pass `--profile-path` every time. The app config can name a default profile,
used whenever `--profile` is absent. This changes the default **for your user only**; the
built-in defaults (and every release binary on another machine) are unchanged.

Create or edit `config.toml` in the app config directory:

| OS | Path |
|---|---|
| Windows | `%APPDATA%\panel-ocr\config.toml` |
| Linux | `~/.config/panel-ocr/config.toml` (or `$XDG_CONFIG_HOME/panel-ocr/config.toml`) |
| macOS | `~/Library/Application Support/panel-ocr/config.toml` |

```toml
default_profile = "small-text-and-punct-bubbles"

[saved_profiles]
small-text-and-punct-bubbles = '/absolute/path/to/20261126_panel-ocr_profile_small-text-and-punct-bubbles_v01.toml'
```

The path must be absolute, so copy the profile somewhere that won't move (next to `config.toml`
works). On Windows use a single-quoted string or forward slashes so `\` isn't read as an escape.
`default_profile` must name a key of `saved_profiles`, otherwise the config fails validation.

Check it with `panel-ocr profile list`, then run `panel-ocr clean <paths>` without `--profile`.
Delete the `default_profile` line to go back to the built-in defaults.

## Recommended profile

[`profiles/20261127_panel-ocr_profile_recommended-tight-fill-and-small-text_v01.toml`](profiles/20261127_panel-ocr_profile_recommended-tight-fill-and-small-text_v01.toml)
is the profile we recommend for manga and for anything the table in "Which profile should I use?" does not list.
For modern digital Western comics we recommend its `_v02` successor, which adds the balloon router (next section).
It is the shipped default plus nine keys:

| Key | Default | Recommended | Effect |
|---|---|---|---|
| `[text_detector] confidence_rescue_threshold` | 0.0 (off) | 0.7 | also keep a text box that the fixed 0.1 mask-coverage filter would drop, if the detector's confidence is at least 0.7 (added 2026-11-30) |
| `[preprocessor] box_min_size` | 400 | 100 | also clean very small text boxes |
| `[preprocessor] ocr_blacklist_pattern` | `[～．ー！？０-９~.!?0-9-]*` | `""` | also clean bubbles that contain only `!`, `...` or `?` |
| `[preprocessor] ocr_enabled` | true | false | skip the OCR pass, which nothing in `clean` uses while the blacklist is empty; the output was byte-identical on 10 pages and the run about 17% faster. Set it back to true if you set `ocr_blacklist_pattern` |
| `[inpainter] min_inpainting_radius` | 7 | 3 | smaller LaMa fill area around the text |
| `[inpainter] max_inpainting_radius` | 20 | 6 | " |
| `[inpainter] inpainting_radius_multiplier` | 0.2 | 0.05 | " |
| `[inpainter] inpainting_isolation_radius` | 5 | 3 | " |
| `[inpainter] inpainting_fade_radius` | 4 | 2 | " |

```
panel-ocr clean --profile-path profiles/20261127_panel-ocr_profile_recommended-tight-fill-and-small-text_v01.toml <paths>
```

Or set it once as your own default (see "Make a profile your own default" above). The
[small-text profile](profiles/20261126_panel-ocr_profile_small-text-and-punct-bubbles_v01.toml) described earlier is a
subset of this one (its first two keys only).

**Why it is recommended.** The default LaMa fill area is large: the text mask is grown by up to 20 px and then
blended, so with noisy surroundings it reaches into the line art and screentone next to the text, and LaMa sometimes
invents gray strokes or hatching inside a bubble. On 15 pages from two series (Japanese and Vietnamese text), run with
the shipped binary and this file, the number of destroyed dark line-art pixels inside the fill region fell by about 90%
(2178 to 199 on 10 pages, 3051 to 318 on 5 pages) with no loss visible in a side-by-side check of every changed area, and
the gray hatching/seam artifacts seen with the defaults disappeared in those areas.

**What it changes in detection.** The fixed minimum mask coverage (0.1) still applies and is not configurable, but
with `confidence_rescue_threshold = 0.7` a box below it is kept when the detector is at least 0.7 confident (detection only,
115 pages: 23 boxes added, none labelled not-text by two blind model graders; the fill-area numbers above were measured before this key was added).
Known costs: some burst stripes get thinner and leader dots (`...`) can be left behind. Not measured: outlined sound
effects, text lying on screentone, other scripts, the CUDA path, any ground truth, or upstream PanelCleaner's own output.

**Why it is not the built-in default.** The shipped values are upstream PanelCleaner's and the spec pins them, as do
frozen tests, so changing the defaults is a ratified deviation that has not been made. The recommendation above rests
on 15 pages of two series; treat it as a strong default for your own use, and tell us if it harms your material.

## Recommended profile for digital Western comics: `_v02` (balloon router on)

[`profiles/20261205_panel-ocr_profile_recommended-tight-fill-and-small-text_v02.toml`](profiles/20261205_panel-ocr_profile_recommended-tight-fill-and-small-text_v02.toml)
is the `_v01` recommended profile above with one more key, `[text_detector] balloon_router = "lenient"`
(see "Balloon router (opt-in routing)" below). It cleans the text inside speech balloons and leaves free-floating
text (sound effects, signs, titles) as it is. It needs the router model, a required model that the first
`clean` run (after a `y` at its prompt) or `panel-ocr models download` fetches with the others:

```
panel-ocr clean --profile-path profiles/20261205_panel-ocr_profile_recommended-tight-fill-and-small-text_v02.toml <paths>
```

**Not for manga yet.** The router was measured only on English Pepper&Carrot pages (one artist); in manga much
narration and dialogue sits outside drawn balloons and would be left un-cleaned, so manga stays on `_v01` until it
is measured there (maintainer decision, 2026-12-05). `_v01` itself is unchanged.

## Profile for printed and aged English/Spanish comics

[`profiles/20261130_panel-ocr_profile_aged-print-minimal-fill_v01.toml`](profiles/20261130_panel-ocr_profile_aged-print-minimal-fill_v01.toml)
is the recommended profile with the five LaMa fill radii reduced further (`min_inpainting_radius` 3 → 1,
`max_inpainting_radius` 6 → 2, `inpainting_radius_multiplier` 0.05 → 0.01, `inpainting_isolation_radius` 3 → 1,
`inpainting_fade_radius` 2 → 1) and `confidence_rescue_threshold` turned off (0.0; on 12 aged English/Spanish pages the rescue
removed nothing cleanly and degraded 3 of the 13 boxes it added, experiment log section 38; set it to 0.7 to opt in). Use it for comics printed on yellowed paper, with halftone or textured backgrounds,
where the mask fit often fails and a larger fill area lets LaMa invent structure around the text.

On 45 English and Spanish pages (34 aged printed, 11 modern digital) it left regions where the mask fit succeeds
and the modern pages unchanged, and cut the share of text lines whose surroundings were graded "major damage" from
50.9% to 13.8% (failed fit, next to another balloon) and from 23.3% to 7.8% (failed fit, isolated), without leaving
more text behind. The grades come from two blind model graders on crops; see the experiment log, section 24
(`docs/20261129_panel-ocr_latin-ocr_experiment-log_v01.md`).

**Do not use it for manga.** On 15 Japanese and Vietnamese manga pages the same radii were worse than the
recommended profile where the mask fit fails (graded major damage 14% → 46%, readable text left 0% → 29%; experiment
log, section 26): the fill becomes too small to cover the text and its screentone surroundings. Use the recommended
profile for manga.

## Which profile should I use?

| Your material | Profile | Why |
|---|---|---|
| Manga (Japanese or Vietnamese) and anything not listed below | [`profiles/20261127_panel-ocr_profile_recommended-tight-fill-and-small-text_v01.toml`](profiles/20261127_panel-ocr_profile_recommended-tight-fill-and-small-text_v01.toml) | Measured on manga: much less damage around removed text than the built-in defaults, small text and `!`/`...` bubbles cleaned too. Stays on `_v01` because the balloon router was never measured on manga or on anything else not listed |
| English or Spanish comics printed on aged or yellowed paper, halftone or textured colour | [`profiles/20261130_panel-ocr_profile_aged-print-minimal-fill_v01.toml`](profiles/20261130_panel-ocr_profile_aged-print-minimal-fill_v01.toml) | Measured on 45 EN/ES pages: much less damage where the mask fit fails. **Worse on manga: do not use it there** |
| Modern digital Western comics (clean lettering, flat colour) | [`profiles/20261205_panel-ocr_profile_recommended-tight-fill-and-small-text_v02.toml`](profiles/20261205_panel-ocr_profile_recommended-tight-fill-and-small-text_v02.toml) (uses the balloon router model, a required model) | Measured on 49 English Pepper&Carrot pages (with an out-of-tree emulation of the router): balloon text cleaned about as before (readable text left in balloons 2 → 4 of 161 regions), sound effects and other free text mostly left alone (major damage there 15 → 3 of 39 regions, so 3 still major). If you do not want the extra model: `_v01` and the aged-print profile gave the same result on the modern test pages |

The older small-text profile (`profiles/20261126_...small-text-and-punct-bubbles_v01.toml`) is deprecated: the
recommended profile already contains it. The built-in defaults are unchanged. Detailed evidence for all of this is in
`docs/20261129_panel-ocr_latin-ocr_experiment-log_v01.md` (sections 24 and 26); you do not need it to choose a profile.

## Balloon router (opt-in routing: `balloon_router = "lenient"`)

The text detector finds all text, including sound effects, signs and titles drawn into the art. Cleaning those
often damages the art more than it helps. With the balloon router on, a second model
([`ogkalu/comic-text-and-bubble-detector`](https://huggingface.co/ogkalu/comic-text-and-bubble-detector), Apache-2.0
according to its model page) looks at each page, and a detected text block is **left untouched** (not masked,
denoised or inpainted) when that model sees it as free-standing text rather than text in a balloon. A block is
left out only when at least half of it is covered by such a detection and no balloon-text detection covers as much
of it; when the model sees nothing there, the block is cleaned as before.

```toml
[text_detector]
balloon_router = "lenient"   # default: "off"
```

**The model is a required model** (since 2026-12-14): the first `clean`/`ocr` run fetches it with the
others once you answer `y`, or `panel-ocr models download` does ahead of time. It is one 168,481,531-byte file
(`comic-text-and-bubble-detector.onnx` in the models directory, sha256
`065744e91c0594ad8663aa8b870ce3fb27222942eded5a3cc388ce23421bd195`), downloaded from the upstream Hugging Face
repository pinned at commit `16e8a622f91fabc6b5b65c96d32d1183f8843546` (it is not mirrored by this project, so if the
upstream author removes it the download fails). Like every required model, it is verified (and, after a `y`, fetched
if missing) when an ONNX `clean`/`ocr` run starts. With the key on, `panel-ocr clean` also checks it again when it builds the
router: a missing file or a wrong sha256 stops the run before any page, naming the file and `panel-ocr models download`.
With the key off, `clean` never loads it.

What to expect, measured on 49 English Pepper&Carrot pages (one artist; 200 changed regions graded blind; see
`docs/WORKSTATE.md`, entries (12) and (13)). These pages were run with an out-of-tree emulation of the router (the
router model run separately and the cached `#raw.json` blocks edited before re-running), not with the Rust
implementation; the Rust implementation later reproduced the emulation's decisions on 235 of 235 blocks (38 pages,
entry (15)).

- Text that is neither in a balloon nor in a caption/narration box is mostly **left as it is**: 30 of 39 such
  regions (76.9 %) stay un-cleaned, on purpose. Major art damage in those regions fell from 15 to 3 (so 3 of the 39
  are still graded major).
- Balloons (and caption boxes) are cleaned almost as before: 3 of 161 such regions (1.9 %) were left untouched;
  readable text left in them went from 2 to 4 regions and faint text from 6 to 7.
- Not measured: manga, printed or aged books, other artists, page scales other than 1.0 and split long strips (all
  validation pages ran at scale 1.0, unsplit), the CUDA path (on CUDA a borderline decision may differ between
  identical runs).

Details worth knowing:

- Routing decides what `panel-ocr clean` erases. `panel-ocr ocr` never filters: `--format csv` lists every box that survives
  preprocessing and uses the router only to fill the `kind` column (one notice says so when the key is `lenient`); `--format txt`
  does not use the router and prints one warning that the key is ignored.
- The analytics lines (shown unless `--hide-analytics`) gain a `router` line per page (blocks checked, blocks left
  out) and one `skipped_not_balloon` line per block left out, with its box in the input image's coordinates (per segment for a split long strip)
  and the two coverages that decided it. A page whose every block is left out is reported as "no text detected" and
  exported unchanged; a warning names it.
- `--skip-text-detection` re-runs the router on the cached detection, so it needs the model too;
  `--skip-preprocess` and `--skip-mask` resume after the routing step and do not.
- `panel-ocr residual-check` on a cleaned page reports the text the router left on purpose as residual text unless
  you pass the run's mask: `--mask <page>_mask.png` (observed on one page, pc_e35_p06; reported by the T5
  implementer, recorded in `docs/WORKSTATE.md` (16): 4 residual blocks without `--mask`, all four of them left on
  purpose; 0 with it).
- The 168 MB file is downloaded for every user, router on or off, because `ocr --format csv` uses it too (it used to
  be an optional model behind `--include-optional`).

## Optional: Latin OCR engine for English and Spanish text (`ocr_engine = "latin"`)

By default `panel-ocr ocr` reads every text box with manga-ocr, which is made for Japanese. For comics
lettered in the Latin alphabet you can switch the `ocr` command to a second engine (PP-OCRv3 line
detector + PP-OCRv5 Latin recogniser) in your profile. It was tested on English and Spanish comics;
other Latin-alphabet languages are untested.

```toml
[general]
device = "cpu"          # the Latin engine runs on the CPU only; "cuda" is refused

[preprocessor]
ocr_engine = "latin"    # default: "manga_ocr"
```

**Fetch the two model files with `panel-ocr models download --include-optional`** (it also fetches the
required models, ~932 MB, if they are not cached yet). A plain `panel-ocr models download` skips them and
says so. `panel-ocr models verify --include-optional` checks them and `panel-ocr models path` lists them.
They land in the models directory (the first line printed by `panel-ocr models path`) with these sha256
values:

| File | sha256 |
|---|---|
| `PP-OCRv3_mobile_det.onnx` | `803077781e618a57491d288d7c19454aeb2025b04f4f51dfa78a8811d6b33512` |
| `latin_PP-OCRv5_mobile_rec.onnx` | `81296a50560c324fc698ec3885551124fbaada5bff2f967b4a0993b01a163c5c` |

The files are published on Hugging Face, in the repository
[`ducphamhoang/panel-ocr-latin-ocr-onnx`](https://huggingface.co/ducphamhoang/panel-ocr-latin-ocr-onnx/tree/82e9c99be7284ba7842613f96f5dce9ea411b561)
at commit `82e9c99be7284ba7842613f96f5dce9ea411b561`, which is where the download command gets them;
you can also fetch them from there yourself and place them in the models directory.
`panel-ocr ocr` checks both files when it starts: a missing file or a wrong sha256 stops the run before
any page, naming the file.

**`clean` does not use the Latin engine yet.** With `ocr_engine = "latin"` and `ocr_enabled = true`,
`panel-ocr clean` stops at startup and tells you to set `ocr_engine = "manga_ocr"` or `ocr_enabled = false`
for cleaning; keep a separate profile for `ocr` if you need both.
