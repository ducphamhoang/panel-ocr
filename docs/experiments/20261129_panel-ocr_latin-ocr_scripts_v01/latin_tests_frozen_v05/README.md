# Tests for Latin OCR task LO-6 (spec §16.57), v05: `pc-cli` dispatch of the Latin engine

DRAFTED 2026-12-03 by a Senior Rust Engineer test-drafting call (HEAD `a224845`), revised the same
day by a second call that applied one independent review's findings (PLAN section 9); NOT yet
frozen. **Maintainer decisions come before the freeze: D6 (`clean` with the Latin engine; the two
`clean` tests pin option (B), the Orchestrator's PROVISIONAL ruling), D12 (LO-6 landing before the
registry task; provisional ruling "accept", PLAN D12) and B1 (toy ONNX graphs in CI, inherited
from LO-4b)**. Once frozen, the implementation task copies the three test files byte
for byte and shows `sha256sum -c SHA256SUMS` passing; a test that contradicts the spec goes to the
two architects jointly.

## Layout and where each file goes

| here | in the crate |
|---|---|
| `E_lo6/lo6_latin_dispatch.rs` (15 tests: 6 both tiers, 2 default only, 7 `onnx` only) | `crates/pc-cli/tests/` |
| `E_lo6/lo6_latin_cli.rs` (5 tests, the real binary, both tiers) | `crates/pc-cli/tests/` |
| `E_lo6/lo6_latin_cli_real.rs` (3 tests, `onnx` tier, all `#[ignore]`, opt-in) | `crates/pc-cli/tests/` |

No new data: the tests read the frozen LO-4b files `crates/pc-ocr/tests/data/lo4b/det_ok.onnx`,
`rec_ok.onnx` (sha256 pinned by `latin_tests_frozen_v04/SHA256SUMS`) and `real_one_line.png`
(opt-in only). No producer script is needed: every literal is a digest from a freeze record or the
upload bundle, one of two byte strings with its `sha256sum` (`E_lo6/evidence/garbage_sha256.txt`),
or the LO-4b reference text "Lati" / "Hello, world!" (`latin_tests_frozen_v04/D_lo4b/evidence/`).

Freeze record: `SHA256SUMS` (paths relative to `E_lo6/`; the 3 test files).

## Running

```
cargo test -p pc-cli --test lo6_latin_dispatch --test lo6_latin_cli                    # default tier
cargo test -p pc-cli --features onnx --test lo6_latin_dispatch --test lo6_latin_cli    # onnx tier
PANEL_OCR_LATIN_DETECTOR=/path/to/PP-OCRv3_mobile_det.onnx \
PANEL_OCR_LATIN_RECOGNIZER=/path/to/latin_PP-OCRv5_mobile_rec.onnx \
  cargo test -p pc-cli --features onnx --test lo6_latin_cli_real -- --ignored
```

Scope the opt-in run with `--test lo6_latin_cli_real`: a bare `-- --ignored` over the crate or the
workspace also runs these three, and with the variables unset they are RED, not skipped (PLAN D9).

## OPEN DECISION B1 (maintainer, inherited from LO-4b, unchanged)

`the_latin_branch_builds_a_factory_that_reads_every_box_with_the_latin_engine` RUNS the two LO-4b
toy ONNX graphs in the `onnx` tier, which CI runs; spec §7.2 says "CI must not run models".
`a_valid_onnx_file_with_an_unexpected_digest_is_refused_on_its_digest` reads a toy file but
builds no session. `a_latin_file_with_the_expected_digest_that_is_not_onnx_is_refused_at_startup`
attempts a session build on a 30-byte non-ONNX file, which fails while parsing (no graph exists).
Every other test builds no session. If B1 is ruled "toy graphs stay off CI", the one
graph-running test moves with LO-4b's tests (e.g. under the same opt-in), and the Latin success path
is then pinned only by the opt-in real-weights file.

## OPEN DECISION D6 (maintainer): `clean` with `ocr_engine = "latin"`

Options, consequences and the recommendation are in `PLAN.md` D6. The tests pin option (B), loud
refusal at startup while `ocr_enabled = true`:
`clean_with_the_latin_engine_and_ocr_on_is_refused_at_startup` and
`clean_with_the_latin_engine_and_ocr_off_runs_and_exports_the_page`. Under another ruling those two
are replaced through the joint-architect route before the freeze; the other 21 tests do not depend
on D6.

## API the implementer must provide

`PLAN.md` section 2. A scratch reference that passes everything is `E_lo6/scratch_impl/`
(`ocr_REFERENCE_SCRATCH.rs` + `reference_impl_SCRATCH_not_for_merge.diff`, which also carries the
`lib.rs` wiring); a starting point, not trusted code. The stubs used for the red evidence are
`ocr_STUB.rs` (with the same `lib.rs` wiring).

## Evidence (`E_lo6/evidence/`)

All runs in a scratch copy of the repository (`tar` copy without `target/`, own `CARGO_TARGET_DIR`),
never in the real tree; both deleted afterwards.

