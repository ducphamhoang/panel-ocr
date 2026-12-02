# Mutation probes for the LO-4b tests (lo4b_latin_engine.rs, lo4b_latin_factory.rs,
# lo4b_latin_compose_model_error.rs, and lo4b_latin_engine_real.rs when the two model variables are
# set). Each mutant is ONE exact text substitution in the scratch reference
# (crates/pc-ocr/src/latin/engine.rs) or in the merged compose.rs; the harness asserts the
# substitution applied (cookbook rule 6a: a probe that silently no-ops reports success), runs the
# four test binaries with --no-fail-fast, records which tests failed, and restores the file byte for
# byte. A mutant that does not compile is reported as such and NOT counted as killed.
# Run: python -I -B mutate.py <repo copy>   (env: CARGO_TARGET_DIR, PATH with cargo,
#      PANEL_OCR_LATIN_DETECTOR / PANEL_OCR_LATIN_RECOGNIZER for the real-weights tests)
import os
import re
import subprocess
import sys

REPO = sys.argv[1]
ENGINE = "crates/pc-ocr/src/latin/engine.rs"
COMPOSE = "crates/pc-ocr/src/latin/compose.rs"

DET_RUN = """        let outputs = session
            .run(ort::inputs![LATIN_INPUT_NAME => tensor])
            .map_err(|e| {
                StageError::Inference(format!("Latin detector session run failed: {e}"))
            })?;"""
REC_RUN = """        let outputs = session
            .run(ort::inputs![LATIN_INPUT_NAME => tensor])
            .map_err(|e| {
                StageError::Inference(format!("Latin recogniser session run failed: {e}"))
            })?;"""
DET_CHECK = "if shape.to_vec() != [1, 1, h as i64, w as i64] || values.len() != w * h {"
DET_RETURN = "        Ok(values.to_vec())\n    }\n}\n\n/// The PP-OCRv5"
REC_RETURN = "Ok((values.to_vec(), shape[2] as usize))"
CLASS_CHECK = "if outputs[0].shape.len() != 3 || classes != Some(LATIN_NUM_CLASSES as i64) {"
BUILD = """            detector: LatinDetectorSession::from_path(detector)?,
            recognizer: LatinRecognizerSession::from_path(recognizer)?,"""
DEVICE = "if device != Device::Cpu {"
SANITISE = "values.iter().map(|v| if v.is_finite() { *v } else { 0.0 }).collect()"

