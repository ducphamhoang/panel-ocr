# Mutation probes for the LO-6 tests (lo6_latin_dispatch.rs, lo6_latin_cli.rs, and
# lo6_latin_cli_real.rs when the two model variables are set). Each mutant is one or more exact
# text substitutions in the scratch reference (crates/pc-cli/src/ocr.rs, crates/pc-cli/src/lib.rs);
# the harness asserts every substitution applied exactly once (cookbook rule 6a: a probe that
# silently no-ops reports success), runs the test binaries of BOTH tiers with --no-fail-fast
# (default tier: dispatch + cli; onnx tier: dispatch + cli + real with --include-ignored when the
# variables are set), records which tests failed, and restores the files byte for byte. A mutant
# that does not compile is reported as such and NOT counted as killed.
# Run: python3 -I -B mutate.py <repo copy> [only-name-substring]
#      (env: CARGO_TARGET_DIR, PATH with cargo, PANEL_OCR_LATIN_DETECTOR / _RECOGNIZER)
import os
import re
import subprocess
import sys

REPO = sys.argv[1]
ONLY = sys.argv[2] if len(sys.argv) > 2 else None
OCR = "crates/pc-cli/src/ocr.rs"
LIB = "crates/pc-cli/src/lib.rs"

DEVICE = """    if device != Device::Cpu {
        return Err(StageError::Model(LATIN_CUDA_REFUSAL.to_string()));
    }
"""
MISSING_FILTER = ".filter(|path| !path.is_file())"
MISMATCH_IF = """        if !mismatches.is_empty() {"""
ENGINE = """        let engine = pc_ocr::latin::engine::LatinOcrEngine::from_paths_for_device(
            &paths[0], &paths[1], device,
        )?;"""
CLEAN_CHECK = "    ocr::check_clean_ocr_engine(&profile).map_err(|message| anyhow!(message))?;\n"
# The review's mutant C: the manga arm re-implemented inline, resolving both manga files WITHOUT
# the sha256 check `resolve_managed_model` performs. Its refusal messages are identical to the real
# path's, so only the source pin of the dispatch can tell it apart.
MANGA_NOHASH = """OcrEngine::MangaOcr => {
            #[cfg(not(feature = "onnx"))]
            { build_factory_for_device(cache_root, device) }
            #[cfg(feature = "onnx")]
            {
                let policy = pc_core::device::resolve(device, pc_core::device::DeviceSupport::compiled())
                    .map_err(|refusal| StageError::Model(refusal.message()))?;
                let _ = &policy;
                let models_dir = crate::paths::models_dir(cache_root);
                let mut ps = Vec::new();
                for spec in [&pc_models::MANGA_OCR_ENCODER, &pc_models::MANGA_OCR_DECODER] {
                    match pc_models::resolve(spec, &models_dir, None)? {
                        pc_models::Resolution::Missing(path) => return Err(StageError::Model(format!(
                            "managed model is missing at `{}`; run `{}`", path.display(),
                            crate::models::models_download_command(Some(cache_root))))),
                        pc_models::Resolution::Cached(p) => ps.push(p),
                        pc_models::Resolution::Override(p) => ps.push(p),
                    }
                }
                let engine = pc_ocr::manga::MangaOcrEngine::from_paths_for_device(&ps[0], &ps[1], device)?;
                Ok(Box::new(pc_ocr::manga::MangaOcrFactory::new(engine)))
            }
        }"""

