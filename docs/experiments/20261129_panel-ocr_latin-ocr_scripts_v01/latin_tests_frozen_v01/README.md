# Frozen tests for Latin OCR tasks LO-1 and LO-2 (spec §16.57), v01

Frozen 2026-12-01 by the Orchestrator after the test-finalization pass (an independent Senior Rust Engineer call that applied Fable's rulings of §16.57 to the planner's drafts). **These files are the frozen tests**: the implementation task copies `lo1_latin_ctc.rs` and `lo2_latin_lines.rs` byte-for-byte to `crates/pc-ocr/tests/` and `oracle/*` to `crates/pc-ocr/tests/oracle/`, and must show `sha256sum -c SHA256SUMS` passing there. A test that contradicts the spec goes to the two architects jointly (CLAUDE.md); nothing here is edited by the implementer.

- `SHA256SUMS`: the freeze record (two test files, five oracle scripts).
- `oracle/`: Python producers of every literal (Python 3.13.18, opencv-python-headless 5.1.0.95, numpy 2.5.5, pinned in each script's header); `dump_db_maps.py` documents the `maps.bin` format and is not run in CI.
- `reference_impl_SCRATCH_not_for_merge.diff`: the scratch reference implementation the finalization pass wrote to show red -> green; **a starting point for the implementer to review, not a trusted artefact**. It includes prerequisites (workspace `imageproc` with `default-features = false`, the vendored dictionary asset path, a `serde_json` dev-dependency).
- `mutate.py`, `mutate_diff.py`, `evidence/`: the 32 mutation probes and raw logs (stubs: lo1 1 passed 11 failed, lo2 1 passed 24 failed 1 ignored; reference: lo1 12/12, lo2 25 passed 1 ignored; real-map differential 1049 maps, 4103 boxes, 0 maps differ; 32 of 32 mutations turn a test red).

Not covered here and still to do: the config-key tests (lo5), the composition tests, the resizers and tensors (LO-3), the registry entries (blocked on the Hugging Face repository), the `.gitattributes -text` line for the dictionary, the `DEVIATION(33)` comment.
