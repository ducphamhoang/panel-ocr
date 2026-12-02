# Tests for Latin OCR task LO-4b (spec §16.57), v04: the ONNX-backed engine

DRAFTED 2026-12-02 by a Senior Rust Engineer test-drafting call (HEAD `dfd73a6`); NOT yet frozen. The
Orchestrator reviews them against the spec (CLAUDE.md step 2), an independent reviewer follows, and
the decision points of `PLAN.md` section 7 are settled before the freeze. Once frozen, the
implementation task copies the files below byte for byte and shows `sha256sum -c` passing against
`SHA256SUMS`; a test that contradicts the spec goes to the two architects jointly.

## Layout and where each file goes

| here | in the crate |
|---|---|
| `D_lo4b/lo4b_latin_engine.rs` (25 tests, `onnx` tier, toy models) | `crates/pc-ocr/tests/` |
| `D_lo4b/lo4b_latin_factory.rs` (1 test, `onnx` tier; PLAN D7) | `crates/pc-ocr/tests/` |
| `D_lo4b/lo4b_latin_compose_model_error.rs` (3 tests, default tier) | `crates/pc-ocr/tests/` |
| `D_lo4b/lo4b_latin_engine_real.rs` (5 tests, `onnx` tier, all `#[ignore]`) | `crates/pc-ocr/tests/` |
| `D_lo4b/data/*` (13 toy `.onnx`, 4 `.png`, 112,422 bytes) | `crates/pc-ocr/tests/data/lo4b/` |
| `D_lo4b/oracle/lo4b_*.py` (6 scripts) | `crates/pc-ocr/tests/oracle/` |

The oracle scripts also read two committed, unchanged files: `crates/pc-ocr/tests/oracle/ref.py`
(the frozen v01 `ref.py`, sha256 `8f5d55eb…`) and `crates/pc-ocr/assets/ppocrv5_latin_dict.txt`.
Pinned: Python 3.13.18, numpy 2.5.5, opencv-python-headless 5.1.0.95, Pillow 13.0.0,
onnxruntime 1.32.0 (the scratchpad `g7venv`); run with `python -I -B` from `crates/pc-ocr/tests/oracle`.

Freeze record: `SHA256SUMS` (top level, same content as `D_lo4b/SHA256SUMS`; paths relative to
`D_lo4b/`, as in v03): the 4 test files, the 6 oracle scripts and the 17 data files (27 entries).

## Running

```
cargo test -p pc-ocr --features onnx --test lo4b_latin_engine --test lo4b_latin_factory
cargo test -p pc-ocr --test lo4b_latin_compose_model_error
PANEL_OCR_LATIN_DETECTOR=/path/to/PP-OCRv3_mobile_det.onnx \
PANEL_OCR_LATIN_RECOGNIZER=/path/to/latin_PP-OCRv5_mobile_rec.onnx \
  cargo test -p pc-ocr --features onnx --test lo4b_latin_engine_real -- --ignored
```

Scope the opt-in run with `--test lo4b_latin_engine_real`. A bare `cargo test ... -- --ignored`
(or `--include-ignored`) over the workspace or the crate also runs these five tests, and with the
two variables unset they are RED, not skipped: that is by design (PLAN D9), so that a green opt-in run
proves they ran.

## OPEN DECISION B1 (maintainer)

`lo4b_latin_engine.rs` and `lo4b_latin_factory.rs` run 13 hand-written toy ONNX graphs through real
`ort` sessions in the `onnx` tier, which CI runs (`.github/workflows/ci.yml`, job step
`cargo test (onnx feature)`). Spec §7.2 says "CI must not run models", and the comment on that ci.yml
step says the tier "honours that because its tests are model-free". Whether a toy graph with no
trained weights is a "model" in §7.2's sense is not decided here. Options:

1. rule that toy graphs are within §7.2's intent (it is about trained ML models and their weights)
   and update the ci.yml comment to say the tier runs toy ONNX graphs but no trained models; or
2. keep these tests off CI (e.g. a separate opt-in feature or `#[ignore]`), which leaves the
   construction refusals and per-box classes of §16.57 item 3 without a CI run.

**These tests are not merge-ready to main until the maintainer rules on B1.** Nothing in this
directory resolves it.