# (name, [(file, old, new)], expectation "red" or "green" with the reason)
MUTANTS = [
    ("run_ocr keeps the manga-only factory", [(LIB,
        "ocr::build_factory_for_engine(&cache_root, device, profile.preprocessor.ocr_engine)?;",
        "ocr::build_factory_for_device(&cache_root, device)?;")], "red"),
    ("run_clean keeps the manga-only factory (behind the D6 refusal)", [(LIB,
        """        Some(ocr::build_factory_for_engine(
            &cache_root,
            device,
            profile.preprocessor.ocr_engine,
        )?)""", "        Some(ocr::build_factory_for_device(&cache_root, device)?)")],
     "green: EQUIVALENT under D6 -- with the refusal in place `clean` never reaches the factory with Latin selected"),
    ("clean refusal call removed", [(LIB, CLEAN_CHECK, "")], "red"),
    ("clean refusal ignores ocr_enabled", [(OCR,
        "if profile.preprocessor.ocr_enabled && profile.preprocessor.ocr_engine == OcrEngine::Latin {",
        "if profile.preprocessor.ocr_engine == OcrEngine::Latin {")], "red"),
    ("clean refusal message without the ocr_enabled remedy", [(OCR,
        "set `ocr_engine = \\\"manga_ocr\\\"` or `ocr_enabled = false` \\\n(the `ocr`",
        "set `ocr_engine = \\\"manga_ocr\\\"` \\\n(the `ocr`")], "red"),
    ("dispatch arms swapped", [(OCR,
        "        OcrEngine::MangaOcr => build_factory_for_device(cache_root, device),\n        OcrEngine::Latin => build_latin_factory(",
        "        OcrEngine::Latin => build_factory_for_device(cache_root, device),\n        OcrEngine::MangaOcr => build_latin_factory(")], "red"),
    ("Latin selection builds the manga factory", [(OCR,
        "        OcrEngine::Latin => build_latin_factory(",
        "        OcrEngine::Latin => return build_factory_for_device(cache_root, device),\n        #[allow(unreachable_patterns)]\n        _ => build_latin_factory(")], "red"),
    ("Latin device check removed (cuda falls through to the CPU path)", [(OCR, DEVICE, "")], "red"),
    ("Latin device check moved after the digest check", [(OCR, DEVICE, ""), (OCR, ENGINE,
        "        if device != Device::Cpu {\n            return Err(StageError::Model(LATIN_CUDA_REFUSAL.to_string()));\n        }\n" + ENGINE)], "red"),
    ("Latin branch resolves the device generically first (NotCompiledIn refusal)", [(OCR, DEVICE,
        "    pc_core::device::resolve(device, pc_core::device::DeviceSupport::compiled())\n        .map_err(|refusal| StageError::Model(refusal.message()))?;\n")], "red"),
    ("cuda refusal does not name the Latin engine", [(OCR,
        "pub const LATIN_CUDA_REFUSAL: &str =\n    \"the Latin OCR engine",
        "pub const LATIN_CUDA_REFUSAL: &str =\n    \"the OCR engine")], "red"),
    ("cuda refusal without the device = cpu remedy", [(OCR,
        "Set `device = \\\"cpu\\\"` under `[general]` in the profile, or",
        "Change the device in the profile, or")], "red"),
    ("only the first missing file is reported", [(OCR, MISSING_FILTER, MISSING_FILTER + "\n            .take(1)")], "red"),
    ("presence check covers only the detector", [(OCR, MISSING_FILTER,
        ".take(1)\n            " + MISSING_FILTER)], "red"),
    ("missing message names the plain models download", [(OCR,
        "let command = crate::models::models_download_optional_command(Some(cache_root));",
        "let command = crate::models::models_download_command(Some(cache_root));")], "red"),
    ("presence check removed (digest of a missing file -> Io error)", [(OCR,
        "        if !missing.is_empty() {\n            return Err(",
        "        if false && !missing.is_empty() {\n            return Err(")], "red"),
    ("models directory created before the checks", [(OCR,
        "        let files = [detector, recognizer];",
        "        let _ = std::fs::create_dir_all(&models_dir);\n        let files = [detector, recognizer];")], "red"),
    ("digest check removed", [(OCR, MISMATCH_IF, "        if false && !mismatches.is_empty() {")], "red"),
    ("digest check stops at the first mismatch", [(OCR,
        "                    path.display()\n                )),\n                Err(error) => return Err(error.into()),",
        "                    path.display()\n                )),\n                Err(error) => return Err(error.into()),\n            }\n            if !mismatches.is_empty() {\n                break;")], "red"),
    ("mismatch message without the actual digest", [(OCR,
        "\"`{}`: expected {expected}, actual {actual}\",",
        "\"`{}`: expected {expected}\",")], "red"),
    ("digest constants swapped", [(OCR,
        "    file_name: \"PP-OCRv3_mobile_det.onnx\",\n    sha256: \"803077781e618a57491d288d7c19454aeb2025b04f4f51dfa78a8811d6b33512\",",
        "    file_name: \"PP-OCRv3_mobile_det.onnx\",\n    sha256: \"81296a50560c324fc698ec3885551124fbaada5bff2f967b4a0993b01a163c5c\","),
     (OCR,
        "    file_name: \"latin_PP-OCRv5_mobile_rec.onnx\",\n    sha256: \"81296a50560c324fc698ec3885551124fbaada5bff2f967b4a0993b01a163c5c\",",
        "    file_name: \"latin_PP-OCRv5_mobile_rec.onnx\",\n    sha256: \"803077781e618a57491d288d7c19454aeb2025b04f4f51dfa78a8811d6b33512\",")], "red"),
    ("detector file name typo (lower case)", [(OCR,
        "    file_name: \"PP-OCRv3_mobile_det.onnx\",", "    file_name: \"pp-ocrv3_mobile_det.onnx\",")], "red"),
    ("detector and recogniser paths swapped into the engine", [(OCR,
        "            &paths[0], &paths[1], device,", "            &paths[1], &paths[0], device,")], "red"),
    ("engine construction error relabelled as Inference", [(OCR, ENGINE,
        """        let engine = pc_ocr::latin::engine::LatinOcrEngine::from_paths_for_device(
            &paths[0], &paths[1], device,
        )
        .map_err(|e| StageError::Inference(e.to_string()))?;""")], "red"),
    ("DEVIATION(33) marker removed", [(OCR,
        "// DEVIATION(33) (§14 item 33; §16.57): the engine dispatch.",
        "// (§14 item 33; §16.57): the engine dispatch.")], "red"),
    ("no-onnx Latin message replaced by manga's", [(OCR,
        "        Err(StageError::Model(LATIN_ONNX_UNAVAILABLE.to_string()))",
        "        Err(StageError::Model(ONNX_UNAVAILABLE.to_string()))")], "red"),
    # The independent review's mutants A-D (all four survived the first draft; same substitutions,
    # D re-applied verbatim, C taken from the reviewer's harness).
    ("A mismatch labels expected/actual swapped", [(OCR,
        "\"`{}`: expected {expected}, actual {actual}\"",
        "\"`{}`: expected {actual}, actual {expected}\"")], "red"),
    ("B Latin remedy drops --cache-dir (None)", [(OCR,
        "models_download_optional_command(Some(cache_root))",
        "models_download_optional_command(None)")], "red"),
    ("C manga arm re-implemented without the sha256 verification", [(OCR,
        "OcrEngine::MangaOcr => build_factory_for_device(cache_root, device),", MANGA_NOHASH)], "red"),
    ("D actual digest omitted for the recogniser only", [(OCR,
        "\"`{}`: expected {expected}, actual {actual}\",\n                    path.display()\n                )",
        "\"`{}`: expected {expected}{}\",\n                    path.display(), if file.file_name == detector.file_name "
        "{ format!(\", actual {actual}\") } else { String::new() }\n                )")], "red"),
    # PROBES, not defects: the review's E and F. They document the only constraint the tests put on
    # the interim sentence of PLAN D4 (PLAN section 4): it may not contain the present detector's
    # backticked full path nor "sha256". Expected red.
    ("PROBE E interim sentence names the two full paths", [(OCR,
        "place `{}` and \\\n                 `{}` in `{}` by hand\",\n                missing.join(\", \"),\n"
        "                detector.file_name,\n                recognizer.file_name,\n                models_dir.display()",
        "place `{}` and \\\n                 `{}` by hand{}\",\n                missing.join(\", \"),\n"
        "                paths[0].display(),\n                paths[1].display(),\n                \"\"")],
     "probe-red: documents the interim-sentence constraint"),
    ("PROBE F interim sentence mentions sha256", [(OCR,
        "by hand\",", "by hand (each must match its sha256)\",")],
     "probe-red: documents the interim-sentence constraint"),
]

