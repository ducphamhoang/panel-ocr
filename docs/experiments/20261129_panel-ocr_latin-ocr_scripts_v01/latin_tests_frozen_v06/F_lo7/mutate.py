# Mutation probes for the LO-7 tests (d1_resolve.rs replacement, lo5_latin_registry.rs,
# lo7_latin_registry_cli.rs, lo7_latin_registry_cli_real.rs with the two model variables set) and
# the frozen LO-6 files that must stay green (lo6_latin_dispatch.rs, lo6_latin_cli.rs).
# Each mutant is one or more exact text substitutions in the scratch reference
# (crates/pc-models/src/lib.rs, crates/pc-cli/src/{models,ocr,lib,args}.rs), or the creation of a
# new file (old is None; N1 only); the harness asserts every substitution applies exactly once
# and every created file did not exist before (cookbook rule 6a: a probe that silently no-ops
# reports success), runs the test binaries of BOTH tiers with --no-fail-fast, records which tests failed,
# and restores the files byte for byte (checked by sha256 against the pre-run state; created files
# are deleted and checked gone). A mutant
# that does not compile is reported as such and NOT counted as killed.
# The network test (lo7_latin_download_real.rs) is not run here (the Orchestrator runs it once).
# Run: python3 -I -B mutate.py <repo copy> [only-name-substring]
#      (env: CARGO_TARGET_DIR, PATH with cargo, PANEL_OCR_LATIN_DETECTOR / _RECOGNIZER)
import hashlib
import os
import re
import subprocess
import sys

REPO = sys.argv[1]
ONLY = sys.argv[2] if len(sys.argv) > 2 else None
MODELS_LIB = "crates/pc-models/src/lib.rs"
CLI_MODELS = "crates/pc-cli/src/models.rs"
CLI_OCR = "crates/pc-cli/src/ocr.rs"
CLI_LIB = "crates/pc-cli/src/lib.rs"
CLI_ARGS = "crates/pc-cli/src/args.rs"
CLI_OCR_SEAM = "crates/pc-cli/src/ocr/latin_seam.rs"  # created by N1 only
FILES = [MODELS_LIB, CLI_MODELS, CLI_OCR, CLI_LIB, CLI_ARGS]

DET_SHA = "803077781e618a57491d288d7c19454aeb2025b04f4f51dfa78a8811d6b33512"
REC_SHA = "81296a50560c324fc698ec3885551124fbaada5bff2f967b4a0993b01a163c5c"
COMMIT = "82e9c99be7284ba7842613f96f5dce9ea411b561"
REFERENCE_CONSTANTS = '''pub const LATIN_DETECTOR_MODEL: LatinModelFile = LatinModelFile {
    file_name: pc_models::LATIN_OCR_DETECTOR.file_name,
    sha256: pc_models::LATIN_OCR_DETECTOR.sha256,
};'''
REFERENCE_INSTALL_LOOP = '''for spec in pc_models::selected(include_optional) {
                let path = pc_models::ensure_available('''
NEW_MISSING = '''            return Err(StageError::Model(format!(
                "Latin OCR model file missing: {}; run `{command}`",
                missing.join(", ")
            )));'''


def missing_with(sentence):
    return f'''            return Err(StageError::Model(format!(
                "Latin OCR model file missing: {{}}; run `{{command}}`. {sentence}",
                missing.join(", ")
            )));'''


