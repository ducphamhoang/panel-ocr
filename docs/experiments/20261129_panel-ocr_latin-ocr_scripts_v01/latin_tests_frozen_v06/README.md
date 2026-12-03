# Tests for Latin OCR task LO-7 (spec §16.57 items 4 and 10; §16.58 items 4 and 5), v06: the two registry entries

DRAFTED 2026-12-03 by one Senior Rust Engineer test-drafting call (HEAD `77b3a36`), revised the
same day by a second Senior Rust Engineer call applying one independent review's findings F1-F7
(PLAN section 11); **NOT yet frozen**. Before the freeze: the Orchestrator's test review (CLAUDE.md step 2), an independent
review (never this call), and the Orchestrator's own run of the opt-in network test
(`lo7_latin_download_real.rs`), which this pass did not perform (brief). Decisions needing a
ruling before the freeze: D8 (the `--include-optional` help text is in scope; one test depends on
it) and the open readings A1-A5 (PLAN section 9). Once frozen, the implementation task copies the
files byte for byte and shows `sha256sum -c SHA256SUMS` passing; a test that contradicts the spec
goes to the two architects jointly.

## Layout and where each file goes

| here (`F_lo7/`) | in the crate | tests |
|---|---|---|
| `d1_resolve.rs` | **replaces** `crates/pc-models/tests/d1_resolve.rs` (exit 2, §16.57 item 10; diff `d1_resolve_vs_HEAD.diff`) | 26 |
| `lo5_latin_registry.rs` | `crates/pc-models/tests/` (name given by §16.57 item 10) | 3 |
| `lo7_latin_download_real.rs` | `crates/pc-models/tests/` (opt-in, network) | 2, `#[ignore]` |
| `lo7_latin_registry_cli.rs` | `crates/pc-cli/tests/` | 9 default tier, 10 `onnx` tier |
| `lo7_latin_registry_cli_real.rs` | `crates/pc-cli/tests/` (opt-in, real files, no network) | 1, `#[ignore]` |

No new data file and no producer script: every literal is a spec value, an upload-bundle digest or
size, or a `sha256sum` of zero bytes (`F_lo7/evidence/literals.txt`, three tools agree).

Freeze record: `SHA256SUMS` (paths relative to `F_lo7/`; the five test files).

## Running

```
cargo test -p pc-models --test d1_resolve --test lo5_latin_registry
cargo test -p pc-cli --test lo7_latin_registry_cli                      # default tier
cargo test -p pc-cli --features onnx --test lo7_latin_registry_cli      # onnx tier
PANEL_OCR_LATIN_DETECTOR=/path/to/PP-OCRv3_mobile_det.onnx \
PANEL_OCR_LATIN_RECOGNIZER=/path/to/latin_PP-OCRv5_mobile_rec.onnx \
  cargo test -p pc-cli --test lo7_latin_registry_cli_real -- --ignored  # opt-in, no network
PANEL_OCR_ALLOW_NETWORK=1 \
  cargo test -p pc-models --test lo7_latin_download_real -- --ignored   # opt-in, REAL download
```

Both opt-in files are RED, not skipped, with their variables unset (D9 pattern; PLAN D6). Scope
each opt-in run with `--test`.

## The frozen LO-6 (v05) tests

None changes. With the scratch reference all 23 stay green (dispatch 8/8 default and 13/13
`onnx`, cli 5/5 both tiers, real 3/3 with the variables set). The v05 README's claim that the
constants test "pins literals and stays green by design" is verified. Two frozen comments become
historical (PLAN A3). The reference keeps `LatinModelFile` and the two `LATIN_*_MODEL` constants as
field reads of the registry (PLAN D2), because four v05 tests name them.

## Evidence (`F_lo7/evidence/`)

All runs in a scratch copy of the repository (`tar` copy without `target/`, own
`CARGO_TARGET_DIR`), never in the real tree; both deleted afterwards. See the files for the real
output; the counts below are copied from them. `red_with_stubs.log`, `green_with_reference.log`,
`mutations.txt` and `scratch_workspace_bar.txt` were regenerated after the review fixes F1-F7
(PLAN section 11) in a fresh scratch copy; `literals.txt` and `user_visible_output.txt` were not
(no literal and no implementation changed).