- `red_with_stubs.log`: stubs -> default tier 0 of 13 (5 cli + 8 dispatch), `onnx` tier 0 of 18
  (5 + 13), opt-in 0 of 3 with the variables set.
- `cli_file_vs_unmodified_head.log`: `lo6_latin_cli.rs` (binary only, compiles against HEAD) on the
  unmodified HEAD: 2 of 5 GREEN in both tiers, by design (the regression guards
  `ocr_without_the_ocr_engine_key_uses_the_manga_default` and
  `clean_with_the_latin_engine_and_ocr_off_runs_and_exports_the_page`); 3 red.
- `green_with_reference.log`: reference 13/13 (default), 18/18 (`onnx`), opt-in 3/3 with the
  variables set and 0/3 (red, "is not set") with them unset.
- `hermetic_probe.log` (review finding F6): with an INVALID app config at
  `$XDG_CONFIG_HOME/panel-ocr/config.toml` and `$HOME/.config/panel-ocr/config.toml` and
  `RUST_LOG=trace` in the test environment, `lo6_latin_cli.rs` is 5/5 in both tiers and the opt-in
  file 3/3; the control (the same file with the five `env` lines and the `RUST_LOG` removal taken out
  of `run()`) is 0/5, every test failing on "failed to load app config".
- `mutations.txt` (`mutate.py`, both tiers + the opt-in file with the variables set, 34 test runs per
  mutant): **29 of 29 real mutants red** (the first draft's
  25, plus the independent review's A-D, which all survived the first draft: mismatch labels
  `expected`/`actual` swapped; the Latin remedy without `--cache-dir`; the manga arm re-implemented
  without the sha256 check; the recogniser's actual digest omitted), plus 1 EQUIVALENT mutant green
  as expected ("run_clean keeps the manga-only factory": under D6 (B) the refusal makes that call
  unreachable with Latin selected; under option (A) it would be the main `clean` mutant), plus the
  review's 2 PROBES E and F red as expected (not defects: they document the only constraints on
  the interim sentence, PLAN section 4). Each substitution is asserted to apply exactly once; the
  reference is restored byte for byte (checked against the `.diff`).
- `user_visible_messages.txt`: the stderr of the scratch `onnx` binary for each refusal (what a user
  sees today, PLAN section 4).
- `scratch_workspace_bar.txt`: the scratch copy with the reference and the revised tests installed:
  `fmt --check`, the workspace tier (1630 passed, 0 failed, 4 ignored), the a11 gate alone (1/1),
  the `pc-cli/onnx` tier (1708 passed, 0 failed, 34 ignored), clippy `--all-features -D warnings`,
  and the CI-equivalent `RUSTFLAGS=-D warnings cargo check` in both feature sets, all exit 0.
- `real_weights.log`: the opt-in run (re-run on the revised files), plus the first draft's
  observation that an all-zero replay mask made the page "no text detected".

## Known limits

- "Byte for byte unchanged" for the manga default is pinned by its refusal messages (exact text in
  the `onnx` tier, verbatim constant in the default tier) and by a SOURCE test that the dispatch's
  `MangaOcr` arm is the call `build_factory_for_device(cache_root, device)`
  (`the_dispatch_sends_manga_ocr_straight_to_build_factory_for_device`, PLAN section 2). That
  `build_factory_for_device`'s own body is unchanged is reviewable in the diff, not tested; the
  SUCCESS path of manga-ocr is not run here (it needs the manga models), and the existing manga
  tests are what cover it.
- The interim sentence of the missing-file message (PLAN D4) is not required by any test. It is
  constrained only by negative assertions that read the whole message: it may not contain the
  present file's backticked full path, "sha256" (review probes E and F, red in `mutations.txt`) or
  "encoder_model.onnx" (PLAN section 4).
- A recogniser-only digest mismatch with a VALID detector is pinned only by the opt-in test (CI has
  no file with the production detector digest); CI pins the recogniser's expected AND actual digest
  through the both-files mismatch test (the two files hold different bytes) and its expected digest
  through the constants test.
- The order "presence of both before any digest" is pinned for a missing recogniser; a missing
  detector with a corrupt recogniser is not separately tested.
- The success path through the real binary is opt-in only (`the_ocr_command_reads_a_latin_page_
  with_the_real_models`); in CI the binary is exercised only on refusals.
- Not pinned: the exact wording of every message (fragments only), the `LATIN_*` constant names,
  `check_clean_ocr_engine`'s signature.
- Only Linux was used; the binary tests use paths with no quoting surprises (`tempfile` names).
  The hermetic environment sets the Windows and macOS discovery variables too (`APPDATA`,
  `LOCALAPPDATA`; macOS reads `HOME`), but was only run on Linux.
- Not covered (surviving mutants of the review's harness, outside the fix brief): `clean`'s refusal
  restricted to `device = "cpu"` (with `cuda` the run still stops at the Latin CUDA refusal) and a
  presence check by `exists()` instead of `is_file()` (a directory named like a model file).