# (name, [(file, old, new)], expectation)
MUTANTS = [
    ("M1 detector entry Required", [(MODELS_LIB,
        f'sha256: "{DET_SHA}",\n    requirement: Requirement::Optional,',
        f'sha256: "{DET_SHA}",\n    requirement: Requirement::Required,')], "red"),
    ("M2 recogniser dropped from ALL", [(MODELS_LIB,
        "    &LATIN_OCR_RECOGNIZER,\n];", "];")], "red"),
    ("M3 partition swap: detector Required, LaMa Optional", [
        (MODELS_LIB, f'sha256: "{DET_SHA}",\n    requirement: Requirement::Optional,',
         f'sha256: "{DET_SHA}",\n    requirement: Requirement::Required,'),
        (MODELS_LIB, 'sha256: "50a1abae0d73bd46d08eae36c8590cd59ad09029494c9698702b050ef00b0100",\n    requirement: Requirement::Required,',
         'sha256: "50a1abae0d73bd46d08eae36c8590cd59ad09029494c9698702b050ef00b0100",\n    requirement: Requirement::Optional,')], "red"),
    ("M4 is_selected ignores the requirement", [(MODELS_LIB,
        "    include_optional || spec.requirement == Requirement::Required\n",
        "    let _ = (spec, include_optional);\n    true\n")], "red"),
    ("M5 detector URL on a branch, not the commit", [(MODELS_LIB,
        f"/resolve/{COMMIT}/PP-OCRv3_mobile_det.onnx", "/resolve/main/PP-OCRv3_mobile_det.onnx")], "red"),
    ("M6 recogniser digest typo (last hex digit)", [(MODELS_LIB,
        f'"{REC_SHA}"', f'"{REC_SHA[:-1]}d"')], "red"),
    ("M7 registry file names swapped between the two entries", [
        (MODELS_LIB, '    file_name: "PP-OCRv3_mobile_det.onnx",', '    file_name: "@@TMP@@",'),
        (MODELS_LIB, '    file_name: "latin_PP-OCRv5_mobile_rec.onnx",', '    file_name: "PP-OCRv3_mobile_det.onnx",'),
        (MODELS_LIB, '    file_name: "@@TMP@@",', '    file_name: "latin_PP-OCRv5_mobile_rec.onnx",')], "red"),
    ("M8 recogniser registry name typo", [(MODELS_LIB,
        'name: "latin-ocr-recognizer",', 'name: "latin-ocr-recogniser",')], "red"),
    ("M9 expected_size detector off by one", [(CLI_MODELS,
        '"PP-OCRv3_mobile_det.onnx" => Some(2_467_348),', '"PP-OCRv3_mobile_det.onnx" => Some(2_467_347),')], "red"),
    ("M10 expected_size recogniser arm removed", [(CLI_MODELS,
        '        "latin_PP-OCRv5_mobile_rec.onnx" => Some(8_069_654),\n', "")], "red"),
    ("M11 expected_size counts swapped", [
        (CLI_MODELS, '"PP-OCRv3_mobile_det.onnx" => Some(2_467_348),', '"PP-OCRv3_mobile_det.onnx" => Some(8_069_654),'),
        (CLI_MODELS, '"latin_PP-OCRv5_mobile_rec.onnx" => Some(8_069_654),', '"latin_PP-OCRv5_mobile_rec.onnx" => Some(2_467_348),')], "red"),
    ("M12 ocr.rs detector constant keeps the interim literals", [(CLI_OCR,
        "    file_name: pc_models::LATIN_OCR_DETECTOR.file_name,\n    sha256: pc_models::LATIN_OCR_DETECTOR.sha256,",
        f'    file_name: "PP-OCRv3_mobile_det.onnx",\n    sha256: "{DET_SHA}",')], "red"),
    ("M13 interim sentence of the missing-file message kept", [(CLI_OCR, NEW_MISSING,
        missing_with("The Latin models are not in the download registry yet, so that command does not fetch them: place them by hand"))], "red"),
    ("M14 models path iterates the default selection, not ALL", [(CLI_LIB,
        "            for spec in pc_models::ALL {", "            for spec in pc_models::selected(false) {")], "red"),
    ("M15 models verify reports every entry regardless of the flag", [(CLI_LIB,
        "            let mut all_ok = true;\n            for spec in pc_models::selected(include_optional) {",
        "            let mut all_ok = true;\n            let _ = include_optional;\n            for spec in pc_models::selected(true) {")], "red"),
    ("M16 download announces the inverted skip set", [(CLI_LIB,
        "for spec in pc_models::skipped(include_optional) {", "for spec in pc_models::skipped(!include_optional) {")], "red"),
    ("M17 download skips silently", [(CLI_LIB,
        '                println!("{}", models::skipped_optional_notice(spec));', "                let _ = spec;")], "red"),
    ("M18 models verify without expected_size", [(CLI_LIB,
        "pc_models::verify(spec, &models_dir, models::expected_size(spec));",
        "pc_models::verify(spec, &models_dir, None);")], "red"),
    ("M19 pc-cli detector constant reads the recogniser entry", [(CLI_OCR,
        "    file_name: pc_models::LATIN_OCR_DETECTOR.file_name,\n    sha256: pc_models::LATIN_OCR_DETECTOR.sha256,",
        "    file_name: pc_models::LATIN_OCR_RECOGNIZER.file_name,\n    sha256: pc_models::LATIN_OCR_RECOGNIZER.sha256,")], "red"),
    ("M20 recogniser URL serves the detector file", [(MODELS_LIB,
        f"{COMMIT}/latin_PP-OCRv5_mobile_rec.onnx\",", f"{COMMIT}/PP-OCRv3_mobile_det.onnx\",")], "red"),
    ("M21 detector URL names another repository", [(MODELS_LIB,
        f"ducphamhoang/panel-ocr-latin-ocr-onnx/resolve/{COMMIT}/PP-OCRv3",
        f"ducphamhoang/panel-ocr-latin-ocr/resolve/{COMMIT}/PP-OCRv3")], "red"),
    ("M22 recogniser digest in pc-cli copied as a literal (models.rs comment)", [(CLI_MODELS,
        "// spec §16.57 item 10: measured on the two Latin OCR files;",
        f"// spec §16.57 item 10 ({REC_SHA}): measured on the two Latin OCR files;")], "red"),
    ("M23 verify --help keeps the stale 'no row today' sentence", [(CLI_ARGS,
        "        /// superseded by §16.38 item 19.\n        #[arg(long)]",
        "        /// superseded by §16.38 item 19. No model is currently optional, so this adds no row today.\n        #[arg(long)]")], "red"),
    ("N1 the seam moved into a new submodule src/ocr/latin_seam.rs, names and digests as literals", [
        (CLI_OCR, REFERENCE_CONSTANTS,
         "mod latin_seam;\npub const LATIN_DETECTOR_MODEL: LatinModelFile = latin_seam::DETECTOR;"),
        (CLI_OCR, '''pub const LATIN_RECOGNIZER_MODEL: LatinModelFile = LatinModelFile {
    file_name: pc_models::LATIN_OCR_RECOGNIZER.file_name,
    sha256: pc_models::LATIN_OCR_RECOGNIZER.sha256,
};''', "pub const LATIN_RECOGNIZER_MODEL: LatinModelFile = latin_seam::RECOGNIZER;"),
        (CLI_OCR_SEAM, None, f'''use super::LatinModelFile;

pub(super) const DETECTOR: LatinModelFile = LatinModelFile {{
    file_name: "PP-OCRv3_mobile_det.onnx",
    sha256: "{DET_SHA}",
}};
pub(super) const RECOGNIZER: LatinModelFile = LatinModelFile {{
    file_name: "latin_PP-OCRv5_mobile_rec.onnx",
    sha256: "{REC_SHA}",
}};
''')], "red"),
    ("E1 Latin entries listed before LaMa in ALL", [(MODELS_LIB,
        "    &LAMA_MANGA_INPAINTER,\n    &LATIN_OCR_DETECTOR,\n    &LATIN_OCR_RECOGNIZER,\n];",
        "    &LATIN_OCR_DETECTOR,\n    &LATIN_OCR_RECOGNIZER,\n    &LAMA_MANGA_INPAINTER,\n];")],
     "green: EQUIVALENT -- no requirement orders ALL; every assertion is a set, a sorted list or a contains"),
    ("E2 missing-file message reworded, same facts", [(CLI_OCR, NEW_MISSING,
        '''            return Err(StageError::Model(format!(
                "the Latin OCR engine needs {} (not found); fetch it with `{command}`",
                missing.join(", ")
            )));''')],
     "green: EQUIVALENT -- the tests pin the paths and the command, not the wording"),
    ("P1 PROBE interim sentence reworded to avoid the three phrases", [(CLI_OCR, NEW_MISSING,
        missing_with("That command cannot download them yet; copy them there manually"))],
     "green: KNOWN SURVIVOR -- the stale-sentence test is a phrase list (PLAN section 7, limit L3)"),
    ("N2 PROBE download --include-optional installs selected(false)", [(CLI_LIB, REFERENCE_INSTALL_LOOP,
        REFERENCE_INSTALL_LOOP.replace("selected(include_optional)", "selected(false)"))],
     "green: KNOWN SURVIVOR -- no hermetic test observes the install loop's set (PLAN L1, D7)"),
    ("N9 PROBE plain download installs ALL", [(CLI_LIB, REFERENCE_INSTALL_LOOP,
        REFERENCE_INSTALL_LOOP.replace("pc_models::selected(include_optional)", "pc_models::ALL.iter().copied()"))],
     "green: KNOWN SURVIVOR -- no hermetic test observes the install loop's set (PLAN L1, D7)"),
    ("N3 PROBE the seam's literals split with concat!", [(CLI_OCR, REFERENCE_CONSTANTS,
        f'''pub const LATIN_DETECTOR_MODEL: LatinModelFile = LatinModelFile {{
    file_name: concat!("PP-OCRv3_mobile_det", ".onnx"),
    sha256: concat!("{DET_SHA[:32]}", "{DET_SHA[32:]}"),
}};''')],
     "green: KNOWN SURVIVOR -- the source pin is a pin on literal text (PLAN L7)"),
    ("N10 PROBE a failing Optional row is left out of verify's exit code", [(CLI_LIB,
        "                if verification.status.is_failure() {",
        "                if verification.status.is_failure()\n                    && spec.requirement == pc_models::Requirement::Required\n                {")],
     "green: KNOWN SURVIVOR -- the required models' absence forces exit 1 in every hermetic verify test (PLAN L8)"),
]