- `red_with_stubs.log`: compile-only stubs (`scratch_impl/stub_SCRATCH.diff`: the two constants
  with empty strings, outside `ALL`; pc-cli at HEAD): `d1_resolve.rs` 23 passed / 3 failed (the
  three edited tests, as §16.57 item 10 recorded); `lo5_latin_registry.rs` 1 / 2 (the default-set
  test is green by design); `lo7_latin_registry_cli.rs` 2 / 7 default tier and 2 / 8 `onnx` tier
  (the two green ones are regression guards by design: plain `verify` has no Latin row, `download
  --include-optional` skips nothing); opt-in real-files verify 0 / 1 with the variables set;
  network opt-in 0 / 2 with the variable set (the stub URL is empty: "builder error", no
  connection).
- `green_with_reference.log`: the reference (`scratch_impl/reference_impl_SCRATCH_not_for_merge.diff`):
  `d1_resolve.rs` 26/26, `lo5_latin_registry.rs` 3/3, `lo7_latin_registry_cli.rs` 9/9 default and
  10/10 `onnx`, frozen v05 dispatch 8/8 and 13/13, cli 5/5 and 5/5, opt-in real-files verify 1/1
  in both tiers and v05 real 3/3 with the variables set; with the variables unset the opt-in files
  are red ("... is not set"). The network test was NOT run with the variable set (brief).
- `mutations.txt` (`F_lo7/mutate.py`; 80 test runs per mutant; regenerated after the review
  fixes): **24 of 24 real mutants red** (M1-M23 with the same failing tests as before the fixes,
  under the renamed source-pin test, and N1, the seam moved into a new `src/ocr/latin_seam.rs`),
  2 equivalent mutants green as expected, 5 probes green as expected (known survivors: P1, PLAN
  L3; N2 and N9, L1; N3, L7; N10, L8).
- `user_visible_output.txt`: what `models download` / `verify` / `path`, the `--help` of the flag
  and the Latin missing-file refusal print with the reference (scratch `onnx` binary).
- `scratch_workspace_bar.txt`: `fmt --check` exit 0; workspace tier 1642 passed, 0 failed,
  7 ignored; the a11 gate alone 1/1; the `pc-cli/onnx` tier 1721 passed, 0 failed, 37 ignored;
  clippy `--all-features -D warnings` exit 0; the CI-equivalent `RUSTFLAGS=-D warnings cargo
  check` in both feature sets exit 0. (v05 recorded 1630/4 and 1708/34; the differences equal this
  pass's +12/+3 and +13/+3 tests, which fits only if no other test was added since v05; HEAD's own
  counts were not measured in this pass.)
- `literals.txt`.

## Known limits

PLAN section 10 (L1-L8):

- L1: the binary's real download is pinned only through `ensure_available` by the opt-in test,
  and **no test pins which set the binary's install loop installs**. `d1_resolve.rs` pins the
  library's `pc_models::selected(true)` and `lo5_latin_registry.rs` its `selected(false)` (both
  test names say "download"; neither runs the command), and the two hermetic `download` tests
  observe only the skip notices. Probes N2 (`--include-optional` installing `selected(false)`)
  and N9 (plain `download` installing `ALL`) survive. A consequence of PLAN D7 (no fetcher seam;
  none added); low risk, since the reference does not change `run_models`.
- L2: the hermetic `download` tests depend on the skip notices being printed before the first
  installation.
- L3: the stale-text tests are phrase lists (probe P1 survives).
- L4: Linux only. L5: wording not pinned. L6: two pre-existing output quirks reported, not
  tested.
- L7: the source pin is a pin on literal text: a `concat!`-split literal survives (probe N3), and
  so does a quoted file name in the exempt `src/models.rs`. A seam moved into a submodule is
  caught (the walk is recursive; N1 red).
- L8: the exit code 1 asserted by
  `models_verify_with_the_flag_checks_hand_placed_latin_files_by_size_and_digest` is forced by
  the absent required models, so §16.38 item 19(d)'s "is still a failure" for a failing Optional
  Latin row is not pinned (probe N10 survives); that test also does not catch a missing
  recogniser `expected_size` arm (M10; the `expected_size` test does).