ENV = dict(os.environ)
REAL = bool(ENV.get("PANEL_OCR_LATIN_DETECTOR")) and bool(ENV.get("PANEL_OCR_LATIN_RECOGNIZER"))
RUNS = [
    ("default", ["cargo", "test", "-p", "pc-cli", "--no-fail-fast",
                 "--test", "lo6_latin_dispatch", "--test", "lo6_latin_cli"]),
    ("onnx", ["cargo", "test", "-p", "pc-cli", "--features", "onnx", "--no-fail-fast",
              "--test", "lo6_latin_dispatch", "--test", "lo6_latin_cli",
              "--test", "lo6_latin_cli_real", "--"] + (["--include-ignored"] if REAL else [])),
]


def run_tests():
    failed, compile_error, ran = [], False, 0
    for tier, cmd in RUNS:
        out = subprocess.run(cmd, cwd=REPO, env=ENV, capture_output=True, text=True)
        text = out.stdout + out.stderr
        if "error[E" in text or "could not compile" in text:
            compile_error = True
            continue
        failed += [f"{tier}:{n}" for n in re.findall(r"^test (\S+) \.\.\. FAILED", text, re.M)]
        ran += sum(int(n) + int(f) for n, f in re.findall(r"test result: \w+\. (\d+) passed; (\d+) failed", text))
    return failed, compile_error, ran