def run(cmd, env=None):
    p = subprocess.run(cmd, cwd=REPO, capture_output=True, text=True, env=env)
    return p.returncode, p.stdout + p.stderr


def test_runs():
    """(label, cargo args) for every test binary of both tiers."""
    real = os.environ.get("PANEL_OCR_LATIN_DETECTOR") and os.environ.get("PANEL_OCR_LATIN_RECOGNIZER")
    runs = [
        ("default", ["cargo", "test", "-p", "pc-models", "--test", "d1_resolve", "--test",
                     "lo5_latin_registry", "--no-fail-fast"]),
        ("default", ["cargo", "test", "-p", "pc-cli", "--test", "lo7_latin_registry_cli", "--test",
                     "lo6_latin_dispatch", "--test", "lo6_latin_cli", "--no-fail-fast"]),
        ("onnx", ["cargo", "test", "-p", "pc-cli", "--features", "onnx", "--test",
                  "lo7_latin_registry_cli", "--test", "lo6_latin_dispatch", "--test", "lo6_latin_cli",
                  "--no-fail-fast"]),
    ]
    if real:
        runs.append(("default", ["cargo", "test", "-p", "pc-cli", "--test",
                                 "lo7_latin_registry_cli_real", "--no-fail-fast", "--",
                                 "--include-ignored"]))
    return runs


