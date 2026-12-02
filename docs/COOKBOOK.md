# Cookbook — recurring failure patterns and how we decided

Working notes for this project's *process*, not its algorithms. The spec
(`PIPELINE_SPEC_V1.md`) says what to build; this file says how we have been getting it
wrong and what we do about it. Each entry is a pattern we hit more than once, or one whose
cost was high enough to be worth never repeating.

Read this before an audit, before ratifying a deviation, and before trusting a green test
suite. Numbered §-references are to `PIPELINE_SPEC_V1.md`.

---

## 1. A test whose name claims more than its assertion verifies

**The dominant defect class of this project.** Recorded as the general rule in §16.19
item 8. Six instances found in one audit pass; the suite was green throughout.

Worst case: `pc-detect/tests/d7_run.rs` had a helper documented as comparing "every field
(handles by `path`), which is strictly stronger than string equality". It wasn't.
`ImageHandle`'s `PartialEq` (`pc-core/src/image_handle.rs:107-113`) compares `path` only,
and in memory mode both sides are `None` — so the field is skipped entirely. An auditor
proved that two runs over **different images** (masks of 460 vs 623 non-zero pixels)
compared EQUAL. The test could not fail.

Other shapes of the same bug:

- `assert!(tensor.is_f32() == (tensor.element_type == ELEMENT_TYPE_F32))` — where
  `is_f32()` *is literally that comparison*. Asserts `x == x`.
- `assert_eq!(f(x), f(x))` — same function, same input, both sides.
- A CI step named "frozen snapshot guard" that counted `.snap` files instead of checking
  their paths. A snapshot in the wrong place passed.
- Comments asserting properties nobody verified: `noisy_gray`'s "bit-identical across
  platforms" claim, `padding_tiers_compose`'s per-step-vs-end-clamp note.

**The rule:** for every assertion, ask *what concrete wrong value would make this line
fail?* If you cannot name one, the line is decoration. For any `PartialEq`-based
assertion, go read the `impl` — a derived-looking `PartialEq` may compare almost nothing.
Prefer asserting on the specific bytes/fields you care about over comparing two whole
structs.

**Corollary:** the same scepticism applies to a doc comment. A false comment is worse
than no comment, because the next reader will build on it. Four doc-vs-code
contradictions were found in the same pass.

---

## 2. Never claim a contract doesn't exist based on a grep

The most expensive mistake of the session, and the reason rule 3 exists.

A review gate flagged that our change violated a "do not cache failures" contract. I
grepped for `retry|retries|re-attempt|transient`, found nothing, and told the user
emphatically the finding was "factually wrong" and "no such contract exists."

§16.12 item 2 said, in words none of those terms match:

> *"Only successful ONNX construction is cached; failures are not cached."*

Both Opus architects found it independently, on the same spec I had just searched.

**The rule:** a grep proves a *string* is absent, never that a *concept* is absent. Before
denying a clause exists, read the relevant section — the whole section — or ask an agent
whose context is the spec rather than a search index. And when the tooling flags
something, the prior probability that a stop-gate hallucinated a spec clause is much lower
than the probability that my search terms were wrong.

**How it was fixed:** the sentence was quoted verbatim in §16.19 and marked
**SUPERSEDED**, with item 2 rewritten to "neither outcome is retried within a run." A
superseded clause is never silently deleted — the next reader needs to know the rule
changed and why, otherwise they will reintroduce it.

---

## 3. Upstream PanelCleaner is the tiebreak oracle

