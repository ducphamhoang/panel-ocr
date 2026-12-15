//! A4-d site gate for the ratified Annotation claim cleanup.
//!
//! Every row is a named `(path, line, substring)` site from §16.39 items 5(c),
//! 5(d), 5(d.i), or 5(g).  The line coordinate is intentional: a file-wide
//! `contains()` check can pass after a claim moves to an unrelated paragraph.

use pc_testkit::paths;
use std::fs;

#[derive(Clone, Copy)]
struct Site {
    path: &'static str,
    line: usize,
    text: &'static str,
}

// 2026-08-10: dropped one ABSENT and one PRESENT site each, both at `docs/HANDOVER.md:39`.
// That file was self-marked "TEMPORARY, delete when consumed" and was deleted once its
// content was fully consumed into `docs/WORKSTATE.md` (see WORKSTATE's "Known stale
// sources" entry and CLAUDE.md's removed `## Handover` section) -- the site this gate
// pinned no longer exists, not because the claim it recorded became false again.
// Then README.md:188→189 (2026-08-10, same author): the final review's byte-total fix
// rewrapped the LaMa sentence in "Opting out" from two lines to three, one line above
// the `### v2` heading. The other three README rows sit above that point and did not
// move. Re-derived by searching for the heading text.
// Then +2 again (2026-08-10, same author): D3's review added the missing §14 register
// entry for `DEVIATION(30)`, two lines at `docs/PIPELINE_SPEC_V1.md:1438`. Only the rows
// BELOW that point moved (501 and 701 did not); each was re-derived by searching for its
// own text, and the two ABSENT-only rows by exact whole-line match against `git show HEAD`.
// 1450→1452, 1485→1487, 1537→1539, 2821→2823, 3822→3824, 3831→3833, 3834→3836,
// 3852→3854, 3871→3873, 3909→3911, 3916→3918, 9278→9280.
// 2026-08-10, Senior Rust Engineer, MECHANICAL RE-PIN ONLY — no row added, removed or
// re-worded, and neither count below changes. Transcribing §16.46 (the shipped-defaults
// flip) inserted a new section plus ten supersession back-pointers into
// `docs/PIPELINE_SPEC_V1.md`, moving 19 of this gate's rows: all 7 spec rows in ABSENT and
// all 12 in PRESENT. Every one was re-derived by SEARCHING FOR ITS OWN TEXT in the new
// file, never by adding a delta — the two ABSENT-only rows that pin text which no longer
// occurs (`3821`, `3899`) were re-derived instead by an exact whole-line match against
// `git show HEAD:docs/PIPELINE_SPEC_V1.md`, each returning exactly one hit. Old → new:
// 499→501, 699→701, 1442→1450, 1475→1485, 1527→1537, 2811→2821, 3812→3822, 3821→3831,
// 3824→3834, 3842→3852, 3861→3871, 3899→3909, 3906→3916, 9106→9274.
// Then 9276→9278 (2026-08-10, same author): D1's independent review ruled an amendment
// into §16.46 item 8(e), adding two more lines above this point. Re-derived by searching
// for the row's own text, as above.
// Then 9274→9276 (2026-08-10, same author, same session): the step-1a fresh-reader pass
// returned four blocking corrections to §16.46's prose, whose fixes added two net lines
// above this point. Re-derived by searching for the row's own text, as above.
//
// **CORRECTED 2026-08-10 after D2's independent review: the paragraph that stood here said
// "no row added, removed or re-worded", and by then that was false.** The MECHANICAL RE-PIN
// note above describes the transcription pass accurately; D2 then went further, because
// flipping the shipped defaults FALSIFIED three rows' pinned text at their own sites. Those
// three were re-worded, each carrying its own inline note:
//
//   * `crates/pc-config/src/default_profile.toml:20` — "Annotation is opt-in; Simple remains
//     the default" → "Annotation is the shipped default; `simple` is the opt-out"
//   * `crates/pc-config/src/profile.rs:208` — "Simple remains the shipped default" →
//     "as superseded by §16.46 items 1(a), 2 and 4"
//   * `crates/pc-config/src/profile.rs:214→217` — "DEVIATION(12): the shipped default is
//     `Simple`" → "`DEVIATION(12)` is RETIRED here (§16.46 item 2)"
//
// They were pulled forward out of D4 because D2's own edit is what made the old text false;
// leaving them would have shipped a gate that was green over a claim the tree contradicts.
// Neither count below changed — three rows moved text, none was added or removed.
//
// **What is still pinned-and-false, and therefore still D4's:** the two spec-prose rows at
// `docs/PIPELINE_SPEC_V1.md:501` ("Annotation is opt-in; Simple remains the default", in §6's
// shipped-default TOML block, which §16.46 item 5 requires rewriting) and `:2821`
// ("DEVIATION(12)` on the default `Simple` variant of `MaskRefineMode`"). Until D4 lands, a
// green run over THOSE rows means the pinned text is where it was pinned — not that it is
// true. The two claims this paragraph previously named as still-false are NOT among them:
// both were the re-worded rows above, and one of them no longer exists in this file at all.
//
// ============================================================================================
// **D4, 2026-08-10, Senior Rust Engineer (fresh spawn; §16.46 item 15's claim-site sweep).**
// Every line number below was re-derived by SEARCHING FOR THE ROW'S OWN TEXT in the current
// tree — a script that, per row, listed every line containing the pinned substring and
// compared it against the declared coordinate. No row's number was obtained by adding a delta.
// The pre-edit run of that script reported 31/31 ABSENT rows satisfied and 29/33 PRESENT rows
// satisfied; the four PRESENT rows it reported unsatisfied are exactly the four this pass
// moves, and each moved for a stated reason rather than because a line drifted:
//
//   * `docs/PIPELINE_SPEC_V1.md:501` — TEXT CHANGED, not re-pinned. §16.46 item 5 required §6's
//     shipped-default TOML line rewritten; D4 did it, so the old pinned string is gone from the
//     file except inside item 5's own verbatim quote at `:9167`. The row now pins the NEW
//     wording, and a paired ABSENT row (added below) pins the OLD wording's departure from that
//     same line, so the rewrite is gated in both directions instead of only forward.
//   * `crates/pc-detect/src/mask.rs:172 → :173` — the `refine_simple` doc comment gained a
//     sentence recording §16.46 item 2's retirement of `DEVIATION(12)`; the pinned phrase
//     ("default-value divergence from") survives verbatim, one line lower. Re-derived by
//     content: exactly one hit, at 173.
//   * `README.md:173 → :188` — the README was reframed around opting OUT (§16.46 item 15), which
//     added net 15 lines above the unchanged `### v2` heading. Re-derived by content: exactly
//     one hit, at 188.
//   * `docs/DETECTOR_ORACLE.md:52` — TEXT CHANGED, not re-pinned. That row's `grep` transcript
//     described `DEVIATION(12)` as sitting "at the default `Simple` variant"; `Simple` is no
//     longer the default variant, so the sentence was corrected in place and re-measured. The
//     row pins the corrected wording and a paired ABSENT row (added below) pins the old
//     wording's departure.
//
// **Five rows ADDED, so both counts move — +4 ABSENT, +1 PRESENT (31→35, 33→34).** Four of the
// five exist because D4's own prose corrections were otherwise ungated: a PRESENT row proves
// the new sentence is at the line, and nothing proved the OLD sentence had left it. Cardinality
// is not identity, so each addition names its own text at its own line:
//
//   * ABSENT `docs/PIPELINE_SPEC_V1.md:501` — "Annotation is opt-in; Simple remains the default".
//   * ABSENT `crates/pc-config/src/profile.rs:208` — "Simple remains the shipped default". This
//     is D2's independent review finding LOW-4: the PRESENT row at that same line is
//     citation-only ("as superseded by §16.46 items 1(a), 2 and 4"), so it guards a
//     cross-reference and not the original claim. Note the wording is deliberately NOT "the
//     shipped default is `Simple`" — that exact phrase occurs LEGITIMATELY at `:218`, inside the
//     `DEVIATION(12)`-retirement doc's verbatim quote of what it is retiring, and an ABSENT row
//     must not forbid a correctly-scoped quotation.
//   * ABSENT `docs/DETECTOR_ORACLE.md:52` — "at the default `Simple` variant".
//   * ABSENT + PRESENT `README.md:76` — the section heading. Before D4, NOTHING in this gate
//     pinned any of README's default-related prose except the `### v2` roadmap heading, which is
//     a position marker and asserts nothing about defaults. This pair gates the one edit a user
//     actually reads.
//
// **For an ABSENT row the gate checks only that THIS line lacks the text**, never that the text
// occurs nowhere else, and three of the four additions rely on that: "Annotation is opt-in;
// Simple remains the default" still occurs at `docs/PIPELINE_SPEC_V1.md:9167` (§16.46 item 5's
// verbatim quote of what it superseded) and must, since deleting a supersession's quoted subject
// is how scope gets lost. That is expected, not a defect, and is stated here rather than left for
// a later reader to rediscover as one.
//
// **ESCALATED, NOT FIXED, and deliberately left pinned-and-false: `docs/PIPELINE_SPEC_V1.md:2823`**
// ("DEVIATION(12)` on the default `Simple` variant of `MaskRefineMode`"). The paragraph above
// assigns it to D4. D4 declines to edit it, and says why rather than quietly leaving it: that
// sentence is §16.14 item 5's dated record of a comment-only change MADE on 2026-07-28, when
// `Simple` was in fact the default variant, so it is a true historical statement of a past act
// rather than a live claim. §16.46's supersession target list does not include §16.14 item 5
// (see `spec_supersession.rs`'s ten `("16.46", …)` rows), so marking it here would be an
// implementer inventing a ratification, which CLAUDE.md step 1a forbids outright. The correct
// exit is a ratified entry naming that target; D4 reports it to the Orchestrator instead of
// acting. Until then the row stays green over text that reads as false out of context — stated
// plainly so nobody later mistakes the green for a verification of the claim.
// ============================================================================================
// 2026-11-30, Senior Rust Engineer (implementer of the confidence-rescue key, §16.56),
// MECHANICAL RE-PIN ONLY — no row added, removed or re-worded, and neither count changes.
// Adding `confidence_rescue_threshold` to `Profile::TABLES` and to `TextDetectorConfig` (doc
// comment, field, `Default` line) moved the four `crates/pc-config/src/profile.rs` rows. Each
// PRESENT row was re-derived by SEARCHING FOR ITS OWN TEXT (exactly one hit each); the two
// ABSENT-only rows, whose text occurs nowhere in the file, by an exact whole-line match of
// `git show f221a30:crates/pc-config/src/profile.rs` line 208 (the commit before this edit) in the new file (exactly one hit).
// Old → new: 208→216 (three rows), 217→225; the `:218` quotation named in the ABSENT row's
// comment below is now at `:226`. The dated history above keeps the line numbers of its time.
// 2026-11-30 (§16.56 ratification, MECHANICAL RE-PIN ONLY — no row added, removed or re-worded, and neither
// count changes): the spec insertions (a §6 back-pointer and TOML line, the §8.3 step 6 back-pointer, §14 item
// 32, the new §16.56 entry) moved every spec row below them. Each was re-derived by mapping its own pinned
// line to the identical line in the edited file (a line-level diff, not a delta), asserting the line is
// byte-identical before and after. Distinct old -> new: 501->502, 701->703, 1487->1493, 1539->1545, 2823->2829, 3843->3849, 3923->3929, 1452->1458, 3834->3840, 3846->3852, 3866->3872, 3885->3891, 3930->3936, 10133->10155.
// 2026-12-01 (§16.57 ratification, MECHANICAL RE-PIN ONLY — no row added, removed or re-worded, and neither
// count changes): the spec insertions (back-pointers at §9.3 and §16, §14 item 33, the new §16.57 entry) moved the
// spec rows below them. Each was re-derived by mapping its own pinned line to the identical line in the edited file
// (a line-level diff, not a delta), asserting the line is byte-identical before and after. Distinct old -> new: 1493->1498, 1545->1550, 2829->2834, 3849->3854, 3929->3934, 1458->1463, 3840->3845, 3852->3857, 3872->3877, 3891->3896, 3936->3941, 10155->10177.
// 2026-12-01 (joint ruling on E1 added to §16.57 as item 10, plus the back-pointer at §16.46 item 11(c); MECHANICAL RE-PIN ONLY — no row
// added, removed or re-worded, neither count changes): the insertions moved the spec rows below them. Each was re-derived by mapping its
// own pinned line to the identical line in the edited file (a line-level diff, not a delta), asserting byte-identical content.
// Distinct old -> new: 10177->10180.
// 2026-12-01, Senior Rust Engineer (implementer of the `ocr_engine` key, §16.57 item 2, task LO-5a), MECHANICAL RE-PIN
// ONLY — no row added, removed or re-worded, and neither count changes. Adding `ocr_engine` to `Profile::TABLES` (one line
// above every pinned row) moved the four `crates/pc-config/src/profile.rs` rows. The two PRESENT rows were re-derived by
// SEARCHING FOR THEIR OWN TEXT (exactly one hit each); the two ABSENT-only rows, whose text occurs nowhere in the file, by an
// exact whole-line match of `git show HEAD:crates/pc-config/src/profile.rs` line 216 (HEAD = 4e106bb, the commit before this
// edit) in the new file (exactly one hit in each tree). Old -> new: 216->217 (three rows), 225->226; the quotation named in
// the ABSENT row's comment below moved `:226` -> `:227` (searched: exactly one hit). No spec row moved.
// 2026-12-01 (§6 gets the `ocr_engine` TOML line and a back-pointer to §16.57; MECHANICAL RE-PIN ONLY — no row added, removed or
// re-worded, neither count changes): the two inserted lines moved the spec rows below them. Each was re-derived by mapping its own
// pinned line to the identical line in the edited file (a line-level diff, not a delta), asserting byte-identical content.
// Distinct old -> new: 502->503, 703->705, 1498->1500, 1550->1552, 2834->2836, 3854->3856, 3934->3936, 1463->1465, 3845->3847, 3857->3859, 3877->3879, 3896->3898, 3941->3943, 10180->10182.
// 2026-12-03 (§16.58 ratification, MECHANICAL RE-PIN ONLY — no row added, removed or re-worded, neither count changes): the
// seven back-pointer lines (§6, §7.2, §14 item 33, §15 item 4, §16.23 item 1, §16.38 item 19, §16.57 item 9) and the new §16.58
// entry moved the spec rows below them. Each was re-derived by mapping its own pinned line to the identical line in the edited
// file (a line-level diff against `git show 26d6526:docs/PIPELINE_SPEC_V1.md`, not a delta), asserting byte-identical content.
// Distinct old -> new: 503->504, 705->708, 1465->1470, 1500->1508, 1552->1560, 2836->2844, 3847->3855, 3856->3864, 3859->3867, 3879->3889, 3898->3908, 3936->3946, 3943->3953, 10182->10212.
// 2026-12-03 (§16.58 fresh-reader fixes, MECHANICAL RE-PIN ONLY — no row added, removed or re-worded, neither count changes):
// the two new pointer lines at §16.57 items 4 and 10 (three and two inserted lines; every other spec edit in this pass replaced a
// line in place) moved the one spec row below them. Re-derived by mapping its own pinned line to the identical line in the
// edited file (a line-level diff against the previous uncommitted working tree, not a delta), asserting byte-identical content.
// Distinct old -> new: 10212->10217.
// 2026-12-05, Senior Rust Engineer (implementer of the `balloon_router` key, §16.59 task T1), amended per §16.59
// (pending ratification). MECHANICAL RE-PIN ONLY — no row added, removed or re-worded, and neither count changes. Adding
// `balloon_router` to `Profile::TABLES` (one line) and to `TextDetectorConfig` (two doc-comment lines, the field, the
// `Default` line) moved the four `crates/pc-config/src/profile.rs` rows. The two PRESENT rows were re-derived by SEARCHING
// FOR THEIR OWN TEXT (exactly one hit each); the two ABSENT-only rows, whose text occurs nowhere in the file, by an exact
// whole-line match of `git show HEAD:crates/pc-config/src/profile.rs` line 217 (HEAD = 8196421, the commit before this
// edit) in the new file (exactly one hit). Old -> new: 217->222 (three rows), 226->231; the quotation named in the ABSENT
// row's comment below moved `:227` -> `:232` (searched: exactly one hit). No spec row moved.
// 2026-12-05 (§16.59 transcription, task T7; MECHANICAL RE-PIN ONLY — no row added, removed or re-worded, neither count
// changes): the eight back-pointer lines (§2.7, §4.3, §5 item 6, §6, §7.2, §16.57 items 4 and 10, §16.58 item 2), §6's
// `balloon_router` TOML line, §14 item 34 and the new §16.59 entry moved the spec rows below them. Each was re-derived by
// mapping its own pinned line to the identical whole line in the edited file (a line-level match against
// `git show 4580346:docs/PIPELINE_SPEC_V1.md`, not a delta; exactly one hit each). Distinct old -> new: 504->511,
// 708->717, 1470->1481, 1508->1519, 1560->1571, 2844->2855, 3855->3866, 3864->3875, 3867->3878, 3889->3900, 3908->3919,
// 3946->3957, 3953->3964, 10217->10256.
// Re-pinned 2026-12-14 (§16.60 transcription): every `docs/PIPELINE_SPEC_V1.md` row below moved
// down by the lines §16.60, its eleven pointer lines and its two §14 items added above it
// (hunks at §2.4, §2.7, §12.3, §16.11 items 11 and 12, §16.34 item 5, §14, §16.59 (preamble and
// items 1, 4, 5, 6), the inpainting cite edit, and the section itself before the `## 16.` summary).
// Re-pinned 2026-12-15 (§16.61 transcription): the spec rows moved again, by the §6 pointer, the §14
// pointers and item 37, the §16.38 item 19 pointer, the §16.59 pointers and the §16.60 item 4 pointer
// above them, plus the section itself before the `## 16.` summary; same method (old line mapped
// through `git diff -U0 HEAD`, checked by this gate). Moves: 515->516, 721->722, 1528->1533, 1580->1585, 2868->2873, 3888->3896, 3970->3978, 1490->1495, 3879->3887, 3891->3899, 3913->3921, 3932->3940, 3977->3985, 10298->10335. The toml rows did not move: §16.61 edits one toml comment in place.
// Re-derived by mapping each old line through `git diff -U0 HEAD` and checked by this gate; the
// quoted claim texts and the row counts are unchanged.
// Re-pinned 2026-12-15 (§16.62 transcription): the spec rows moved once more, by the pointers at §14
// item 37, §16.18 items 2 and 3 and §16.61 items 2, 3 and 6, plus the section itself before the `## 16.`
// summary; same method (old line mapped through `git diff -U0`, checked by this gate). Moves: 1533->1534, 1585->1586, 2873->2874, 3896->3899, 3978->3981, 1533->1534, 1585->1586, 1495->1496, 3887->3890, 3899->3902, 3921->3924, 3940->3943, 3985->3988, 10335->10356, 2873->2874.
// After the step-1a read of §16.62 one more pointer line (at §16.61 item 7) moved the rows below it: 10356->10357.
// The quoted claim texts and the row counts are unchanged.
const EXPECTED_ABSENT: usize = 35;
const EXPECTED_PRESENT: usize = 34;