## API the implementer must provide

`pc_ocr::latin::engine` behind the `onnx` feature, exactly as listed in `PLAN.md` section 2:
`LATIN_INPUT_NAME`, `LATIN_OUTPUT_NAME`, `LatinDetectorSession` / `LatinRecognizerSession`
(`from_path`, `inputs()`, `outputs()`, implementing `compose::LineDetector` / `LineRecognizer`),
`LatinOcrEngine` (`from_paths`, `from_paths_for_device(.., Device)`, `detector()`, `recognizer()`,
`OcrEngine`), `LatinOcrFactory` (`new`, `OcrEngineFactory`). Run-fatal errors are
`StageError::Model` from the constructors; per-box errors are `StageError::Inference` from
`recognize`. A scratch reference that passes everything is in `D_lo4b/scratch_impl/` (a starting
point, not trusted code; it needs `build_session` and `collect_metas` in `onnx.rs` made `pub(crate)`
and one `#[cfg(feature = "onnx")] pub mod engine;` line in `latin/mod.rs`, see the `.diff`).

## Plan choices the tests pin that are not spec text

- **D3**: a recogniser whose class dimension is symbolic (-1 in the session metadata) is refused
  run-fatal (`a_recogniser_whose_class_dimension_is_symbolic_is_run_fatal`). §16.57 item 3 says
  "a recogniser class dimension other than 838" and does not say what a symbolic dimension is; the
  refusal is this plan's reading (contested, PLAN.md D3).
- **D12**: the run-fatal messages name the offending file and the name or value found (`images`,
  `maps`, `pixel_values`, `logits`, `837`), and the device refusal names `cuda` and the remedy
  `device = "cpu"`. §16.57 item 3 names the failure classes only, not message content.

In the test files these appear after a quote from item 3; the comments there mark them as D3 / D12.

## Producers and oracles

- `lo4b_onnx_writer.py`: hand-written protobuf writer for ONNX `ModelProto` (no `onnx` package is
  installed; none is added).
- `lo4b_toy_models.py`: writes the 13 toy models and checks each with onnxruntime (names, declared or
  inferred output shape, a run, the refused run of the two fixed-size variants); prints the digests
  the Rust test pins. Deterministic: a re-run gives the same bytes (observed twice).
- `lo4b_case_list.py` + `lo4b_toy_cases.py`: the toy crops and their reference texts (reference
  `detect()` / `rec_text()` token for token, `ref.py` post-processing, the toy models in onnxruntime);
  asserts the cross-build margins (map threshold margin >= 1e-4, observed min 0.003062; box score
  margin >= 1e-3; recogniser top-1/top-2 margin >= 1e-2, observed min 0.040621).
- `lo4b_make_crops.py`: renders the 4 real-weights crops (Aileron, embedded in Pillow, CC0; DejaVu
  Sans for the accented ones, the embedded Aileron lacks those glyphs). Not reproducible across
  FreeType builds; the tests pin the decoded RGB pixel digests.