When the spec is ambiguous or two readings conflict, the answer is in
[VoxelCubes/PanelCleaner](https://github.com/VoxelCubes/PanelCleaner) — the implementation
this project is a port of. This is now standing policy, and it has already earned its
keep twice.

It is cheap to consult properly (a full local run, not just reading Python). Verified
end-to-end against upstream commit `0afa21f`; run from a scratch directory:

```bash
# 1. uv, user-local. `python3 -m venv` needs the python3-venv package, which needs sudo.
curl -LsSf https://astral.sh/uv/install.sh | UV_INSTALL_DIR="$PWD/uvbin" sh
export PATH="$PWD/uvbin:$PATH"

# 2. upstream at a pinned commit -- an oracle nobody can re-run is not an oracle
git clone https://github.com/VoxelCubes/PanelCleaner.git
git -C PanelCleaner checkout 0afa21fd6caab5bee0ab8ef51a5a19fc4bd9dda3

# 3. venv, and point uv at it for every subsequent `uv pip`
uv venv pcvenv
export VIRTUAL_ENV="$PWD/pcvenv"

# 4. the DETECTOR-PATH SUBSET of requirements.txt. Do not use `-r requirements.txt`:
#    it drags in PySide6 (Qt GUI), simple_lama_inpainting, pytesseract, psd-tools and
#    dbus-python, none of which the detector path touches. This filter reproduces
#    exactly the set that works; PyYAML is icon-cache-only per upstream's own comment.
grep -vE '^(PySide6|simple_lama_inpainting|pytesseract|psd-tools|strenum|dbus-python|pywin32|win10toast|pyuac|PyYAML)' \
  PanelCleaner/requirements.txt | grep -vE '^\s*$' > detector-reqs.txt
uv pip install --torch-backend=cpu -r detector-reqs.txt

# 5. prove the detector entry point actually imports before trusting any output
PYTHONPATH="$PWD/PanelCleaner" ./pcvenv/bin/python -c \
  'import pcleaner.ctd_interface as c; print("OK", hasattr(c, "model2annotations"))'
```

~1.6 GB, no sudo, ~10 minutes. `--torch-backend=cpu` resolves `torch==2.13.0+cpu` /
`torchvision==0.28.0+cpu`; the default CUDA build is several GB larger for no benefit here.
Add `--dry-run` to step 4 to re-verify the recipe resolves without downloading anything.

**Install the real dependency rather than stubbing it.** `pcleaner.ctd_interface` failed on
`No module named 'manga_ocr'` — it is in `requirements.txt`, and the filter above keeps it.
Stubbing it would have produced an output that looks like upstream's but isn't: the exact
failure mode an oracle exists to prevent. Step 5 exists for the same reason — an import
error surfaced at run time is easy to paper over with a mock.

**Pin what you compared against.** Record the upstream commit SHA, the resolved dependency
versions (`uv pip freeze`), the weights' sha256, and the input page's sha256 alongside any
result. Without those, a divergence found later cannot be attributed to us or to them.

### What this found

Upstream's `group_output` (`comic_text_detector/utils/textblock.py` ~:483-491):

```python
for blk in blk_list:
    if len(blk.lines) == 0:                      # <-- guards BOTH branches below
        bx1, by1, bx2, by2 = blk.xyxy
        if mask is not None:
            mask_score = mask[by1:by2, bx1:bx2].mean() / 255
            if mask_score < mask_score_thresh:
                continue                          # the false-positive filter
        blk.lines = xywh2xyxypoly(xywh)...        # line synthesis
```

The `if len(blk.lines) == 0:` guard wraps the filter **and** the synthesis. Upstream
therefore applies its false-positive filter **only to line-less blocks**. Our §8.3 step 6
applies `mask_coverage < 0.1` to **every** block, justified at spec line 686 as *"exactly
the code path upstream takes when the line map yields nothing."*

It isn't. On the test page upstream's blocks had 3 and 2 line polygons, so upstream never
ran the filter on them at all. **Consequence: a block with DBNet lines and low mask
coverage is kept by upstream and dropped by us — a silently missing text box.** It did not
materialise on that page (2 boxes = 2 boxes), but it is structural. It also explains the
1–3 px top-left inset in our coordinates: upstream's `xyxy` is line-informed, ours is the
raw YOLO box.

*Status: awaiting architect ratification — either narrow our filter's scope to match, or
correct the provenance sentence to say the parity is conditional. Do not leave it as a
sentence that claims unconditional parity.*

**The lesson beyond the bug:** a parity claim verified on one page is a claim about that
page. This one was written as a claim about the algorithm. When you write "this matches
upstream", say *on what input you checked*, and check whether the code path you compared
was even taken.

### Extending the recipe to the LaMa / full-CLI path (2026-11-27)

The recipe above covers the detector path only. To run upstream's whole `clean` command, including its LaMa inpainting:

- **Clone:** `curl`/`git` against `VoxelCubes/PanelCleaner` returned HTTP 403 from the sandbox proxy (GitHub access is scoped to the
  project's own repository). Use the `add_repo` tool (`access: read`; it attaches nothing and says so), then
  `GIT_LFS_SKIP_SMUDGE=1 git clone --depth 1 https://github.com/VoxelCubes/panelcleaner /home/user/voxelcubes/panelcleaner` and
  `git fetch --depth=1 origin 0afa21fd6caab5bee0ab8ef51a5a19fc4bd9dda3 && git checkout 0afa21fd...` (the default branch tip was already `0afa21f`).
- **Dependencies:** the filtered `requirements.txt` above **plus** `simple_lama_inpainting` (do not filter it out here), `psd-tools>=1.11.0` and
  `pytesseract` (the Python wrapper only; `pcleaner.main` imports both at module level, no Tesseract binary needed). Do not stub them (same rule as
  `manga_ocr`). PySide6 is still not needed. Install with `uv pip install --torch-backend=cpu -r reqs.txt`; the venv plus models is about 3 GB.
  Resolved on 2026-11-27: torch 2.15.0+cpu, torchvision 0.29.2+cpu, numpy 2.5.5, opencv-python 5.1.0.95, Pillow 13.0.0, simple-lama-inpainting 0.1.0.
- **Isolation:** set `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, `XDG_DATA_HOME` into a scratch directory and `PYTHONPATH=<clone>`, then run it as
  `python -m pcleaner.main ...` (the `pcleaner-cli` console script is only created by the wheel build).
- **Models:** `python -m pcleaner.main load models --cpu` downloads the ONNX detector `comictextdetector.pt.onnx` (sha256 `1a86ace7…`, the **same file**
  this port pins) and the LaMa `anime-manga-big-lama.pt` (TorchScript, 205,717,870 bytes, sha256 `479d3afd…`; **not** the artifact this port uses:
  `lama-manga.onnx`, 207,482,644 bytes, sha256 `50a1abae…`). Whether the two share weights is not known.
- **Inpainting on:** the built-in profile has `inpainting_enabled = False`. `profile new u1 <path>`, then change that line to `True`, then
  `clean <dir> -o <out> --profile <path> --hide-analytics`. Output names match this port's (`pageN_clean.jpg`, `pageN_mask.png`).
- **Cost, 15 pages of ~770x1200, CPU only:** default profile 37 s wall; with LaMa 8 min 33 s wall (13 min 52 s CPU).

---

## 4. Classify a failure by what the function takes, not by how it feels

Three separate bugs came from getting per-image vs run-fatal wrong, and the resolution is
a single mechanical test.

**Ask: does the failing function receive the image?**

| Function | Takes image? | Classification |
|---|---|---|
| `DetectorProvider::initialize_detector(&self)` | no | image-independent *by construction* → provider may declare run-fatal (§16.19 item 4) |
| `TextDetector::detect(&self, image)` | yes | image-dependent *by construction* → per-image `Failed { step: Detect }`, exit 2 (§5.2) |

This is decidable by reading a signature, which is why it beats intuition.

Two things that are **not** valid reasons to promote a failure to run-fatal:

- *"It will obviously fail for every image too."* Deterministic ≠ run-fatal. A profile that
  makes every page fail in masking, or a replay dir with every fixture missing, is still
  §5.2's business. Reading it otherwise swallows §5.2 whole.
- *"The `StageError` variant looks fatal."* Both a provisioning refusal and a missing
  replay fixture arrive as `StageError::Model`. **Fatality is declared by the provider**
  (`DetectorProvider::failures_are_run_fatal`, defaulting to `false`), never inferred at
  the consumer. That is §16.19 item 5, and it exists because inferring it from the variant
  is what caused the live defect below.

**The live defect this fixed:** a missing replay fixture for page 7 aborted the whole
batch, killing pages 1–6 — a direct violation of §16.12 item 3, sitting in committed code.

**A related trap — §16.19 item 5(b) is a predicate, not a law.** I once cited it to argue
session poisoning was run-fatal. It is the criterion a *provider* uses when declaring its
own failures fatal; it is not a universal statement about all failures everywhere. When
quoting a clause, check whether its subject is the thing you are applying it to.

---

## 5. Don't manufacture an image-independent failure out of a shared resource

`OnnxDetector` had held one `Mutex<Session>` for the entire run (`DEVIATION(15)`;
`concurrent_models > 1` was warned-and-ignored in v1), and every image had cloned the same
`Arc`. The original `detect` had held the guard to the end of the function — so the critical
section had covered `bind_outputs`, `validate_output_shapes`, `decode_blocks`, `decode_mask`:
all pure arithmetic on owned data, in our own code.

One panic in that arithmetic had poisoned the session, and every remaining page had got
`Inference("ONNX session mutex was poisoned")` — **a failure named after our lock rather
than its cause, which no spec clause had asked for.** Note the shape: correctly classified per
§16.12, and still wrong, because the failure itself was our invention.

**The fix (§16.19 item 10) had been:** hold the lock for exactly `Session::run` plus the copy
into owned `Vec<f32>`; decode outside it.

```rust
let (metas, values) = {
    let mut session = self.session.lock().unwrap_or_else(/* recover, see below */);
    let runtime_outputs = session.run(ort::inputs![input])?;
    extract_outputs(&runtime_outputs)?      // SessionOutputs borrows the session
};                                          // guard dies here
decode_outputs(&metas, &values, &boxed.geometry)   // ungated, no lock held
```

**Two things that made this correct rather than merely narrower:**

1. **Don't add a panic site while fixing a panic-poisoning bug.** `decode_outputs` became
   public over two independent slices, so `values[binding.blks]` would be a fresh panic
   surface. It validates `values.len() == metas.len()` and every bound index, returning
   `StageError::InvalidInput`. Self-defeating otherwise.
2. **Poison recovery needs a per-site justification, not a precedent.** We recover poison
   in two places for two *different* reasons: `pc-cli/src/detector.rs` because its mutex
   guards `()` (no invariant to corrupt); `pc-detect/src/onnx.rs` because `ort` rc.12's
   `Session::run(&mut self)` (`session/mod.rs:212`) delegates to `run_inner(&self)`
   (`:272`), which only *reads* `Session`'s three fields — the `&mut` is an aliasing
   device so `SessionOutputs<'s>` can't coexist with a second run. Cost of a mid-run panic
   is a leak, not corruption.

   **"We recovered poison elsewhere" is never a reason.** Cite the sources in the comment
   so an `ort` bump has a concrete thing to re-check.

**Follow-up (2026-08-03, §16.32).** The lock this rule is about is gone: the session now lives on one dedicated worker thread and all decoding runs on the caller, so there is no lock left to poison. The rule survives its own fix, because the same trap has a second form — a worker thread that dies on one image's panic would manufacture exactly the same image-independent failure for every later page. That is what catch_unwind + resume_unwind on the worker prevents, and what the `#[ignore]`d, opt-in `perf2_mxcsr_hygiene.rs` preprocessing/inference panic tests pin; both require `PANEL_OCR_ONNX_MODEL`, real ONNX weights, and ONNX Runtime. The default-running `session_build_panic_reaches_caller_with_original_payload` test does not pin that split.

---

## 6. Prove the test *ran*, not that it compiles

The `onnx` feature's tests were type-checked by `cargo clippy --all-features` for weeks
and **never executed**. Eleven tests. `--all-features` on a check-only pass is not
coverage; clippy never links.

`.github/workflows/ci.yml` now has a separate `test-onnx` job running
`cargo test --workspace --all-targets --features pc-cli/onnx`, with a deliberate note that
`ORT_SKIP_DOWNLOAD` must **not** be set there — it is fine for clippy (which never links)
and fatal for a tier that links test binaries.

**Related trap:** `#[ignore]` is invisible in a green summary. I claimed no onnx test was
ignored; `d4_real_weights_smoke_test` is, and my grep anchored on `ignored` in a way its
reason string ran past. Count ignored tests explicitly:

```bash
cargo test --workspace 2>&1 | grep -E "^test result" \
  | awk '{p+=$4; f+=$6; i+=$8} END {print "passed="p" failed="f" ignored="i}'
```

Current bar, both tiers: **975 passed / 0 failed / 3 ignored** in the default tier and
**992 passed / 0 failed / 13 ignored** in the onnx tier. (Explicitly re-measured 2026-08-04 as
the final step after the task-#29 review fixes, with the one-liner above run for both tiers; not copied from a
prior report. This file's own text sat at 738/749 through the whole F1 Phase 2 session while the
real count moved to 855/866 then 859/870 then 860/871, three drifts an independent reviewer
caught by re-running the one-liner rather than trusting this file. §16.24 item 15 records that two
independently-written plans cited *different* baselines, 735/746 and 738/749, which is what a
hand-maintained count does. Re-measure; never quote.)

**Also:** a gate that is `#[ignore]` + `unimplemented!()` enforces *nothing*. Four of them
(§8.7(A)6, §8.7(B)9, §9.7(B)11, §11.7(B)13) are placeholders blocked on F1. That is a
deliberate, documented state — but never count them as coverage.

---

### 6a. A falsification probe that cannot reach its target reports success

Worse than no falsification, because it produces the *evidence* of one. Three instances in a
single edit, all the same underlying cause — **a hand-wrapped document, addressed as if it were
flat text**:

1. A test required `Bash` and a write-permission phrase **on one physical line** of `CLAUDE.md`.
   Rewrapping a paragraph split `can write` across the break and turned it red. §16.26 item 8's
   hazard — line breaks in a hand-wrapped file are semantic — landing in a check written to guard
   prose.
2. The fix flattened the file with `split_whitespace().join(" ")`, which **keeps the blockquote
   `>` markers as tokens**, so flattening inserted `>` between the words either side of every
   break. The phrase still never matched. The check now failed on *correct* text.
3. The probe meant to prove the fixed test could fail ran `text.replace("shell writes are
   prevented by instruction alone", "[x]")` on the **raw** file, where that phrase is split across
   lines with `> ` between. It matched nothing, removed nothing, and the test passed — which I
   briefly read as "the fix works".

Instance 3 is the dangerous one. A probe that silently no-ops is indistinguishable from a probe
that ran and found the property intact, and it *confirms* whatever you hoped.

- **A falsification must be shown to have changed something.** Assert the mutation landed —
  diff it, checksum it, or print the removed span — before believing the result. "The test still
  passed after I broke it" is only evidence if you know you broke it.
- **Prefer a mutation that cannot fail to apply.** Deleting a whole block, or renaming a single
  token that appears verbatim (`Bash` → `Shell`), beats editing a sentence that might be wrapped.
  Both replacements worked here; the phrase-level one did not.
- **Never write a per-line predicate over hand-wrapped prose.** Normalise first, and strip
  markup markers (`>`, `#`, list bullets) before joining — not just whitespace.

---

## 7. Never accept a produced output as its own expected value

Accepting a snapshot declares *"whatever the code emitted is the truth."* If the code was
wrong that day, the bug is frozen as the expected value and the test defends it forever —
it then proves only that the code still does what it did, never that it matches the spec.

**Snapshots were dropped project-wide** by §16.20 (Fable tie-break); `insta` is out of the
manifest and both former sites use hand-written assertions. The principle did not go away
with them — it moved to **F1's recorded detector fixture** plus a committed upstream oracle
run (§16.20 item 3, `docs/DETECTOR_ORACLE.md`). Read rule 12 for *why* it moved, which is
the more useful lesson.

The break in the circle must come from **outside the code under test**:

- A hand-trace derived from the spec text.
- A recorded run of upstream PanelCleaner (rule 3) — but **per field, not per site.**
  Upstream is a real oracle for `scale`, `image_size` and box geometry, and *not* for
  `raw_mask` (a different algorithm — measured IoU 0.258, since v1 ships
  `MaskRefineMode::Simple` and upstream runs `refine_mask`), `mask_coverage` (a different
  operand — upstream's `group_output` gets the *unrefined* mask, ≈2× apart), or
  `confidence` (not persisted at all). For the §9.7(B)11 tiers it is *worse* than a
  hand-trace, because §14.2, §14.3 and §14.13 all perturb that stage's input. "Upstream is
  a stronger oracle" is true only where upstream computes the same quantity.

**And it must not be self-attested.** §16.13 item 4: the reviewer has to be independent of
whoever produced the artifact. If I derive the expected value using the same reading of the
spec that produced the code, and generate the output by running that code, a misreading
confirms itself. Same reason F3 needed a *recorded model signature*
(`tests/fixtures/recorded/model_signature/`, sha256-verified against the real artifact by
`xtask/src/model_signature.rs:91`) instead of asserting `ROW_STRIDE == ROW_STRIDE`.

**Running the oracle is not the same act as judging it.** Producing the upstream run may be
done by whoever produced the artifact — every degree of freedom (version, commit, profile,
model sha256 *and backend*, page sha256, command line) is enumerated in committed
provenance and reproducible by a third party, so nothing can be smuggled in. **Signing the
verdicts may not.** That asymmetry is what lets an agent do the mechanical work while the
human's job shrinks to a checkable list.

**Prefer an exact identity to a tolerance.** Where a divergence has a known mechanism,
state it as an equation and assert it. Concrete: `upstream.xyxy == bbox(ours.rect ∪
bbox(upstream.lines))` held 8/8 coordinates on one page and, when deliberately attacked on a
12-box page it had never seen, **10/10 blocks and 40/40 coordinates**. A tolerance would
have bought nothing and cost real detection power — ±3 px per edge is ±12–19% of area on
small boxes, and would absorb exactly the off-by-one letterbox error §14.14 exists for.

**Know which quantities are unmeasurable before promising to measure them.** Two independent
probes found that a **1-LSB** input difference (our f32-exact bilinear vs OpenCV's
fixed-point weights: max Δ 1, 77% of pixels identical) moves a detection confidence by
**0.079–0.089**, while §8.3 step 4's objectness and class gates both sit at 0.4. So no
defensible confidence tolerance exists — one spanning the noise also spans "kept" and
"dropped". Geometry, measured under the same perturbation, stayed exact. Gate geometry;
record confidence as a diagnostic and say so.

---

## 8. Tests are frozen — but know the four exits

Once written, a test is not edited to make it pass. Only the implementation is iterated.
There are exactly four legitimate ways out, and picking the wrong one is how a suite
rots:

1. **Additive strengthening** — adding a *new* assertion or test alongside the existing
   ones. Always allowed. Precedent language: *"a frozen-test addition, not an amendment"*
   (§16.14 item 4).
2. **Contradiction with the spec** — the test asserts something the spec forbids. Goes to
   **both** Opus architects jointly, never a unilateral edit by Codex or the orchestrator.
   Recorded as a §16.x ratification when resolved. Real instance: §11 item 22, where a
   test built a region with σ = 0.1 while asserting it got selected under a strictly-greater
   cutoff at 0.25 — unsatisfiable, and the slip was in a test whose actual subject was
   something else.
3. **A deliberate deviation from upstream** — gets a `DEVIATION(n)` comment at the
   implementation site plus a §14 register entry. §16-only deviations use the qualified
   form `DEVIATION(§16.11 item 5)`.
4. **A ratified structural change discharges the test's protective purpose** — a prior
   ratified decision (a hoist, a consolidation, a de-duplication) lands underneath a test
   that was written to guard against exactly the drift the decision now performs on
   purpose, so the test's "agree" comparison becomes an identity comparison it can never
   fail. This is exit 2's machinery (joint architects → adjudication on disagreement →
   §16.x ratification transcription, reviewed by `fresh-reader` before commit) without
   exit 2's literal "spec contradiction" wording — nothing in the spec is being
   contradicted, the test's *subject* has been removed by a change the spec already
   authorized elsewhere. The forcedness test from below still applies before reaching for
   this exit: does the ratified change actually make the comparison an identity (checked
   by grep/measurement, not assumed from the change's description), and does deleting the
   test lose no coverage nothing else in the workspace now provides (checked by running a
   real re-fork/mutation probe against the tree, not by reasoning about it)? Real instance:
   §16.53, where §16.42's composite/morph hoist made 8 of `l1_morph_equivalence.rs`'s and
   `l4_composite_equivalence.rs`'s cross-crate "agree" tests compare two `pub use`
   re-exports of the one real implementation — a joint architect/rust-engineer pass
   measured which ones were still each the sole workspace detector of some regression
   class (real mutation probes, not inspection) before any were deleted, and a replacement
   structural tripwire (a source-set gate asserting the real implementation and re-export
   sites match a pinned list) was built and demonstrated red-on-mutation before the
   sole-detector tests it replaced were removed.

Keep the §14 register and the code in sync **in both directions** — it has desynced each
way: entries present in the register with no comment at the implementation site, and
comments in code with no register entry.

### The test that tells a drafting slip from an amendment

Exit 2 is the one people reach for wrongly, because "the test looks wrong to me" and "the
test *is* wrong" feel identical from inside a failing run. The question is **not** whether
the file is committed, or whether the test has ever been green — both are convenience. It is:

> Does the corrected assertion claim **less about the system** than the original did?

If yes, it is an amendment: route it to both architects. If no — same variant, same class,
same subject, and the changed value is the only one the field's definition admits — it is a
drafting slip, and correcting it is the CLAUDE.md step-2 test-review landing late.

**The decisive property is forcedness.** In the F1-C case an assertion expected
`UnverifiableMechanism { index: 0 }` where the entry's block index was 1. Four sibling
emission sites all carried the block index, and three of the author's *own* assertions in the
same file required that reading — including `PhantomUnmatched { index: 9 }` against a 5-block
artifact, where 9 is meaningless as a list slot. So **no implementation that satisfied its
neighbours could ever have satisfied it**: an unsatisfiable assertion, same shape as §11 item
22's σ = 0.1 case.

**Where it stops.** If both readings were defensible — no other emission site, no sibling
depending on it — then choosing the one that makes the code pass is a design decision
disguised as a typo, and it goes to the architects under exit 2. Forcedness is what makes the
edit safe; convenience never is.

Corollary worth its own line: **a delegate that stops rather than editing a frozen test has
done the right thing even when the test is the thing that is wrong.** It cannot see
forcedness from inside the task — that needs the sibling assertions and the emission sites,
which is the reviewer's view, not the implementer's.

### Do not accept a predicate that merely makes the tests pass

The mirror of a bad test edit is a bad *implementation* edit: a condition tuned until the
suite goes green. Real instance from F1-C — five controls expected no `NoOracleField` rows, and
the fix that arrived was

```rust
let emit_no_oracle = actual_branch == IdentityBranch::LineLess
    && expected_rect == upstream_rect
    && expectations.unmatched_ours.is_empty()
    && expectations.unmatched_upstream.is_empty();
```

Whether *this pair's* upstream block carries a confidence value has nothing to do with whether
some **other** block is unmatched, whether this pair was line-informed, or whether its geometry
held. Every clause is unrelated to the question the field answers. It passed all five controls
and would have reported NO-ORACLE coverage as clean on any real page — which have both
line-informed pairs and unmatched entries — defeating the very requirement (§16.20 item 3(d))
that an absent upstream value be *recorded* rather than pass silently.

**Test for it:** for each clause of a new condition, ask *"what does this have to do with the
thing being decided?"* A clause that cannot be justified from the field's own definition is a
curve-fit, and a green suite over one is worth less than a red suite. When the intended rule is
not inferable from the tests, that is the finding — say so and hold, rather than shipping the
predicate that fits.

**And then ask why it wasn't inferable.** In this case the answer was not "the implementer
missed it": **the draft's own tests contradicted each other.** Two tests expected two
`NoOracleField` rows on a `bare_block` pair; five expected zero rows on the same input shape.
No predicate over pair state can separate contradictory expectations, so the curve-fit was the
only thing available — the unrelated clauses were a *symptom* of the inconsistency, not the
disease. A delegate producing an unjustifiable condition is therefore evidence to re-read the
specification it was given, not only the code it wrote.

The root cause is worth naming because it recurs: the two tests expecting rows were **written
first**, and the five expecting none came later, as controls whose *subject was something
else*. The earlier expectations were never re-read against the later ones. That is the same
class as indexing a sample by position (`samples[5]`, silently re-pointed when a variant was
inserted) and as a loose `.any(matches!(..))` sitting among exact-vector siblings — **a
draft-wide invariant asserted in one place and silently contradicted in another.** Three
instances in one task.

Cheap defence, before handing a draft to an implementer: **one pass over every expected-value
assertion in the file asking only whether they agree with each other.** Not whether each is
right — whether any two make incompatible claims about the same input shape. Prose review does
not surface this; the contradiction is invisible until something has to satisfy both.

A deeper instance of the same defect in that draft: a *document property* ("upstream did not
record confidence") and a *comparison finding* shared one output channel. Nothing diverges when
one side simply has no data — calling it a divergence is a category error, and it is what made
a vector length depend on block count. **Check that each output channel carries one kind of
claim.** Ratified as **§16.25** (joint architects), which adds the reusable discriminator: *does
the row's truth depend on the relation between two sides, or on one artifact alone?*

*Honest note on this paragraph:* it was committed **before** either architect ruled on the
redesign it describes. Both concurred, so the record is consistent — but had they rejected it,
this entry would have needed correcting. Writing a lesson ahead of the ratification it depends
on is its own small defect, and the §-anchor above exists so a future reader can see which came
first.

---

## 9. Verify your monitor before you trust it

Three monitors reported progress that wasn't there. All three failed silently, which is
the whole problem.

- `pgrep -c -f 'cargo|rustc'` **matched its own shell**, because the pattern string was in
  that shell's command line. Reported "cargo/rustc=2" when zero were running. Use a
  bracketed class: `[r]ustc`.
- **Agent output-file size is not progress.** Those files sit at 131 bytes until the agent
  completes, then jump to full size. A monitor watching `wc -c` sees a hang that isn't one
  and a finish it can't distinguish from a crash.
- A monitor **guessed the status JSON's shape**. Use the companion `status --json` API and
  read the real key (`running`), don't infer it.

**The rule:** pick a signal that provably changes when work advances, and *test the monitor
against a known-idle state first.* A monitor that always says "fine" is worse than none —
it converts a hang into a silent wait. Per `CLAUDE.md`, an unchanged state for a full
interval is a suspected hang to investigate, not slow work to wait out.

---

## 10. Report the thing you actually verified

A running list of my own over-claims, kept because the pattern repeats and the correction
is always the same: state what was measured, on what, and what remains unmeasured.

| Claimed | Actually |
|---|---|
| A new concurrency test was "the proof the existing suite couldn't give" | It passed **299/300** runs against a deliberately gate-less implementation. Fixed with `Barrier::new(4)` + 25 fresh-provider iterations |
| Two `assert_json_snapshot!` sites "exist" | Both are comments inside `#[ignore]`d `unimplemented!()` bodies; `insta` isn't a dependency of any crate |
| A CLI failure prints one `fatal:` line | Empirically `error: model error: …`, exit 1. `pc-cli`'s fatal path returns `Err(anyhow!(..))` from `run_pipeline` *before* `BatchSummary::render` is consulted. I had passed an advisor's description into the spec verbatim without running the binary |
| No onnx test was `#[ignore]`d | `d4_real_weights_smoke_test` is |
| Caps lead-ins weren't house style | Precedent exists at spec `:2243`. Normalised anyway, but as a judgment call, said so |
| Doubted a keystone test as circular | It *was* externally grounded, via the sha256-verified recorded signature |

Codex is subject to the same rule: it judged `validate_output_shapes` "required no
extension" when its messages named a failing shape but not the output's name or siblings —
leaving three of four failure paths diagnosable and one not. **A subagent's self-report is
a claim, not a verification.** Re-run the suite yourself; read the diff.

---

## 11. Small operational notes

- **`cargo` is not on the default PATH** for dispatched agents. Every Codex prompt needs
  `export PATH="$HOME/.cargo/bin:$PATH"`.
- **Git has no configured identity** in this environment (`fatal: empty ident name`). Match
  the existing commits via env vars rather than writing `git config`:
  `GIT_AUTHOR_NAME=Claude GIT_AUTHOR_EMAIL=noreply@anthropic.com` (+ `GIT_COMMITTER_*`).
- **`python3 -m venv` fails** (`python3-venv` absent, installing it needs sudo). Use
  user-local `uv`.
- **Committing is pre-authorized** once `CLAUDE.md`'s verification bar is met — all of it
  actually run, not assumed. **Pushing still requires being asked.**
- **`git commit -a` does not stage untracked files.** It silently committed a `CLAUDE.md`
  edit while leaving out the new file the commit was *about*. `git status --porcelain` after
  every commit; `??` lines mean the commit is incomplete.
- **A dispatched agent can revert your concurrent edits, and a commit message will then
  describe content that does not exist.** Three edits to this file were wiped by a Codex job
  restoring it while the Orchestrator was editing it in parallel; the loss surfaced only
  because `git status` after `git add -A` did not list the file the commit message talked
  about. **Diff what you actually staged against what your message claims, before pushing** —
  and prefer not to edit a file while a write-agent is running anywhere in the tree.
- **A file being written by an agent gives phantom readings, in both directions.** (a) The
  Orchestrator ran `cargo test` while a Codex job was executing its own probes — which
  temporarily rewrite a real definition file — and saw **five tests red that were fine**; a
  clean re-run showed all green. (b) A second Codex job read that file mid-write, saw a
  transient failing state, reported it as lacking functions it actually contained, and
  declined the task; its refusal was *correct* given what it saw. A failure observed during
  someone else's write is not evidence — check mtime and `git status` before believing a red.
- **Do not run the verification bar while a heavy job is running in the background.** A wall-clock
  test (`pc-denoise` `n1_nlm::a11_performance_gate_256x256_grayscale_single_threaded`) failed during
  the onnx tier while an all-cores `clean` run was going, and the failure aborted the tier at 288 of
  1546 tests; on an idle machine the same test and the whole tier were green. A chained
  `cmd1; cmd2; git commit` also committed past the red line, so a commit message claiming the bar
  was green was wrong for that commit (corrected in `docs/WORKSTATE.md`). Wait for the background
  job, read the tier's own pass/fail totals, and gate the commit on them (`&&`), not on the order of
  the commands.
- **The `a11` wall-clock gate also fails with NO background job: run it alone** (measured
  2026-12-01). Inside `cargo test --workspace` it shares its test binary with the other `n1_nlm`
  tests, which run in parallel threads and compete for the same cores: it measured 1.41 s against
  the 1.2 s limit there, and 0.75-0.79 s (three runs) when run alone, on an otherwise quiet
  4-core container, so the failure was intra-binary contention, not machine load and not a code
  regression. It is a frozen test, so the fix is in how the bar is run, not in the test. The bar
  that gates a commit is therefore: `cargo test --workspace -- --skip a11_performance_gate`, then
  `cargo test -p pc-denoise --test n1_nlm a11_performance_gate` (the gate, alone, must pass), then
  the onnx tier with the same `--skip`, then clippy and fmt, each chained with `&&`. Coverage is
  unchanged (the gate still runs, isolated); say in the commit message that this is how it was run.
- **The local bar must also include the CI-equivalent build, or CI can be red for months unseen**
  (found 2026-12-02: `main`'s CI had been red since 2026-08-11). `ci.yml` sets
  `RUSTFLAGS=-D warnings` for every job and builds `xtask` WITHOUT its own `onnx` feature in both
  test tiers (`cargo test --workspace --all-targets` and the `pc-cli/onnx` tier, which does not
  enable `xtask/onnx`), so every item only the `onnx` commands use is dead code there: 29 errors in
  the binary, 14 in the test target, and the tier fails before any test runs. Local runs missed it
  because they compile without `-D warnings`, and `clippy --all-features` enables `xtask/onnx`.
  Add to the bar, in a SEPARATE target directory so the flag change does not rebuild the normal
  one, **with `cargo check`, not `cargo test --no-run`**:
  `CARGO_TARGET_DIR=target/ci-check RUSTFLAGS="-D warnings" cargo check --workspace --all-targets`,
  then the same with `--features pc-cli/onnx`, then `cargo clippy --workspace --all-targets
  --all-features -- -D warnings`. `dead_code` and the other lints that failed CI are rustc lints,
  so `check` reproduces them without generating code: measured 2026-12-02, the `check` target
  directory was 0.46 GB, while each `cargo test --no-run` build under a different `RUSTFLAGS`
  needed about 25 GB of its own and filled the 252 GB volume twice in one day (every command then
  failed with "no space left on device" and lost its output).
  **Delete the extra target directories as soon as they have been used** (`rm -rf target/ci
  target/ci-check`; spell the paths out, a glob is refused by the sandbox): they are
  regenerable build output and nothing reads them later. Only run the tests the way CI runs them
  (no `--no-run`, no `--skip`; the `a11` gate then shares its binary with the other `n1_nlm` tests,
  see above) when a CI TEST failure has to be reproduced, in its own target directory, and delete
  that directory afterwards too. macOS and Windows legs cannot be reproduced on this container.
- **A subagent's transcript output file is NOT a progress signal.** It is not written
  incrementally, so size and mtime stay frozen while the agent works. Judging by it declared a
  live reader dead twice; one of those was producing a 99k-token review that found four
  blocking defects. Watch the files the agent is *editing* instead — that worked every time.
- **The `codex:rescue` wrapper often returns `completed` in ~40s having launched a background
  job and written nothing.** Six times in one session. Treat its completion as "dispatched",
  not "done": check the artifact, and re-dispatch a **fresh** task rather than resuming.
- **Closed, 2026-07-30 (F1 Phase 2 T6):** `provenance_is_current`'s redundant condition 2 and the
  R1–R23 doc comment in `provenance.rs`; the exemplar's one-line cross-reference to
  `f1_oracle_derivation.rs`; the exhaustive `Divergence::variant_name()` (additive — `class()`'s
  `_ =>` wildcard is untouched, see the note below); FROZEN headers on `f1_oracle_comparator.rs`
  and `f1_oracle_derivation.rs`; and doc comments on `OracleBlock`'s `eng_expanded`/
  `lines_pre_expand`/`expand_size`. Five of the six items in the Phase-1-review list below this
  one, done — only the genuine spec ambiguity (§16.28 item 4 / §16.27 item 6) remains open.
- **`UpstreamBoxOutsideFrame` has NO register entry, and this is correct — do not add one without
  a fresh ruling.** §16.27 item 11 ratifies it as a *decision* ("adopted as a GATING row, 0/38
  today") but explicitly leaves it **untranscribed**: landing it "needs its own ruling" and would
  be "a 20th variant by its own ratification, not a consequence of this one." No
  `Divergence::UpstreamBoxOutsideFrame` variant, logic, or test exists anywhere in
  `crates/pc-detect/`. This bullet previously read "it is adopted as a gating row … but has no
  register number yet," which one agent read as "already implemented, just needs a §14 entry" —
  it isn't, and it caused exactly that: a §14 entry describing it as live comparator behavior,
  caught by the stop-time review gate and reverted (§14's "not registered here" note). **Adopted
  as a decision ≠ implemented** — say so plainly next time this comes up, rather than repeating
  the parenthetical that caused the defect.
- **Still owed, as of 2026-07-30, from Phase 1's post-implementation review (§16.28's
  derivation-schema landing) — one item left, the rest closed by T6 above:**
  - A genuine spec ambiguity, escalated rather than resolved unilaterally: does §16.28 item 4's
    "does not apply" (for a `derivation == None` pair) mean §16.27 item 6's derivation-conditional
    18(i) message reverts to its pre-erratum unconditional form, or is simply unavailable/silent for
    that pair? `f1_oracle_comparator.rs`'s frozen
    `the_refuting_pair_is_attributed_to_leg_one_by_the_monotonicity_message` test runs on a `None`
    pair and its name asserts the former reading; nothing in code depends on the answer today
    (`UnionMonotonicity` carries no runtime message), but the test's own licence is unclear. Needs
    the two Opus architects jointly, per cookbook rule 8's routing for a frozen-test question — not
    a unilateral call.
- **Still owed, as of 2026-07-30, from the independent post-Phase-2 review — one HIGH, tracked
  before the atomic recording commit, not before this note:**
  - **HIGH, needs a joint-architect ruling, not a unilateral fix:** §16.27 item 1(c)'s third
    `YoloSplit` conjunct — "the unmatched ours-side parent's `rect == rect_yolo`" — is verified
    nowhere. The recorder's own check (`record_detector_oracle.py`) compares the parent block
    against itself (`rect_yolo` is read off the same upstream block `parent_xyxy` names), which is
    `X == X` by construction, confirmed by running a probe and watching the comparison stay `True`
    even after mutating the yolo table upstream of the tag step. The comparator does not check
    derivation laws at all (`oracle.rs`'s `validate_mechanism`'s `DocumentedSplitMerge` arm is a
    no-op, `=> {}`), so nothing anywhere verifies the actual cross-side conjunct. Latent today
    (`YoloSplit` is 0/14 on the three candidate pages). Closing it needs a design decision —
    `Mechanism::DocumentedSplitMerge` carries no upstream index today, so the comparator has no way
    to know *which* split sub-block an ours-side parent corresponds to — which is why this is a
    ratification question and not a patch.
  - **MEDIUM, ratified but unscheduled:** §16.29 item 2 grafts a correction from the losing
    position — "the `provenance.rs:336-341` comment does over-cite … the comment's citation should
    be corrected (comment text only)." Still unlanded at `crates/pc-testkit/src/provenance.rs`
    around `validate_detector`'s `CommittedPathOutsideGroup` comment (find it by its citation of
    "§16.24 item 2 requires the page to live inside the declaring group" — that's the over-claim to
    fix; the actual ground is item 1's frozen walker plus item 2's walker-visibility mandate).
    Comment-only, zero behavior change, safe to land whenever someone is next in that file.
  - **MEDIUM, becomes a real bug the moment the atomic commit executes §16.29's page move:**
    `xtask/src/env.rs`'s `Ready` probe and `xtask/src/record.rs`'s `DETECTOR_PAGE_SOURCE` constant
    both still point at `tests/fixtures/upstream/oracle_pages/...`. After the atomic commit moves
    P01 to `tests/fixtures/recorded/detector/...` (per §16.29 item 2), both need to read from the
    new location, or the detector group starts reporting `MangaPagesMissing`/skipped with a
    misleading message on every future recording attempt. In scope for whoever executes the atomic
    commit; not done as part of landing the recorder.
  - **MEDIUM, cheap, not yet done:** `ensure_cpu_execution_provider`'s only call site passes it the
    same constant it compares against (`record.rs`), so the refusal path can never fire and is
    untested; nothing anywhere asks the constructed `OnnxDetector` which execution provider it
    actually selected. And the recorded `ours` provenance pins (`execution_provider`,
    `intra_threads`, `inter_threads`, `profile_non_default`) are literals matching today's
    `TextDetectorConfig::default()`, not read from the resolved config that was already available —
    change the default and the recorded provenance would silently misreport (cookbook rule 12's
    shape).
  - **LOW, test-quality, not correctness:** `provenance_negative_controls_name_the_specific_violation`
    asserts violations with `contains`/`.any(matches!(..))` rather than exact-vector equality, unlike
    every other f1 test's convention — an unexpected extra violation would pass silently. The hand-
    built test manifest in the same module doesn't match the real script's emitted shape (an extra
    `profile_non_default` key, a shorter `dependency_versions`), so it can't catch a script-side
    field regression.
  - Neither `f1_oracle_comparator.rs` nor `f1_oracle_derivation.rs` carries a `FROZEN` header, unlike
    every other `crates/pc-detect/tests/*.rs` file — both are frozen by three spec sections' worth of
    prose but not by a marker in the file a future editor actually opens.
  - `OracleBlock`'s `eng_expanded`/`lines_pre_expand`/`expand_size` fields have no doc comment at
    their declaration site, unlike every sibling field on that struct — the reasoning for why the
    "REQUIRED together" conditional binds the recorder rather than the type (§16.28 item 1(e)) lives
    only in the spec and the PR history, not at the type.

- **`cargo test --workspace` silently swaps which `panel-ocr` binary sits at
  `target/debug/panel-ocr`** (2026-11-27, two read-only architect consultations). `pc-cli` has
  `default = []` and an opt-in `onnx` feature, and four `pc-cli` integration tests
  (`x1_cli.rs`, `x1_ocr_no_side_effects.rs`, `x1_unsupported_format.rs`,
  `g1_c_device_refusal.rs`) use `CARGO_BIN_EXE_panel-ocr`, so a feature-less
  `cargo test --workspace` builds the bin without `onnx`. Cargo keeps one un-hashed hard link per
  binary name, pointing at whichever hashed build under `target/debug/deps/` ran last (checked:
  `find target/debug/deps -samefile target/debug/panel-ocr`). A feature swap fails loudly on the next
  launch (the "compiled without the `onnx` feature" refusal, exit 1), and a process already running
  keeps its old inode (inferred, not run). The quiet risk is a *different build between launches*
  (feature set, and by the architect's reading `[profile.test]` opt-level 1 vs `cargo build`'s 0),
  which makes multi-launch experiments and timings unreliable; the test binaries also execute that
  same shared path (it is baked into them). **No spec change needed:** after
  `cargo build -p pc-cli --features onnx`, *copy* the binary to a stable path outside `target/`,
  check `! grep -aq 'compiled without the `onnx` feature' <copy>`, and run only the copy; a
  long-lived agent or benchmark names that copy in its brief. While someone else is using
  `target/debug/panel-ocr`, run the commit gate in a private tree:
  `CARGO_TARGET_DIR=<scratch>/target-gate cargo test --workspace` (cold build, delete afterwards;
  disk was 35 GB free against a 24 GB `target/`). Rejected: `default = ["onnx"]` (stops the
  x86_64-apple-darwin release leg, and contradicts §16.17 item 1 and §16.33 item 10) and
  `--exclude pc-cli` (contradicts CLAUDE.md's "do not substitute a crate-scoped run"). Unverified
  (consultation experiments E1/E4, not run): that `--exclude pc-cli` really skips the bin, and the
  profile-hash explanation.
---

## 12. Check that a review gate points at the artifact that carries the risk

The most expensive kind of wrong safeguard is not a missing one — it is one that exists,
looks rigorous, and guards a copy.

§15.10(a) mandated a hand-traced human review before the first `insta` snapshot could be
committed. Sound-sounding, and aimed at nothing. Under `ReplayDetector` (§7.2.1) the
snapshot's `rect`, `class_index` and `confidence` are **copied out of
`_detector_blocks.json` untouched** (`crates/pc-detect/src/lib.rs`); the only values it
computes are `mask_coverage`, the survivor set, `scale` and `image_size`. So the gate
reviewed a transcription, while the recorded fixture — the artifact that actually accepts
model output as truth, and the one a wrong `PAD_VALUE` or a mis-cropped mask would poison —
had **no safeguard at all.**

Both Opus reviewers converged on this independently, from opposite directions, and Fable's
ruling was that an amendment strengthening the snapshot review *"does not cure that
inversion — it decorates it."* The fix was to delete the snapshots and re-aim the obligation
at the recording step.

**The test to run on any gate you write or inherit:** trace the value backwards from the
assertion to where it was *produced*. If the answer is "another committed file", the gate is
checking a copy, and the risk lives one hop upstream. A gate on derived data can only catch
derivation bugs — never the input it derived from.

**And ask what the gate *enumerates*, not only what it asserts** — see rule 13, which is the
same family and cost three more iterations to find.

Two related traps in the same family:

- **A dependency graph that hides the same inversion.** `insta` was declared in the
  workspace manifest and used by zero crates, while a CI job policed snapshot *paths* with
  an allowlist derived from insta's naming convention rather than from any real macro call —
  the job's own comment admitted the paths were UNVERIFIED. A guard whose expectations were
  never confronted with reality is rule 9 in a different costume.
- **A constant change that turns a passing test vacuous — or worse, silently valid.** When
  `PAD_VALUE` moved 114 → 0, six assertions comparing pixels against `Rgb([PAD_VALUE; 3])`
  stayed sound only because no test's content colour was black. A seventh
  (`to_nchw_divides_by_255_and_not_by_256`) used `PAD_VALUE` as its sample byte, where
  `0/255 == 0/256` — that one *failed*, which is the lucky outcome. **After changing any
  constant a test compares against, re-derive whether each assertion can still fail.** And
  check the non-test direction too: the change was safe only because nothing identifies the
  pad region *by colour* (`crop_letterbox` uses `dw`/`dh` geometry), so a black-bordered
  page cannot be mistaken for padding. That was the real risk, and it needed a grep, not an
  assumption.

---

## 13. Ask what a gate *enumerates*, not only what it asserts

Rule 1 asks whether an assertion can fail. That is necessary and not sufficient: an
assertion can be perfectly falsifiable and still be **blind to everything outside the set it
iterates**. A gate is only as complete as its input set, and the input set is usually
invisible in the assertion.

The recorded-fixture digest gate (§16.13 item 6) took **five** iterations. Each version was
green, each looked thorough, and only the last one was both:

| # | what it bound | how it stayed satisfiable while broken |
|---|---|---|
| 1 | three hand-named artifacts | never visited `tests/fixtures/recorded/model_signature/` at all — it declares digests as `output_sha256`/`source_sha256`, so even a generic walk keyed on `sha256` found nothing there, leaving a committed file verified by nothing |
| 2 | counts: 6 declarations, 4 committed | **cardinality is not identity** — duplicate one declared path, drop another, and the totals still read 6/4 while the dropped fixture goes unverified |
| 3 | the exact sorted *sets* of paths | a declaration could sit in the wrong group's `PROVENANCE.json`: path set identical, every byte verified, but no provenance file described its own group |
| 4 | + group locality | **coverage ran one direction only** |
| 5 | + every file is declared | — |

Iterations 1–4 are rule 1's family: the check was satisfiable without doing the work.
**Iteration 4→5 is a different failure and the reason this rule exists.** The gate verified
that every *declaration* had a matching file with the right bytes in the right group — and
never that every *file* had a declaration. It enumerated group **directories**, never the
files inside them. An orphan fixture could sit in the tree with no digest and no provenance,
trusted by every consuming golden test. Proven by copying a fixture to
`nlm/undeclared_orphan.png`: the gate passed.

**The question that finds this class:** for each thing the gate protects, *what does it
iterate to find them?* If the answer is "a list I wrote", "a set derived from the artifact
under test", or "the manifest", then anything absent from that source is unguarded — and
absence is exactly what you are trying to detect. Bidirectional coverage means enumerating
**both** populations independently and asserting they match.

**Corollary — a broad exemption is the bypass wearing different clothes.** Closing this
needed exactly two exemptions (a group's own `PROVENANCE.json`; the root `.gitkeep`), each
named. `ignore dotfiles` or an extension allowlist would have re-opened it silently. So the
exempt set is itself asserted: a stray file must not pass by merely *looking*
exemption-shaped.

**Two related traps in the same family:**

- **A hard-coded expected count is a ratchet in the wrong direction.** It fails when
  something is added — the safe case, since a human then looks — and passes when something
  is quietly swapped. Prefer asserting the expected *set*; the count comes free from it.
- **Diagnostics are part of the gate.** A count mismatch says "6 != 7" and sends the reader
  hunting. A set mismatch can say which paths appeared unexpectedly and which expected ones
  went missing. The second costs a few lines and turns a failure into a fix.

*Honest note on how these were found:* the review gate caught iterations 1, 2 and 4, not me,
and iterations 1 and 2 were my own specification errors — I chose the count as the safeguard
and named only three artifacts. What I did do right was falsify each fix myself rather than
accept a report (rule 10), which is how the locality and orphan proofs got run at all. Every
row above was demonstrated by deliberately breaking the tree and watching the gate fail, then
restoring it — and `git status --porcelain -- tests/fixtures/` being empty is a hard
precondition before any commit, because a leaked probe is precisely the corruption this gate
exists to detect.

---

## 14. When you change a shared format, enumerate its READERS

Rule 13 asks what a gate enumerates about the artifacts. This is the same question one level
up, and it cost a broken build: **when a ratified decision changes a shared on-disk format,
enumerate every reader of that format, record the enumeration, and state the acceptance gate
as a set covering all of them.**

§16.24 item 1(a) made *"`recorded_provenance.rs` green with the file unmodified"* **the**
acceptance gate for the `PROVENANCE.json` migration. That gate was correct, precisely aimed,
and passed. It was also aimed at one of **two** frozen readers:
`crates/pc-testkit/tests/model_signature.rs` hand-indexed `output` / `output_sha256` /
`source_sha256` at top level, the schema moved them under `records[]`, and it failed. Two
architects planned this, a Fable ruling adjudicated it, and the Orchestrator reviewed the
drafted tests specifically for this defect class. None of the four enumerated the consumers.
The stop-time review did.

- **Record the enumeration; do not re-derive it.** Re-deriving it is what nobody did. §16.24
  item 19(c) now lists all six readers and writers, and a new one carries the gate with it.
- **A one-line grep is the whole cost — but only if you read all of its output.** This is the
  trap I then fell into, one item later, and it is worth more than the original lesson.
  `grep -rn "PROVENANCE" --include=*.rs crates/ xtask/` does find every reader. I ran it, piped
  it through `head -40`, and `xtask/src/calibrate.rs` — five hits — fell past the cut. I then
  wrote *"I have now enumerated all of them and there is no third"* into a normative spec clause,
  on a truncated result. The grep was right; the truncation was mine.

  It cost a silent defect: `calibrate.rs` hand-indexed the old nesting, `serde_json`'s index
  returns `Null` for a missing key, and the surrounding code skipped the row when null — so
  `calibrate-goldens` would have dropped a row from a **generated document** with no error. Latent
  only because the committed doc predated the migration.

  **So: an enumeration that is `head`ed, `grep -v`'d, or eyeballed is not an enumeration.** Count
  the hits per file (`| awk -F: '{print $1}' | sort | uniq -c`) so a truncated read is visible as a
  number, and never write "this is all of them" next to a command whose output you did not read to
  the end.

  **A case-sensitive filter is a filter, and this recurred.** Scanning §16.26 for lines that would
  trip its own gate, the pattern was written from the spec's *printed* verb list — `SUPERSEDED`,
  `NARROWED` — all uppercase, and it silently skipped the line reading `superseded by §10.5/§13`.
  Four trip-lines existed; the scan reported three. The miss was caught only by re-running with
  `grep -i` on a hunch. The spec's verb list is displayed in the case the markers happen to use, so
  a pattern copied from prose inherits a restriction the prose never intended: **when the artifact
  you are grepping is human text, case, plurals and inflections are part of the enumeration, not
  decoration.** Same failure shape as the `head -40` above — a filter narrower than the question,
  trusted because it returned results.
- **Producers are not the risk; readers are.** The writers were migrated as an obvious part of
  the task. It is the reader nobody remembered that breaks, because a reader can be in a
  different crate, in a test rather than in `src/`, and reach the format through a
  hand-indexed `serde_json::Value` that no type system connects to the change.
- **Hand-indexing is the drift vector.** `provenance["output"]` compiles forever and fails at
  runtime; `GroupProvenance` fails at the parse with a path in the message. Where a shared
  format has a typed definition, read through it — the writer and the reader then share one
  definition and the next change is a parse error, not a silent absence.

**Corollary — an adaptation needs a condition-by-condition table, not a claim.** "Nothing is
weakened" is exactly the assertion rule 1 says to distrust when it arrives without evidence.
The `model_signature.rs` adaptation was justified by counting: **7 checked conditions became
9**, with three `.as_str().expect(...)` premise checks *absorbed* by a typed parse that is
strictly stronger, and three genuinely new (`committed` is true, `source` names the model, and
the parse itself as a named failure). Write the table; the arithmetic is the argument.

**And the sharpest part of this one:** the reader that did **not** break is the more useful
finding. `the_signature_group_records_its_provenance` sailed through the format change because
it asserts only that the file is non-empty valid JSON and `is_object()`. **Had it been the only
test, the migration would have looked clean.** A test whose name claims it checks that a group
"records its provenance", whose assertion checks essentially nothing — rule 1's dominant defect
class, caught in the act, by a migration it failed to notice.

---

## 14a. A pipeline with an adjudicator but no adversary misses whatever nobody disputes

Rule 14 says enumerate the readers. This is the organisational version of the same gap, and
it explains why the defects in the F1 sequence reached the repo despite four reviewers.

**Fable is convened only when the two Opus architects disagree, and is advisory-only
otherwise. So it sees disputes and never sees ordinary work.** But none of these was a
dispute:

| defect | who missed it |
|---|---|
| §16.24 item 1(a)'s single-consumer framing | architect, engineer, Fable **and** orchestrator |
| item 18(h)(ii) "residuals must be zero" | written by the orchestrator, re-read by nobody |
| item 20(b) "NO count fields" | contradicted a ratified clause; nobody compared them |
| item 5's derivation applied past its scope | concurred by both architects as written |
| three supersession markers | asserted in the new entry, old sites left unqualified |

Every one is a place **everyone agreed because nobody checked**. A structure that routes
disagreement to an adjudicator has no one whose job is to attack a consensus — and
consensus is exactly where a shared blind spot survives.

What did catch them was the **Codex review gate**, for a reason worth naming: it reads the
code without knowing the intent, and it does not care who agreed. A reviewer who was in the
room when the decision was made reads the artifact *plus* what the decision was supposed to
achieve, and the gap between those two is invisible to them.

Three fixes, in descending value:

1. **Mechanize what can be mechanized.** The supersession cross-check became a test
   (`CLAUDE.md`, Notes). It is the only one of these that does not depend on anyone
   remembering, which is precisely why it ranks first — the other two are habits, and habits
   are what failed five times in one task.
2. **Review the transcription, not only the ruling.** Rulings got two architects; the §16.x
   entry transcribing them got none, and *every* transcription had a defect.
3. **Call a fresh reader for a ratification, not only for a dispute.** One section, cheap,
   and aimed at consensus rather than conflict.

**Generalisation worth carrying past this project:** when a review structure keeps missing a
class of defect, check whether it is *triggered* by conflict. If so, it cannot see agreement,
and the cheapest repair is a reader with no stake in the decision — or better, a check that
needs no reader at all.

---

## 14b. Run the entry that ratifies a gate through the gate

§16.26 ratifies a supersession-marker gate. Its own Layer A example was written as
`**SUPERSEDES: §16.20 item 3(d)**` — a *real* anchor, in a code fence, and the only such token in
the file. The drafted parser has no fence-awareness, so the entry would have failed the gate it
ratifies three ways at once: no back-pointer at the named target, a marker count of 4 against a
pinned 3, and an extra row in the ratified set. **The first red the gate ever produced would have
been caused by its own ratification.**

Nobody had run it because the measurement predated the entry — the draft was measured at an earlier
commit, and the ratification was written afterwards and never re-scanned. That gap is structural,
not careless: a gate is designed against the artifact as it *was*, and the ratification changes the
artifact.

- **The check is one command and it belongs in the ratification, not after it.** Scan the new
  section with the gate's own pattern before committing. If the gate is not implemented yet, scan
  by hand — the pattern is written down in the entry.
- **A gate over human text must be discussable inside that text.** Otherwise the document cannot
  document its own convention. The fix is a non-parsing placeholder (`§X item N`) plus a stated
  rule that mentions use it, not fence-awareness in the parser — fences are not the only place a
  mention appears, and a parser exception is a bypass waiting to be widened.
- **Where a scanner is line-based, line breaks become semantic.** Re-wrapping a paragraph can
  create or destroy a claim. This one bit twice: the replacement text for §16.26 item 6 was wrapped
  with the verb beside three live anchors, manufacturing three unpinned phantom rows, where the
  wording it replaced had separated them *by accident*. So an editor, a formatter, or a
  line-length tool can turn the gate red without changing a word.
- **Pin the false positives your own prose creates; do not reword the quote.** Two of §16.26's
  examples are verbatim spec lines that are claim-shaped to the scanner. Rewording them to dodge it
  would destroy the entry's virtue — that each example is a real line of this spec — so they are
  pinned in the constant and commented as quotations.

Generalised: **an artifact that asserts a rule about a class is a member of that class.** A lint
config is linted, a schema validates, a spec section about spec sections is a spec section.

---

## 14c. Never validate with a weaker parser than the real consumer

Four agent definitions were written into `.claude/agents/`, whose whole point was that a role's
prohibitions get enforced by the harness instead of by a sentence in a prompt. Before committing,
they were "validated" with a hand-rolled check that split each frontmatter line on the first `":"`
and confirmed four keys were present. It printed `OK` for all four.

**Two of the four were invalid YAML and could not load.** `description: … Read-only: produces a
design` and `description: Senior Rust Engineer. Two jobs: (1) …` — a bare `": "` inside an
unquoted YAML plain scalar is a `ScannerError`, so those two definitions failed to parse and the
prohibition they existed to enforce silently did not exist. The commit message asserted "all four
frontmatter blocks parse". It was found by a stop-time review, not by the author.

The error is not "I forgot to quote a string". The error is that **the checker was laxer than the
consumer**, so its green meant "my regex found four keys", not "this parses". Any check laxer than
the thing it stands in for reports false greens *by construction*, and a false green is worse than
no check because it is trusted.

- **A substitute check must be STRICTER than the real consumer, never laxer.** Stricter costs an
  author one unnecessary quote. Laxer costs a shipped, silently-dead enforcement. When you cannot
  use the real parser — here, no YAML crate in the workspace, and one is not worth adding for four
  markdown files — pick a rule that over-rejects: *every frontmatter value must be double-quoted, or
  contain no `": "` at all*. That admits fewer strings than YAML does, so passing it implies valid
  YAML, which is the direction that cannot lie.
- **Ask what your check would accept that the consumer rejects.** That set is your false-green
  surface. If you cannot name it, you have not evaluated the check.
- **This is the same failure as a grep narrower than the question**, which happened three separate
  times in the same session: a `head -40` that hid the rest of a file, a case-sensitive verb scan
  that missed lowercase `superseded`, and a `^#{2,3} 7.2` that concluded §7.2.1 "does not exist"
  when it is a bold-text heading. Same shape every time — **a filter narrower than the question,
  whose silence was read as an answer.** The parser case is the most dangerous of the four because
  the narrow filter was wrapped in the word "validate".

Generalised: **a validator is a claim about a consumer, and the claim has a direction.** Write it so
that its failures are false alarms rather than false assurances.

### 14c-bis. The replacement gate broke the same rule, on its other branch

The test written to enforce all of the above shipped with the same defect, one commit later. Its
rule has two branches — *quoted*, or *unquoted and free of `": "`* — and only the second was
strict:

```rust
let wrapped_in_double_quotes = value.starts_with('"') && value.ends_with('"') && value.len() >= 2;
if wrapped_in_double_quotes {
    continue;                 // accepts the entire quoted branch, checking nothing inside it
}
```

Three measured false greens, each passing the gate while `yaml.safe_load` rejects the file:
`"he said "hi" and left"` (unescaped interior quote), `"abc" trailing junk` (content after the
closing quote), and `"unterminated` — the last being the worst, because a value that starts with
`"` and does not end with one **fell through to the unquoted rules**, and was then judged by
criteria that do not apply to it.

Two things generalise, and they are worth more than the original rule:

- **"Stricter than the consumer" is a claim about every path through the check, not about the
  check.** One branch that over-rejects plus one branch that accepts unexamined is not a strict
  validator; it is a strict validator *and* an unbounded hole, and the hole sets the real accept
  set. Enumerate the branches and state the accept-set of each.
- **Never let a malformed input fall through to the rules for a different shape.** If a value
  announces itself as quoted by its first character, an unclosed quote must be an error on the
  quoted path — never a silent demotion to the unquoted path. Misclassification is how the third
  false green survived a review that had already found the first two.

The gate could only be falsified by corrupting a real definition file, which is why the holes lived:
that is expensive enough that nobody probes ten variants. The fix extracts the per-value rule into a
pure function and drives a table of accepted/rejected literals through it directly — cheap to
extend, so the next hole costs one row instead of one file edit. **A rule that can only be tested
through its real inputs will be tested rarely; extract it and test it directly.**

This is also rule 14b recurring: the gate that records this rule failed this rule. That happened
twice in one session, so treat it as the default expectation rather than an irony — **when you write
a gate that encodes a principle, run the principle over the gate before committing it.**

### 14c-ter. Three rounds on one hand-rolled validator is itself the finding

A third round followed: neither branch rejected **C0 control characters**, so a literal `\u{01}` or
`\u{1b}` anywhere in the frontmatter passed the gate while YAML raises a `ReaderError` — which
happens in the *reader*, before parsing, so it is invalid in keys and values, quoted and unquoted
alike. TAB is the exception and had to stay accepted; that was verified against `safe_load` rather
than assumed, because over-rejecting a valid input is its own defect.

Fixed branch-independently, before the quoted/unquoted split. But count the rounds: **three
successive reviews each found a fresh class of input the hand-rolled validator accepted and the real
parser rejected** — `": "` in a plain scalar, then interior quotes / trailing junk / unterminated
quotes, then control bytes. Every round was a true finding. Every fix was correct. The accept-set
shrank each time and was never *known*.

The lesson is not "keep patching until the reviewer runs out of ideas". It is:

- **A hand-rolled validator standing in for a real parser has an accept-set nobody can enumerate**,
  so "stricter than the consumer" is a hope about it, not a property of it. Each round only proved
  the previous claim wrong.
- **When patching a substitute check becomes a series, that is the signal to use the real consumer
  instead.** The original reason to hand-roll — "not worth a dependency for four markdown files" —
  was a cost estimate, and three rounds of review plus three commits is the measured cost of having
  been wrong about it. Re-price the dependency against what avoiding it actually cost, not against
  what it looked like it would cost.
  **(QUALIFIED by 14c-quater — "use the real parser" is not automatically an improvement in
  strictness; measure before you believe it.)**
- The cheap intermediate step, taken here, is to **extract the rule into a pure function with a
  literal table**, so each new class costs one row instead of one probe session. That is what made
  rounds two and three cheap; it does not make the accept-set knowable.

### 14c-quater. The real parser was LAXER than the hand-rolled rule it replaced

The dependency was approved and the gate rewritten to parse with `yaml-rust2 0.11.0`. One table row
went red, correctly, and it inverted the assumption under the whole exercise. Measured directly, both
parsers on the same four inputs:

| frontmatter case | PyYAML | yaml-rust2 0.11.0 |
|---|---|---|
| unquoted scalar containing `\u{1b}` | REJECT (`ReaderError`) | **ACCEPT** |
| quoted scalar containing `\u{1b}` | REJECT (`ReaderError`) | **ACCEPT** |
| unquoted scalar containing a literal TAB | REJECT (`ScannerError`) | **ACCEPT** |
| quoted scalar containing a literal TAB | ACCEPT | ACCEPT |

YAML 1.2's `c-printable` production excludes C0 controls other than TAB/LF/CR, so PyYAML is
spec-conformant here and `yaml-rust2` is permissive. **Adopting "the real parser" alone would have
silently dropped coverage the hand-rolled rule already had** — control bytes, both branches, closed
one commit earlier. A regression in strictness arriving inside a change whose whole justification was
more rigour, and it would have read as a hardening in the commit message.

- **"Use the real consumer" presumes there is one.** Here there are at least three: PyYAML, this
  crate, and the harness's own loader — which is neither, and is the only one that matters. A
  dependency swap replaces your accept-set with *some other implementation's*, not with the truth.
  Measure the new one against the old on the cases you already closed, or you are trading a known
  accept-set for an unknown one and calling it progress.
- **Where two conforming implementations disagree, take the stricter side and say why.** Rejecting an
  ESC byte costs an author nothing. The resolution kept `YamlLoader` for the YAML judgement and added
  a one-sentence printable-characters rule beside it. That is *not* a relapse into a substitute
  validator: the parser still decides YAML, and the extra rule's accept-set is one sentence long,
  stated and tested.
- **~~Do not pin a case the implementations disagree on unless you know which one the consumer
  follows.~~ WITHDRAWN 2026-07-30, superseded by the bullet below.** As originally written this read:
  *"Unquoted TAB is left deliberately unpinned, with a comment saying so. Pinning it either way would
  assert something unmeasured."* The code reversed that in `d60b737` — TAB is now rejected throughout
  and both cases are pinned — while this text was left standing, so for one commit the cookbook
  asserted the opposite of the gate. That gap is the defect rule 2 records: **a superseded clause is
  never silently deleted, and it is never silently left in place either.** Caught by a stop-time
  review, not by the author, in the entry whose own subject is unmeasured assertions.
- **Pin what the GATE does. Do not pin a claim about which implementation is right.** The withdrawn
  bullet conflated the two, and the conflation is the whole lesson. Whether PyYAML or `yaml-rust2` is
  correct about an unquoted TAB is genuinely unknown and genuinely unpinnable — the harness's loader
  is neither of them. But **our gate's own behaviour is our decision**, always knowable and always
  testable; leaving it unpinned means a later edit can flip it silently, which is the one thing a gate
  exists to prevent. So: reject TAB throughout, pin both cases as rejected rows, and leave the
  unmeasured question unasserted **by not claiming which parser is right** — not by declining to test
  our own behaviour. "I have not measured X" licenses silence about X; it never licenses silence about
  what our own code does.

Generalised: **a validator's accept-set is a property you measure, not one you inherit.** Swapping in
a library moves the set; it does not shrink it by default, and the direction of the move is an
empirical question with a cheap answer.

---

## 15. A supporting example can refute the claim it is cited for — check the sign

§16.20 item 12 wrote that our geometry *"agrees closely and consistently with item 3(b)'s
identity"* and offered two measured pairs as evidence. The identity is
`upstream.xyxy == bbox(ours.rect ∪ bbox(upstream.lines))`, and `Rect::merge`
(`crates/pc-core/src/geometry.rs:60-67`) is `x1.min, y1.min, x2.max, y2.max` — so a bounding
union is **monotone**, and the identity entails `upstream.x2 >= ours.x2` for any lines
whatsoever. The second pair satisfies it (ours 86, upstream 90: widened by the union, as
described). The first has ours `x2 = 111` against upstream `x2 = 110` — **one pixel in the
direction a union cannot produce.** It is evidence *against* the claim, printed in support of it.

- **Derive the constraint your evidence must satisfy, then check each data point against it.**
  The monotonicity fact is two lines of reasoning from code that was already committed. Nobody
  ran it, and the numbers sat in a ratified section for a full session.
- **Tolerance words are a smell inside a no-tolerance ruling.** "Closely" appeared in the same
  breath as item 3(c)'s prohibition on epsilons in gating rows. When a sentence needs a hedge to
  stay true, the hedge is where the defect is hiding.
- **Two data points do not support "consistently."** One regime, two samples, one of them
  contradictory, generalised to a claim about portability. Rule 3's discipline applies: say on
  what input you checked, and how many.
- **Decompose a composite claim before trusting it.** §16.24 item 18(b) splits the identity into
  a *structural* leg (a law about upstream's `group_output`) and an *empirical* leg (the two
  engines' regression heads agree). Only the empirical leg failed — and it had never been
  measured in that regime. Without the split, the failure is unattributable and the natural
  overcorrection is to distrust the whole identity.
- **Assert the entailed inequalities alongside the equality, for the message.** Equality implies
  them, so it adds no power — it adds a diagnostic. Had that existed as prose, this would have been
  caught when the section was written. **But state the diagnostic's premise in it.** This bullet
  first read *"a bounding union cannot narrow an edge, so this is an engine-geometry divergence, not
  a line-union difference"* — unconditionally, and the second clause only follows when the upstream
  box was produced by a bounding union at all. Where upstream builds a block from split lines or
  from unassigned line polygons it is `bbox(lines)` and no union is involved, so a narrowed edge is
  the expected shape and the confident attribution names the wrong cause. The first clause is a
  theorem and stands; the inference is derivation-conditional. Spec §16.27 item 6 corrects the same
  sentence where it had become normative — which is this rule recurring one level up: a diagnostic
  message is a claim, and a claim states its scope.

---

## 16. Weigh a review finding by its claim TYPE, not by a true/false ratio

Measured once at 14 true / 6 false across a stop-time review channel, then confirmed again in
the §16.27 transcription session: every false positive was a claim about what the *compiler* or
*test runner* does (disproved by a successful build, one of them raised **five times** verbatim
after the disproof), and every true finding — there, and in five separate rounds during §16.27's
drafting — was a claim about what a *file contains*: a spec sentence contradicting its own
preamble, a withdrawn citation surviving at a second site, a `BTreeSet` silently collapsing three
distinct markers into one row, a provenance-overclaim in a paraphrase record. All five of the
§16.27-session findings were real, none was a semantics guess.

**The rule:** a review channel that reads files can tell you what a file says with high
reliability; it cannot reliably tell you what code *does* at runtime without running it. Don't
average these into one confidence number — sort findings by claim type first. A finding of the
first kind ("this text asserts X, and Y elsewhere contradicts X") deserves fixing on sight. A
finding of the second kind ("the compiler will do X") deserves a build before either action or
dismissal. Treating both alike either drowns real findings in false ones or promotes a compiler
guess to the same trust level as a grep.