def main():
    originals = {f: open(os.path.join(REPO, f), encoding="utf-8").read() for f in (OCR, LIB)}
    base_failed, base_ce, base_ran = run_tests()
    print(f"BASELINE (unmutated reference): ran={base_ran} failed={base_failed} compile_error={base_ce}")
    assert not base_failed and not base_ce, "the reference must be green before mutating"
    real_red = real_total = probe_red = probe_total = 0
    for name, subs, expect in MUTANTS:
        if ONLY and ONLY not in name:
            continue
        texts = dict(originals)
        for f, old, new in subs:
            count = texts[f].count(old)
            assert count == 1, f"{name}: substitution target found {count} times in {f}"
            texts[f] = texts[f].replace(old, new, 1)
        try:
            for f in (OCR, LIB):
                open(os.path.join(REPO, f), "w", encoding="utf-8").write(texts[f])
            failed, ce, ran = run_tests()
        finally:
            for f in (OCR, LIB):
                open(os.path.join(REPO, f), "w", encoding="utf-8").write(originals[f])
        if ce:
            verdict = "COMPILE ERROR (not counted)"
        else:
            verdict = "RED" if failed else "GREEN"
        expect_red = expect == "red" or expect.startswith("probe-red")
        if expect == "red" and not ce:
            real_total += 1
            real_red += bool(failed)
        if expect.startswith("probe-red") and not ce:
            probe_total += 1
            probe_red += bool(failed)
        ok = expect_red == bool(failed) and not ce
        print(f"[{'as expected' if ok else 'UNEXPECTED'}] {verdict}: {name} (expected {expect.split(':')[0]}; ran={ran})")
        for t in failed:
            print(f"      {t}")
        sys.stdout.flush()
    print(f"SUMMARY: {real_red} of {real_total} real mutants red; {probe_red} of {probe_total} "
          f"interim-sentence probes red; real-weights tests included: {REAL}")
    for f in (OCR, LIB):
        assert open(os.path.join(REPO, f), encoding="utf-8").read() == originals[f], f"{f} not restored"
    print("files restored byte for byte")


main()