# (name, file, old, new, expectation) -- expectation "red" or "green" (equivalent / not pinned)
MUTANTS = [
    ("input-name check removed", ENGINE, "if names(inputs) != [LATIN_INPUT_NAME] {", "if false {", "red"),
    ("output-name check removed", ENGINE, "if names(outputs) != [LATIN_OUTPUT_NAME] {", "if false {", "red"),
    ("class-dimension check removed", ENGINE, CLASS_CHECK, "if false {", "red"),
    ("class check accepts a symbolic (-1) class dimension", ENGINE, CLASS_CHECK,
     "if outputs[0].shape.len() != 3 || (classes != Some(LATIN_NUM_CLASSES as i64) && classes != Some(-1)) {", "red"),
    ("class check reads the first dimension", ENGINE, "let classes = outputs[0].shape.last().copied();",
     "let classes = outputs[0].shape.first().copied();", "red"),
    ("device check removed (cuda accepted, runs on CPU)", ENGINE, DEVICE, "if false {", "red"),
    ("every device refused", ENGINE, DEVICE, "if true {", "red"),
    ("detector input built as [1,3,W,H]", ENGINE, "[1_usize, 3, h, w]", "[1_usize, 3, w, h]", "red"),
    ("detector shape check removed (compose re-checks the map length)", ENGINE, DET_CHECK, "if false {", "green"),
    ("detector non-finite values sanitised to 0", ENGINE, DET_RETURN,
     "        Ok(" + SANITISE + ")\n    }\n}\n\n/// The PP-OCRv5", "red"),
    ("detector run error swallowed (blank map)", ENGINE, DET_RUN,
     "        let Ok(outputs) = session.run(ort::inputs![LATIN_INPUT_NAME => tensor]) else {\n            return Ok(vec![0.0; w * h]);\n        };", "red"),
    ("recogniser input built as [1,3,W,48]", ENGINE, "[1_usize, 3, REC_HEIGHT as usize, width as usize]",
     "[1_usize, 3, width as usize, REC_HEIGHT as usize]", "red"),
    ("recogniser classes read from the time dimension", ENGINE, REC_RETURN,
     "Ok((values.to_vec(), shape[1] as usize))", "red"),
    ("recogniser non-finite scores sanitised to 0", ENGINE, REC_RETURN,
     "Ok((" + SANITISE + ", shape[2] as usize))", "red"),
    ("recogniser run error swallowed (empty line)", ENGINE, REC_RUN,
     "        let Ok(outputs) = session.run(ort::inputs![LATIN_INPUT_NAME => tensor]) else {\n            return Ok((Vec::new(), LATIN_NUM_CLASSES));\n        };", "red"),
    ("CONTROL: recogniser run error reported as StageError::Model (compose relabels it)", ENGINE,
     'StageError::Inference(format!("Latin recogniser session run failed: {e}"))',
     'StageError::Model(format!("Latin recogniser session run failed: {e}"))', "green"),
    ("detector and recogniser files swapped", ENGINE, BUILD,
     BUILD.replace("from_path(detector)", "from_path(TMP)").replace("from_path(recognizer)", "from_path(detector)").replace("from_path(TMP)", "from_path(recognizer)"), "red"),
    ("crop read as grey", ENGINE, "&crop.to_rgb8(),", "&DynamicImage::ImageLuma8(crop.to_luma8()).to_rgb8(),", "red"),
    ("detector padding 8 instead of 16", ENGINE, "            &FROZEN_DB_PARAMS,\n",
     "            &super::params::DbParams { pad: 8, ..FROZEN_DB_PARAMS },\n", "red"),
    ("detector scale 1.0 instead of 2.0", ENGINE, "            &FROZEN_DB_PARAMS,\n",
     "            &super::params::DbParams { scale: 1.0, ..FROZEN_DB_PARAMS },\n", "red"),
    ("detector inputs() returns the outputs", ENGINE, "    pub fn inputs(&self) -> &[TensorMeta] {\n        &self.inputs\n    }",
     "    pub fn inputs(&self) -> &[TensorMeta] {\n        &self.outputs\n    }", "red"),
    ("factory refuses every known language", ENGINE, "Some(&self.engine)",
     "if _lang.is_none() { Some(&self.engine) } else { None }", "red"),
    ("compose passes non-Inference errors through", COMPOSE,
     'other => StageError::Inference(format!("{step}: {other}")),', "other => other,", "red"),
    ("compose drops the message of non-Inference errors", COMPOSE,
     'other => StageError::Inference(format!("{step}: {other}")),',
     "other => {\n            let _ = other;\n            StageError::Inference(step.to_string())\n        }", "red"),
    ("CONTROL: poison not recovered (unwrap); nothing panics inside the lock", ENGINE,
     ".unwrap_or_else(|poisoned| poisoned.into_inner())", ".unwrap()", "green"),
    ("CONTROL: engine-level file pre-flight removed (each session pre-flights its own file)", ENGINE,
     "        ensure_model_file(detector)?;\n        ensure_model_file(recognizer)?;\n", "", "green"),
    ("CONTROL: recogniser output-shape check removed (no toy returns another rank)", ENGINE,
     "if shape.len() != 3 || shape[0] != 1 || shape[2] < 1 {", "if false {", "green"),
    # added after the independent review (2026-12-02): findings N1, N2, N5
    ("class-dimension message no longer names the shape found (N1)", ENGINE,
     'has shape {:?}; its class dimension must be {LATIN_NUM_CLASSES}",\n                path.display(),\n                outputs[0].shape\n',
     'has the wrong class dimension; it must be {LATIN_NUM_CLASSES}",\n                path.display(),\n', "red"),
    ("device message says CPU only but drops the `device = \"cpu\"` remedy (N2)", ENGINE,
     r': set `device = \"cpu\"` under `[general]`', "", "red"),
    ("UNTESTED (N5, README): construction rank-3 condition dropped from the class check", ENGINE, CLASS_CHECK,
     "if classes != Some(LATIN_NUM_CLASSES as i64) {", "green"),
]
# two-substitution mutants: (name, [(file, old, new), ...], expectation)
PAIRS = [
    ("detector shape check removed AND map silently resized to W*H", [
        (ENGINE, DET_CHECK, "if false {"),
        (ENGINE, DET_RETURN, "        let mut v = values.to_vec(); v.resize(w * h, 0.0); Ok(v)\n    }\n}\n\n/// The PP-OCRv5"),
    ], "red"),
    # N3: an H/W-transposed detector input shape that also escapes the wrapper's shape check; the toy
    # graph is a per-position channel mean, so only the real-weights tests can see it
    ("detector input built as [1,3,W,H] AND detector shape check removed (N3)", [
        (ENGINE, "[1_usize, 3, h, w]", "[1_usize, 3, w, h]"),
        (ENGINE, DET_CHECK, "if false {"),
    ], "red"),
]