- `lo4b_real_cases.py`: the real-weights literals from the reference with the real models (paths from
  `PANEL_OCR_LATIN_DETECTOR` / `PANEL_OCR_LATIN_RECOGNIZER`, sha256 asserted = the upload bundle's);
  asserts that the verbatim `run_variant(rgb, "O1")` gives the same text on every crop, that the
  kept boxes survive +-1e-3 map noise (8 seeds), and a recogniser margin >= 1e-3 (observed min 0.1003).

## Evidence (`D_lo4b/evidence/`)

All runs in a scratch copy of the repository (`cp` without `target`, own `CARGO_TARGET_DIR`), never in
the real tree.

- `red_with_stubs.log`: `todo!()` stubs (`scratch_impl/engine_STUB.rs`): `lo4b_latin_engine` 0 of 25,
  `lo4b_latin_factory` 0 of 1, `lo4b_latin_engine_real` 0 of 5 (with the model variables set).
  `lo4b_latin_compose_model_error` 3 of 3 GREEN, by design: it pins merged LO-4a behaviour and does
  not touch the engine; its red evidence is the two compose mutants below.
- `green_with_reference.log`: scratch reference 25/25, 1/1, 3/3 (onnx tier and default tier), and the
  real-weights file 5/5 with `--include-ignored`.
- `mutations.txt` (`mutate.py`): 30 single-substitution mutants plus 2 two-substitution mutants (32).
  **26 of 26 real mutants red; 6 controls/equivalents/untested green as expected:** the recogniser
  run error reported as `Model` (compose relabels it, which is what the compose tests pin), poison not
  recovered (nothing can panic inside the lock), the engine-level file pre-flight removed (each
  session pre-flights its own file), the recogniser run-time output-shape check removed (no toy
  returns another rank), the detector shape check removed (compose re-checks the map length; the
  paired mutant that also resizes the map is red), and the construction rank-3 condition dropped
  (UNTESTED, see Known limits). Three rows were added after the independent review: the class-count
  message without the shape (N1) and the device message without the `device = "cpu"` remedy (N2)
  are each red in exactly the test that pins them; the pair "detector input [1,3,W,H] AND detector
  shape check removed" (N3) is green on every toy test and red only in two real-weights tests.
- `scratch_workspace_bar.txt`: the scratch copy with the reference, the tests, the data and the
  oracle installed: `cargo test --workspace` 1618 passed / 0 failed / 4 ignored; the `pc-cli/onnx`
  tier 1691 / 0 / 31; clippy `--workspace --all-targets --all-features -D warnings` and
  `fmt --all --check` exit 0 (re-run on the final files after the review fixes).
- `rust_vs_python_drift.out` (probe `zz_drift_probe.rs.txt` + `drift_dump.py.txt`, not part of the
  frozen set): full-map and full-score comparison of the scratch reference (ort 2.0.0-rc.12) with
  onnxruntime 1.32.0 on the 4 crops: max |map difference| 1.85e-5 (tolerance 1e-4), max |recogniser
  score difference| 2.03e-5 (smallest top-1/top-2 margin 0.1003).
- `lo4b_toy_models.out`, `lo4b_toy_cases.out`, `lo4b_make_crops.out`, `lo4b_real_cases.out`: producer
  outputs; every literal in the test files is in one of them.

## Known limits

- **The detector padding is pinned only by the opt-in real-weights tests.** The mutant "padding 8
  instead of 16" is red only in `the_real_engine_reads_each_crop_as_the_reference_does`; the toy texts
  do not change. The scale mutant is red in CI (toy end-to-end). LO-4a pins the composition's use of
  the parameters; what LO-4b leaves to the opt-in run is that the engine passes `FROZEN_DB_PARAMS`.
- **An H/W-transposed detector input shape is pinned in CI only through the wrapper's own shape
  check.** The toy detector is a per-position channel mean, so over an unchanged buffer a [1,3,W,H]
  shape gives the same values; with the wrapper's [1,1,H,W] check also removed, only the opt-in
  real-weights tests are red (`mutations.txt`, N3 row).
- Not pinned: session options (threads, optimisation level, flush-to-zero; PLAN D2), the order of
  the device and file checks (D6), exactly-one vs at-least-one I/O (D4), a detector rank/channel check
  (D5), `languages()` (D8), alpha handling of non-RGB crops, poison recovery (unreachable).
- **Untested: the construction-time rank-3 check on the recogniser output** (PLAN.md section 3,
  "the output has rank 3"). No toy has a recogniser output of another rank whose last dimension is
  838, so a mutant that drops `outputs[0].shape.len() != 3` from the class check survives
  (`mutations.txt`). Testing it needs one more toy model; not added.
- The recogniser's run-time "wrong class count" cannot be produced by a session that passed the 838
  check (onnxruntime reports the inferred class dimension); LO-4a covers it with scripted scores.
- "Wrong hash" is not tested here (PLAN D1: the CLI's `resolve_managed_model` hashes, against the
  registry digests that are not yet available).
- The real-weights tests are opt-in and fail (do not skip) without their variables (PLAN D9); they
  were run in the scratch copy only. Timing (G7b) is not measured.
- The toy end-to-end texts match across onnxruntime 1.32.0 (Python) and the `ort` rc.12 build on this
  Linux machine; other platforms are unverified, and the producer's margins are the argument that they
  should match there too.