const ABSENT: &[Site] = &[
    Site {
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 516,
        text: "annotation\" rejected in v1",
    },
    Site {
        // Added 2026-08-10 (D4): pairs with the PRESENT row at this same line. §16.46 item 5
        // required §6's shipped-default TOML line rewritten; this is the wording it replaced.
        // Still present at `:9167`, inside item 5's own verbatim quote of what it superseded —
        // which is correct, and harmless here because an ABSENT row checks only THIS line.
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 516,
        text: "Annotation is opt-in; Simple remains the default",
    },
    Site {
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 722,
        text: "only `Simple` is implemented in v1",
    },
    Site {
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 1534,
        text: "rejected by `pc-detect`",
    },
    Site {
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 1586,
        text: "can reject `MaskRefineMode::Annotation`",
    },
    Site {
        path: "crates/pc-config/src/default_profile.toml",
        line: 20,
        text: "annotation is rejected",
    },
    Site {
        path: "crates/pc-config/src/profile.rs",
        line: 222,
        text: "Only `Simple` is implemented",
    },
    Site {
        // Added 2026-08-10 (D4), from D2's independent review finding LOW-4: the PRESENT row at
        // this same line is citation-only, so nothing asserted the ORIGINAL claim had left. The
        // wording is deliberately not "the shipped default is `Simple`" — that phrase occurs
        // legitimately at `:232` as the verbatim quote of what `DEVIATION(12)`'s retirement is
        // retiring, and an ABSENT row must not forbid a correctly-scoped quotation.
        path: "crates/pc-config/src/profile.rs",
        line: 222,
        text: "Simple remains the shipped default",
    },
    Site {
        path: "crates/pc-detect/src/lib.rs",
        line: 11,
        text: "still rejects",
    },
    Site {
        path: "crates/pc-detect/src/lib.rs",
        line: 14,
        text: "still rejects",
    },
    Site {
        path: "crates/pc-detect/src/lib.rs",
        line: 17,
        text: "still rejects",
    },
    Site {
        path: "crates/pc-detect/src/lib.rs",
        line: 86,
        text: "Rejects `MaskRefineMode::Annotation`",
    },
    Site {
        path: "crates/pc-detect/src/lib.rs",
        line: 90,
        text: "return Err(StageError::InvalidInput",
    },
    Site {
        path: "crates/pc-detect/src/detector.rs",
        line: 29,
        text: "so the stage can reject",
    },
    Site {
        path: "crates/pc-config/tests/defaults.rs",
        line: 113,
        text: "literal-§6-block",
    },
    Site {
        // Re-pinned 2026-08-10 (D2): the three new §16.46 item 13(d) tests and the
        // item 13(a) comment corrections added two lines above this point in
        // `defaults.rs`. Re-derived by searching for the row's own text; the paired
        // ABSENT and PRESENT rows move together so the pairing stays meaningful.
        path: "crates/pc-config/tests/defaults.rs",
        line: 358,
        text: "pc-detect is what rejects",
    },
    Site {
        // Re-pinned 2026-08-10 (D2): the three new §16.46 item 13(d) tests and the
        // item 13(a) comment corrections added two lines above this point in
        // `defaults.rs`. Re-derived by searching for the row's own text; the paired
        // ABSENT and PRESENT rows move together so the pairing stays meaningful.
        path: "crates/pc-config/tests/defaults.rs",
        line: 363,
        text: "pc-detect is what rejects",
    },
    Site {
        path: "crates/pc-detect/tests/d7_run.rs",
        line: 196,
        text: "run_rejects_annotation_refine_mode",
    },
    Site {
        path: "crates/pc-detect/src/mask.rs",
        line: 150,
        text: "DEVIATION(12): v1 ships",
    },
    Site {
        // Re-pinned 2026-08-11 (v1.5 closure + README rewrite, §16.50): the old "in
        // progress" v1.5 checklist this ABSENT row guarded against is gone entirely --
        // Annotation shipped at v1.2 and the checklist item never described v1.5 scope in
        // the current README anyway. Vacuously true at any line lacking the exact text,
        // same discipline this file already documents for other ABSENT rows; pointed at
        // the line that now carries Annotation's real, shipped status for meaningfulness.
        //   → 301 (2026-08-11, `panel-ocr inpaint` standalone subcommand (brief
        //     BRIEF_INPAINT_STANDALONE.md): README section documenting `clean`/`ocr`/
        //     `inpaint` usage gained the new command, +12 net lines above this point,
        //     re-derived by content). Pointed at the line that now carries Annotation's
        //     real, shipped status for meaningfulness.
        //   → 306 (2026-08-11, fix round (brief BRIEF_INPAINT_STANDALONE_FIXES.md): M5/M6/
        //     L10 added six net lines to the `inpaint` paragraph above this point; re-derived
        //     by content, single occurrence confirmed).
        path: "README.md",
        line: 306,
        text: "[ ] `Mask RefineMode::Annotation`",
    },
    Site {
        path: "crates/pc-detect/src/annotate.rs",
        line: 7,
        text: "not wired into anything",
    },
    Site {
        path: "crates/pc-detect/src/annotate_merge.rs",
        line: 14,
        text: "not wired into anything",
    },
    Site {
        path: "crates/pc-detect/src/annotate_refine.rs",
        line: 7,
        text: "not wired into anything",
    },
    Site {
        path: "crates/pc-detect/tests/a1_annotate_topk.rs",
        line: 19,
        text: "is *not* Annotation mode",
    },
    Site {
        path: "crates/pc-detect/tests/a2_annotate_otsu.rs",
        line: 65,
        text: "is *not* Annotation mode",
    },
    Site {
        path: "crates/pc-detect/tests/a3_annotate_merge.rs",
        line: 60,
        text: "is *not* Annotation mode",
    },
    Site {
        path: "crates/pc-detect/src/annotate_merge.rs",
        line: 22,
        text: "DEVIATION(12) retirement",
    },
    Site {
        path: "crates/pc-detect/src/annotate_refine.rs",
        line: 10,
        text: "DEVIATION(12) retirement",
    },
    Site {
        path: "crates/pc-detect/tests/a3_annotate_merge.rs",
        line: 68,
        text: "DEVIATION(12) retirement",
    },
    Site {
        path: "docs/DETECTOR_ORACLE.md",
        line: 52,
        text: "crates/pc-detect/src/mask.rs:150",
    },
    Site {
        // Added 2026-08-10 (D4): pairs with the PRESENT row at this same line. That row's grep
        // transcript called `DEVIATION(12)`'s site "the default `Simple` variant"; §16.46 item
        // 1(a) made `Annotation` the default, so the phrase was corrected and re-measured.
        path: "docs/DETECTOR_ORACLE.md",
        line: 52,
        text: "at the default `Simple` variant",
    },
    Site {
        // Added 2026-08-10 (D4): §16.46 item 15 required README's "opt into Annotation and LaMa"
        // section reframed around opting OUT. Before this pair, the only README row in this gate
        // was the `### v2` heading, which asserts nothing about defaults — so the one artifact an
        // end user actually reads was ungated for exactly the claim D4 exists to correct.
        // Re-pinned 2026-08-11 (v1.5 closure + README rewrite, §16.50): README restructured
        // (new Prerequisites/GPU acceleration/FAQ sections inserted above this point).
        // Content at line 76 changed, but the checked-absent text never occurred anywhere
        // in the file either before or after -- vacuously true either way.
        path: "README.md",
        line: 76,
        text: "### Getting the best cleaning quality",
    },
    Site {
        // Re-pin history (each event distinct, none overwritten):
        //   2779→2804 (2026-08-09, §16.42 spec insertions, task #22 ratification +
        //     its two back-pointers, +25 net lines above this point)
        //   →2811 (2026-08-10, Orchestrator, mechanical — §16.45's two small marker
        //     insertions at §16.10 item 3 and §16.11 item 9, above this point)
        // Content at the new line unchanged from what previously sat at the old line.
        // Note (added after a fresh-reader pass, 2026-08-09): for an ABSENT row the
        // gate only checks THIS line does not contain the text — it cannot verify
        // "occurs nowhere else in the file", so that is not claimed here.
        //   → 2821 (2026-08-10, Senior Rust Engineer, mechanical — the §16.46
        //     shipped-defaults ratification plus its ten supersession back-pointers,
        //     inserted above this point). Re-derived by content, not by adding a delta.
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 2874,
        text: "pc-detect's `refine_simple`",
    },
    Site {
        // Re-pinned 2026-08-09: shifted 3798→3823 by the §16.42 spec insertions
        // (task #22 ratification + its two back-pointers, +25 net lines above this
        // point). Corrected 2026-08-09 (a fresh-reader pass caught the same off-by-two
        // this exact site had in §16.39 item 5(f) — see docs/PIPELINE_SPEC_V1.md's own
        // correction there): the intended target is 3821, not 3823 (3798→3821 net,
        // since the pre-§16.42 pin was already 2 lines short of its target). Also note:
        // this exact text string (with the closing backtick immediately before
        // `; and`) doesn't occur anywhere in the current file, so this row is
        // vacuously true regardless of the line number — flagged rather than left
        // silently unfalsifiable. For an ABSENT row the gate only checks THIS line
        // does not contain the text — it cannot verify "occurs nowhere else."
        //   → 3831 (2026-08-10, Senior Rust Engineer, mechanical — the §16.46
        //     shipped-defaults ratification plus its ten supersession back-pointers,
        //     inserted above this point). Re-derived by content, not by adding a delta.
        // → 3841 (2026-08-16, §16.52's QUALIFIED back-pointer at §16.21 item 6 inserted
        //   above this point, 8 net lines; re-derived by grep, still vacuously absent).
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 3899,
        text: "`MaskRefineMode::Annotation`; and",
    },
    Site {
        // Re-pinned 2026-08-09: shifted 3874→3899 by the §16.42 spec insertions
        // (task #22 ratification + its two back-pointers, +25 net lines above this
        // point). Content at the new line unchanged from what previously sat at the
        // old line. Note (added after a fresh-reader pass, 2026-08-09): a
        // fresh-reader pass found this exact phrase DOES occur elsewhere in the file
        // (§16.23 item 6's verbatim quote at line 7700, and this entry's own citation
        // of it at §16.39 item 5(d)) — that is expected and harmless for an ABSENT
        // row, since the gate only checks line 3899 specifically, not the whole file;
        // the original comment's "no longer occurs anywhere" claim was wrong and is
        // removed rather than repeated.
        //   → 3909 (2026-08-10, Senior Rust Engineer, mechanical — the §16.46
        //     shipped-defaults ratification plus its ten supersession back-pointers,
        //     inserted above this point). Re-derived by content, not by adding a delta.
        //   → 3913 (2026-08-11, §16.50's back-pointer at §16.23 item 1 inserted above
        //     this point; re-derived by content — the ABSENT check still holds vacuously
        //     at the new line, same as the existing note above documents for prior shifts).
        // → 3921 (2026-08-16, §16.52's QUALIFIED back-pointer at §16.21 item 6 inserted
        //   above this point, 8 net lines; re-derived by grep, still vacuously absent).
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 3981,
        text: "**Annotation** last",
    },
];