def run_all():
    failed, ran, compile_error = [], 0, False
    for label, cmd in test_runs():
        code, out = run(cmd)
        if re.search(r"^error(\[E\d+\])?: ", out, re.M) and "test result" not in out:
            compile_error = True
            failed.append(f"{label}:COMPILE ERROR")
            continue
        for m in re.finditer(r"^test result: \w+\. (\d+) passed; (\d+) failed", out, re.M):
            ran += int(m.group(1)) + int(m.group(2))
        failed += [f"{label}:{m.group(1)}" for m in re.finditer(r"^test (\S+) \.\.\. FAILED", out, re.M)]
    return failed, ran, compile_error


def sha(path):
    return hashlib.sha256(open(f"{REPO}/{path}", "rb").read()).hexdigest()


def main():
    originals = {f: open(f"{REPO}/{f}").read() for f in FILES}
    digests = {f: sha(f) for f in FILES}
    failed, ran, ce = run_all()
    print(f"BASELINE (unmutated reference): ran={ran} failed={failed} compile_error={ce}", flush=True)
    assert not failed, "the reference must be green before mutating"
    for name, subs, expect in MUTANTS:
        if ONLY and ONLY not in name:
            continue
        created = []
        try:
            for path, old, new in subs:
                if old is None:
                    assert not os.path.exists(f"{REPO}/{path}"), f"{name}: {path} already exists"
                    os.makedirs(os.path.dirname(f"{REPO}/{path}"), exist_ok=True)
                    created.append(path)
                    open(f"{REPO}/{path}", "w").write(new)
                    continue
                text = open(f"{REPO}/{path}").read()
                n = text.count(old)
                assert n == 1, f"{name}: substitution applies {n} times in {path}: {old[:60]!r}"
                open(f"{REPO}/{path}", "w").write(text.replace(old, new))
            failed, ran, ce = run_all()
        finally:
            for f, text in originals.items():
                open(f"{REPO}/{f}", "w").write(text)
            for path in created:
                os.remove(f"{REPO}/{path}")
                directory = os.path.dirname(f"{REPO}/{path}")
                if not os.listdir(directory):
                    os.rmdir(directory)
            assert all(sha(f) == digests[f] for f in FILES), "restore failed"
            assert not any(os.path.exists(f"{REPO}/{p}") for p in created), "created file left behind"
        is_red = bool(failed) and not ce
        verdict = "RED" if is_red else ("COMPILE ERROR" if ce else "GREEN")
        ok = (expect == "red" and is_red) or (expect.startswith("green") and not failed)
        print(f"[{'as expected' if ok else 'UNEXPECTED'}] {verdict}: {name} (expected {expect}; ran={ran})", flush=True)
        for t in failed:
            print(f"      {t}", flush=True)


main()