TESTS = ["lo4b_latin_engine", "lo4b_latin_factory", "lo4b_latin_compose_model_error", "lo4b_latin_engine_real"]


def run_tests():
    cmd = ["cargo", "test", "-p", "pc-ocr", "--features", "onnx", "--no-fail-fast"]
    for t in TESTS:
        cmd += ["--test", t]
    cmd += ["--", "--include-ignored"]
    p = subprocess.run(cmd, cwd=REPO, capture_output=True, text=True)
    out = p.stdout + p.stderr
    if re.search(r"^error(\[E\d+\])?:", out, re.M) and "test result" not in out:
        return None, out
    failed = sorted(set(re.findall(r"^test (\S+) \.\.\. FAILED", out, re.M)))
    passed = len(re.findall(r"^test (\S+) \.\.\. ok", out, re.M))
    return (failed, passed), out


def apply(subs):
    saved = {}
    for f, old, new in subs:
        path = os.path.join(REPO, f)
        if path not in saved:
            saved[path] = open(path, encoding="utf8").read()
        text = open(path, encoding="utf8").read()
        n = text.count(old)
        if n < 1:
            for p, t in saved.items():
                open(p, "w", encoding="utf8").write(t)
            raise SystemExit(f"substitution did not apply in {f}: {old[:60]!r}")
        text = text.replace(old, new, 1)
        assert text != saved[path] or len(subs) > 1, "no change"
        open(path, "w", encoding="utf8").write(text)
    return saved


def main():
    base, out = run_tests()
    assert base is not None and base[0] == [], ("baseline must be green", base, out[-2000:])
    print(f"baseline: {base[1]} passed, 0 failed")
    rows = []
    for name, f, old, new, want in MUTANTS:
        rows.append((name, [(f, old, new)], want))
    for name, subs, want in PAIRS:
        rows.append((name, subs, want))
    killed = real = 0
    for name, subs, want in rows:
        saved = apply(subs)
        try:
            res, out = run_tests()
        finally:
            for p, t in saved.items():
                open(p, "w", encoding="utf8").write(t)
        if res is None:
            print(f"[DID NOT COMPILE] {name}\n{out[-1500:]}")
            continue
        failed, passed = res
        verdict = "RED" if failed else "green"
        if want == "red":
            real += 1
            killed += bool(failed)
        flag = "" if (verdict == "RED") == (want == "red") else "   <-- UNEXPECTED"
        print(f"[{verdict}] {name} (expected {want}){flag}: {len(failed)} failed, {passed} passed")
        for t in failed:
            print(f"    {t}")
    print(f"SUMMARY: {killed} of {real} real mutants red; {len(rows) - real} controls/equivalents")


if __name__ == "__main__":
    main()