const PRESENT: &[Site] = &[
    Site {
        path: "crates/pc-detect/src/lib.rs",
        line: 11,
        text: "path wired through [`run`]",
    },
    Site {
        path: "crates/pc-detect/src/lib.rs",
        line: 14,
        text: "used by the path wired through [`run`]",
    },
    Site {
        path: "crates/pc-detect/src/lib.rs",
        line: 17,
        text: "used by the path wired through",
    },
    Site {
        path: "crates/pc-detect/src/annotate.rs",
        line: 7,
        text: "supplies Annotation primitives",
    },
    Site {
        path: "crates/pc-detect/src/annotate_merge.rs",
        line: 14,
        text: "supplies Annotation merge primitives",
    },
    Site {
        path: "crates/pc-detect/src/annotate_refine.rs",
        line: 7,
        text: "supplies Annotation page-level refinement",
    },
    Site {
        path: "crates/pc-detect/tests/a1_annotate_topk.rs",
        line: 19,
        text: "A1 covers Annotation primitives",
    },
    Site {
        path: "crates/pc-detect/tests/a2_annotate_otsu.rs",
        line: 65,
        text: "A2 covers Annotation primitives",
    },
    Site {
        path: "crates/pc-detect/tests/a3_annotate_merge.rs",
        line: 60,
        text: "A3 covers Annotation primitives",
    },
    Site {
        // 2026-08-10 (D4): TEXT CHANGED, not re-pinned. §16.46 item 5 required this line's value
        // and its comment rewritten so the two agree; the old wording survives only inside item
        // 5's own verbatim quote at `:9167`, which the paired ABSENT row at this line accounts
        // for. Re-derived by content: exactly one hit for the new text, at 501.
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 516,
        text: "Annotation is the shipped default; `simple` is the opt-out",
    },
    Site {
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 722,
        text: "`Annotation` is the opt-in upstream refinement path",
    },
    Site {
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 1534,
        text: "accepted by config and selects the upstream refinement path",
    },
    Site {
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 1586,
        text: "stage selects the `MaskRefineMode::Annotation` refinement path",
    },
    Site {
        // 2026-08-10 (D2): §16.46 item 1 flipped the shipped defaults, which FALSIFIED this
        // row's pinned text at its own site. That is a content change, not a line-number
        // re-pin, and it is pulled forward out of D4 because D2's own edit is what made the
        // old text false -- leaving it for D4 would mean shipping a red gate in between.
        // Every OTHER D4 row (README, DETECTOR_ORACLE.md, the spec prose, the code comments
        // elsewhere) is deliberately untouched here.
        path: "crates/pc-config/src/default_profile.toml",
        line: 20,
        text: "Annotation is the shipped default; `simple` is the opt-out",
    },
    Site {
        // 2026-08-10 (D2): §16.46 item 1 flipped the shipped defaults, which FALSIFIED this
        // row's pinned text at its own site. That is a content change, not a line-number
        // re-pin, and it is pulled forward out of D4 because D2's own edit is what made the
        // old text false -- leaving it for D4 would mean shipping a red gate in between.
        // Every OTHER D4 row (README, DETECTOR_ORACLE.md, the spec prose, the code comments
        // elsewhere) is deliberately untouched here.
        path: "crates/pc-config/src/profile.rs",
        line: 222,
        text: "as superseded by §16.46 items 1(a), 2 and 4",
    },
    Site {
        path: "crates/pc-detect/src/lib.rs",
        line: 86,
        text: "Supports the `MaskRefineMode::Annotation` path",
    },
    Site {
        path: "crates/pc-detect/src/detector.rs",
        line: 29,
        text: "because the stage selects the refinement path",
    },
    Site {
        // Re-pinned 2026-08-10 (D2): the three new §16.46 item 13(d) tests and the
        // item 13(a) comment corrections added two lines above this point in
        // `defaults.rs`. Re-derived by searching for the row's own text; the paired
        // ABSENT and PRESENT rows move together so the pairing stays meaningful.
        path: "crates/pc-config/tests/defaults.rs",
        line: 363,
        text: "config accepts annotation as an opt-in refinement mode",
    },
    Site {
        // Re-pinned 172→173 (2026-08-10, D4): `refine_simple`'s doc gained a sentence recording
        // §16.46 item 2's retirement of `DEVIATION(12)`, one line above this phrase. The phrase
        // itself is unchanged. Re-derived by content: exactly one hit, at 173.
        path: "crates/pc-detect/src/mask.rs",
        line: 173,
        text: "default-value divergence from",
    },
    Site {
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 1496,
        text: "The door is open: A4 ships `Annotation`",
    },
    Site {
        // Re-pin history: 3780→3805 (2026-08-09, §16.42 spec insertions) →3812
        // (2026-08-10, Orchestrator, mechanical — §16.45's two small marker
        // insertions above this point). Content unchanged, single occurrence verified.
        //   → 3822 (2026-08-10, Senior Rust Engineer, mechanical — the §16.46
        //     shipped-defaults ratification plus its ten supersession back-pointers,
        //     inserted above this point). Re-derived by content, not by adding a delta.
        // → 3832 (2026-08-16, §16.52's QUALIFIED back-pointer at §16.21 item 6 inserted
        //   above this point, 8 net lines; re-derived by content, single occurrence).
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 3890,
        text: "§16.39 later ratified and landed that opt-in path",
    },
    Site {
        // Re-pin history: 3792→3817 (2026-08-09, §16.42 spec insertions) →3824
        // (2026-08-10, Orchestrator, mechanical — §16.45's two small marker
        // insertions above this point). Content unchanged, single occurrence verified.
        //   → 3834 (2026-08-10, Senior Rust Engineer, mechanical — the §16.46
        //     shipped-defaults ratification plus its ten supersession back-pointers,
        //     inserted above this point). Re-derived by content, not by adding a delta.
        //   → 3844 (2026-08-16, §16.52's QUALIFIED back-pointer at §16.21 item 6 inserted
        //     above this point, 8 net lines; re-derived by content, single occurrence).
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 3902,
        text: "The 2026-07-29 plan recorded these as v1.5 scope",
    },
    Site {
        // Re-pin history: 3810→3835 (2026-08-09, §16.42 spec insertions) →3842
        // (2026-08-10, Orchestrator, mechanical — §16.45's two small marker
        // insertions above this point). Content unchanged, single occurrence verified.
        //   → 3852 (2026-08-10, Senior Rust Engineer, mechanical — the §16.46
        //     shipped-defaults ratification plus its ten supersession back-pointers,
        //     inserted above this point). Re-derived by content, not by adding a delta.
        //   → 3856 (2026-08-11, §16.50's back-pointer at §16.23 item 1 inserted above
        //     this point; re-derived by content, single occurrence confirmed).
        // → 3864 (2026-08-16, §16.52's QUALIFIED back-pointer at §16.21 item 6 inserted
        //   above this point, 8 net lines; re-derived by content, single occurrence).
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 3924,
        text: "Historical sequencing (2026-07-29)",
    },
    Site {
        // Re-pin history: 3829→3854 (2026-08-09, §16.42 spec insertions) →3861
        // (2026-08-10, Orchestrator, mechanical — §16.45's two small marker
        // insertions above this point). Content unchanged, single occurrence verified.
        //   → 3871 (2026-08-10, Senior Rust Engineer, mechanical — the §16.46
        //     shipped-defaults ratification plus its ten supersession back-pointers,
        //     inserted above this point). Re-derived by content, not by adding a delta.
        //   → 3875 (2026-08-11, §16.50's back-pointer at §16.23 item 1 inserted above
        //     this point; re-derived by content, single occurrence confirmed).
        // → 3883 (2026-08-16, §16.52's QUALIFIED back-pointer at §16.21 item 6 inserted
        //   above this point, 8 net lines; re-derived by content, single occurrence).
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 3943,
        text: "§16.39 subsequently landed the path",
    },
    Site {
        // Re-pin history: 3874→3899 (2026-08-09, §16.42 spec insertions) →3906
        // (2026-08-10, Orchestrator, mechanical — §16.45's two small marker
        // insertions above this point). Content unchanged, single occurrence verified.
        //   → 3916 (2026-08-10, Senior Rust Engineer, mechanical — the §16.46
        //     shipped-defaults ratification plus its ten supersession back-pointers,
        //     inserted above this point). Re-derived by content, not by adding a delta.
        //   → 3920 (2026-08-11, §16.50's back-pointer at §16.23 item 1 inserted above
        //     this point; re-derived by content, single occurrence confirmed).
        // → 3928 (2026-08-16, §16.52's QUALIFIED back-pointer at §16.21 item 6 inserted
        //   above this point, 8 net lines; re-derived by content, single occurrence).
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 3988,
        text: "historical final step; §16.39 subsequently landed it",
    },
    Site {
        // Re-pin history, each a DISTINCT event (not one claim restated — earlier
        // attributions are preserved here rather than overwritten, since a provenance
        // overwrite is the failure class CLAUDE.md step 1a exists to catch):
        //   7666 (mask-parity's standalone spec, pre-integration)
        //   → 8170, 8363, 8366, 8373 (2026-08-09, joint architect + rust-engineer
        //     ruling, unanimous — shifts during §16.42's own step-1a review cycle)
        //   → 8608 (2026-08-09, Orchestrator, mechanical — the §16.43 mode-bench
        //     ratification inserted directly above "## 16. Summary of what v1 is NOT")
        //   → 8638, 8667, 8803, 8815, 8823 (2026-08-09/10, Orchestrator,
        //     mechanical — §16.43's own step-1a review fix-up passes, then the §16.44
        //     Fable tie-break ratification (2026-08-10) and its own step-1a review
        //     fix-up passes, each inserted/edited directly above "## 16. Summary of
        //     what v1 is NOT", each adding more lines above this point)
        //   → 9027 (2026-08-10, Orchestrator, mechanical — the §16.45 alpha-composite
        //     ratification and its three supersession back-pointers, inserted directly
        //     above "## 16. Summary of what v1 is NOT")
        //   → 9106 (2026-08-10, Orchestrator, mechanical — §16.45's own step-1a
        //     fresh-reader review fix-up pass: one BLOCKING finding (a frozen test's
        //     name/message would have stated the superseded rule) plus several
        //     non-blocking content corrections, all applied above this point)
        //   → 9274 (2026-08-10, Senior Rust Engineer, mechanical — the §16.46
        //     shipped-defaults ratification plus its ten supersession back-pointers,
        //     inserted above this point)
        //   → 9276 (2026-08-10, same author — the step-1a fresh-reader pass's four
        //     blocking prose corrections to §16.46, two net lines above this point)
        //   → now 9278 (2026-08-10, same author — D1's independent review ruled an
        //     amendment into §16.46 item 8(e), two more lines above this point)
        // Every step above was re-derived by searching for this row's own text, never by
        // adding a delta. Content unchanged, single occurrence verified each time. Given how
        // many times this one site has moved, ALWAYS re-verify with `grep -n
        // "Upstream .refine_mask" docs/PIPELINE_SPEC_V1.md` before trusting this
        // number if this test ever fails again — do not just add/subtract a delta.
        //   → 9376 (2026-08-11, §16.47 GPU-2 ratification inserted above this point;
        //     re-derived by content, single occurrence confirmed).
        //   → 9387 (2026-08-11, same task, fresh-reader fix round added 11 net lines
        //     above this point; re-derived by content, single occurrence confirmed).
        //   → 9393 (2026-08-11, same task, second fresh-reader fix round added 6 more
        //     net lines above this point; re-derived by content, single occurrence
        //     confirmed).
        //   → 9420 (2026-08-11, Orchestrator, mechanical — the §16.48 GPU-3 ratification
        //     (real OCR CUDA divergence measurement, correcting §16.47 item 4's stale
        //     citation) inserted above this point; re-derived by content, single
        //     occurrence confirmed).
        //   → 9422 (2026-08-11, same task, two net lines added rewording §16.48 item 4's
        //     text to dodge a Layer-B prose-claim false positive rather than pin it;
        //     re-derived by content, single occurrence confirmed).
        //   → 9429 (2026-08-11, same task, the step-1a fresh-reader pass's four blocking
        //     findings (B1-B4: a widened citation claim, an overclaimed "mechanism
        //     unaffected", a false "no other assertion changes" claim, an undisclosed
        //     3-part message rewrite) plus five non-blocking corrections fixed, net lines
        //     added above this point; re-derived by content, single occurrence confirmed).
        //   → 9485 (2026-08-11, GPU-4 §16.49 ratification inserted above this point —
        //     the real, measured LaMa CUDA divergence measurement and the deletion of
        //     Stage/ensure_stage_supports entirely, plus five supersession back-pointers
        //     added at the §16.47/§16.48 sites it names; re-derived by content, single
        //     occurrence confirmed).
        //   → 9495 (2026-08-11, same task, the step-1a fresh-reader pass's one blocking
        //     finding (§16.47 item 6's own "Replacement sentence, for all four" quote left
        //     unmarked as superseded, and item 4's enumeration omitted DETECTOR_DEVICE_MECHANISM)
        //     plus six non-blocking corrections fixed, net lines added above this point;
        //     re-derived by content, single occurrence confirmed).
        //   → 9515 (2026-08-11, §16.50 inserted above this point -- the maintainer's direct
        //     decision to defer legacy INI import/Lab NLM/PSD/DBNet lines and close v1.5 on
        //     GPU-2/3/4 alone; re-derived by content, single occurrence confirmed).
        //   → 9517 (2026-08-11, same task -- the `## 16. Summary of what v1 is NOT` heading
        //     was accidentally deleted by the §16.50 edit and restored 2 lines further down;
        //     re-derived by content, single occurrence confirmed).
        //   → 9523 (2026-08-11, same task -- the step-1a fresh-reader pass's two blocking
        //     findings (B1: a truncated §16.23 quote read as narrowing the whole list rather
        //     than four clauses; B2: two more "still v1.5 scope" sites found unmarked) plus
        //     five non-blocking corrections fixed, net lines added above this point;
        //     re-derived by content, single occurrence confirmed).
        //   → 9543 (2026-08-16, §16.51's OCR beam-batching ratification added 20 lines
        //     before this site; re-derived by grep for the exact claim text, single
        //     occurrence confirmed, not incremented blindly).
        //   → 9584 (2026-08-16, §16.52's denormal-fix ratification, its two QUALIFIED
        //     back-pointers at §16.21 item 6 and §16.32 item 2(b), added 41 net lines
        //     before this site; re-derived by grep for the exact claim text, single
        //     occurrence confirmed, not incremented blindly).
        //   → 9902 (2026-08-17, §16.53's vacuous-cross-crate-tests ratification, plus
        //     its own step-1a fresh-reader corrections, added 312 net lines before this
        //     site; re-derived by grep for the exact claim text, single occurrence
        //     confirmed, not incremented blindly).
        //   → 10086 (2026-08-17, §16.54's staged-OCR‖LaMa-pipeline tie-break
        //     ratification, added 184 net lines before this site; re-derived by grep
        //     for the exact claim text, single occurrence confirmed, not incremented
        //     blindly).
        //   → 10117 (2026-08-17, same entry's own step-1a fresh-reader fixes, added 31
        //     further net lines before this site; re-derived by grep for the exact
        //     claim text, single occurrence confirmed, not incremented blindly).
        //   → 10133 (2026-11-26, §16.55's `denormal_guard` thread-inheritance ruling
        //     added 16 net lines before this site; re-derived by grep for the exact
        //     claim text, single occurrence confirmed, not incremented blindly).
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 10357,
        text: "Upstream `refine_mask`/`refine_undetected_mask`",
    },
    Site {
        // Re-pinned 103->173 (2026-08-10, README rewritten as end-user guide for the
        // v1.2.0 release; the v2 heading is unchanged content, just moved further down).
        //   → 188 (2026-08-10, D4, §16.46 item 15's README reframing around opting OUT:
        //     +15 net lines above this point).
        //   → 190 (2026-08-11, GPU-1 checklist correction: the README's v1.5 section
        //     falsely claimed "not started" while GPU-1/§16.36 had actually merged
        //     2026-08-05, verified against git — checking the box and adding the
        //     shipped-date note added one net line above this point). Re-derived by
        //     content: exactly one hit.
        //   → 328 (2026-08-11, v1.5 closure + README rewrite, §16.50: new Prerequisites,
        //     GPU acceleration, and FAQ sections inserted above this point; the v2 heading
        //     is unchanged content, just moved further down). Re-derived by content:
        //     exactly one hit.
        //   → 340 (2026-08-11, `panel-ocr inpaint` standalone subcommand (brief
        //     BRIEF_INPAINT_STANDALONE.md): README section documenting `clean`/`ocr`/
        //     `inpaint` usage gained the new command, +12 net lines above this point; the
        //     v2 heading is unchanged content, just moved further down). Re-derived by
        //     content: exactly one hit.
        //   → 345 (2026-08-11, fix round (brief BRIEF_INPAINT_STANDALONE_FIXES.md): M5/M6/
        //     L10 added six net lines to the `inpaint` paragraph above this point; re-derived
        //     by content, single occurrence confirmed).
        //   → 357 (2026-08-17, v1.6.0 release: added a "### v1.6 — done" roadmap section
        //     above this point, +12 net lines; re-derived by content, single occurrence
        //     confirmed).
        //   → 385 (2026-12-10, GPU (`-cuda`) release archives documented: Installing,
        //     Prerequisites, GPU acceleration and FAQ grew by +28 net lines above this point;
        //     the v2 heading is unchanged content. Re-derived by content: exactly one hit.)
        //   → 395 (2026-12-14, `ocr --format csv` `kind` column documented: Quick start gained
        //     +2 lines (router needed by csv) and the csv example +8 lines, +10 net lines above
        //     this point; the v2 heading is unchanged content. Re-derived by content: exactly
        //     one hit.)
        //   → 408 (2026-12-14, router required + startup model check documented: Quick start
        //     (+12, the offline note) and the FAQ's model-size answer (+1), +13 net lines above
        //     this point; the v2 heading is unchanged content. Re-derived by content: exactly one
        //     hit.)
        //   → 412 (2026-12-14, fix round 1: the offline note's skip-value rule (+1) and the
        //     detector-override sentence (+3), +4 net lines above this point. Re-derived by
        //     content: exactly one hit.)
        //   → 421 (2026-12-15, startup `[y/N]` prompt documented: Prerequisites (+0), Quick start
        //     (+2), the offline note (+0), the FAQ's model-size answer (+0) and a new FAQ
        //     "CI / unattended use" answer (+7 with its blank line), +9 net lines above this
        //     point; the v2 heading is unchanged content. Re-derived by content: exactly one
        //     hit.)
        //   → 426 (2026-12-15, prompt fix round 1: Quick start names the `CI` variable (+1) and
        //     the FAQ "CI / unattended use" answer explains it (+4), +5 net lines above this
        //     point. Re-derived by content: exactly one hit.)
        path: "README.md",
        line: 426,
        text: "### v2",
    },
    Site {
        // Added 2026-08-10 (D4): pairs with the ABSENT row at this same line, and is the only
        // row in this gate asserting anything about README's default-related PROSE.
        //   → 95 (2026-08-11, v1.5 closure + README rewrite, §16.50: a new Prerequisites
        //     section inserted above this point). Re-derived by content: exactly one hit.
        //   → 107 (2026-08-11, `panel-ocr inpaint` standalone subcommand (brief
        //     BRIEF_INPAINT_STANDALONE.md): the usage section gained the new command, +12 net
        //     lines above this point). Re-derived by content: exactly one hit.
        //   → 112 (2026-08-11, fix round (brief BRIEF_INPAINT_STANDALONE_FIXES.md): M5/M6/
        //     L10 added six net lines to the `inpaint` paragraph above this point; re-derived
        //     by content, single occurrence confirmed).
        //   → 124 (2026-12-10, GPU (`-cuda`) release archives documented: the Installing and
        //     Prerequisites sections grew by +12 net lines above this point. Re-derived by
        //     content: exactly one hit.)
        //   → 134 (2026-12-14, `ocr --format csv` `kind` column documented: +10 net lines above
        //     this point. Re-derived by content: exactly one hit.)
        //   → 146 (2026-12-14, router required + startup model check documented: Quick start
        //     gained the offline note, +12 net lines above this point. Re-derived by content:
        //     exactly one hit.)
        //   → 150 (2026-12-14, fix round 1: the offline note's skip-value rule (+1) and the
        //     detector-override sentence (+3), +4 net lines above this point. Re-derived by
        //     content: exactly one hit.)
        //   → 152 (2026-12-15, startup `[y/N]` prompt documented: Quick start's opening
        //     paragraph grew by +2 net lines above this point. Re-derived by content: exactly one
        //     hit.)
        //   → 153 (2026-12-15, prompt fix round 1: Quick start names the `CI` variable, +1 net
        //     line above this point. Re-derived by content: exactly one hit.)
        path: "README.md",
        line: 153,
        text: "### Opting out of the default refinement and inpainting",
    },
    Site {
        // 2026-08-10 (D4): TEXT CHANGED, not re-pinned. `Simple` is no longer the default
        // variant (§16.46 item 1(a)), so this row's grep transcript was corrected in place and
        // re-measured; the paired ABSENT row at this line pins the old wording's departure.
        path: "docs/DETECTOR_ORACLE.md",
        line: 52,
        text: "DEVIATION(12)` on the `Simple` variant in `crates/pc-config/src/profile.rs`",
    },
    Site {
        // Re-pin history (each event distinct, none overwritten):
        //   2779→2804 (2026-08-09, §16.42 spec insertions, task #22 ratification +
        //     its two back-pointers, +25 net lines above this point)
        //   →2811 (2026-08-10, Orchestrator, mechanical — §16.45's two small marker
        //     insertions at §16.10 item 3 and §16.11 item 9, above this point)
        // Content unchanged, single occurrence verified each time.
        //   → 2821 (2026-08-10, Senior Rust Engineer, mechanical — the §16.46
        //     shipped-defaults ratification plus its ten supersession back-pointers,
        //     inserted above this point). Re-derived by content, not by adding a delta.
        path: "docs/PIPELINE_SPEC_V1.md",
        line: 2874,
        text: "DEVIATION(12)` on the default `Simple` variant of `MaskRefineMode`",
    },
    Site {
        // 2026-08-10 (D2): §16.46 item 1 flipped the shipped defaults, which FALSIFIED this
        // row's pinned text at its own site. That is a content change, not a line-number
        // re-pin, and it is pulled forward out of D4 because D2's own edit is what made the
        // old text false -- leaving it for D4 would mean shipping a red gate in between.
        // Every OTHER D4 row (README, DETECTOR_ORACLE.md, the spec prose, the code comments
        // elsewhere) is deliberately untouched here.
        path: "crates/pc-config/src/profile.rs",
        line: 231,
        text: "`DEVIATION(12)` is RETIRED here (§16.46 item 2)",
    },
    Site {
        path: "crates/pc-detect/src/annotate_merge.rs",
        line: 21,
        text: "DEVIATION(12)` narrowing",
    },
    Site {
        path: "crates/pc-detect/src/annotate_refine.rs",
        line: 10,
        text: "DEVIATION(12)` narrowing",
    },
    Site {
        path: "crates/pc-detect/tests/a3_annotate_merge.rs",
        line: 67,
        text: "DEVIATION(12)` narrowing",
    },
];

fn line(site: Site) -> String {
    let path = paths::workspace_root().join(site.path);
    assert!(
        path.is_file(),
        "A4-d site path does not exist: {}",
        path.display()
    );
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .nth(site.line - 1)
        .unwrap_or("")
        .to_owned()
}

#[test]
fn a4d_claim_sites_match_the_ratified_cleanup() {
    assert_eq!(ABSENT.len(), EXPECTED_ABSENT);
    assert_eq!(PRESENT.len(), EXPECTED_PRESENT);
    for site in ABSENT {
        assert!(
            !line(*site).contains(site.text),
            "stale claim at {}:{}",
            site.path,
            site.line
        );
    }
    for site in PRESENT {
        assert!(
            line(*site).contains(site.text),
            "missing claim at {}:{}",
            site.path,
            site.line
        );
    }
}
