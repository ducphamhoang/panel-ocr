# Apply the LO-7 scratch reference implementation to a repo copy at HEAD 77b3a36 (pc-models
# without the stub). Every substitution must apply exactly once.
import sys

REPO = sys.argv[1]


def sub(path, old, new):
    p = f"{REPO}/{path}"
    s = open(p).read()
    n = s.count(old)
    assert n == 1, (path, n, old[:80])
    open(p, "w").write(s.replace(old, new))


# ---------------------------------------------------------------- pc-models: the two entries
sub("crates/pc-models/src/lib.rs",
    "/// The registry exposed to model-management callers.",
    '''/// The PP-OCRv3 mobile line detector of the opt-in Latin OCR engine (spec §16.57 items 1 and 4),
/// converted by this project from `PaddlePaddle/PP-OCRv3_mobile_det` and hosted on Hugging Face,
/// pinned by commit (§16.58 item 5).
///
/// **`Requirement::Optional`** (§16.57 items 4 and 10): only `ocr_engine = "latin"` reads it, so a
/// default run needs it not and a plain `models download` names it as skipped instead of
/// fetching it (§16.38 item 19(c)).
pub const LATIN_OCR_DETECTOR: ModelSpec = ModelSpec {
    name: "latin-ocr-detector",
    file_name: "PP-OCRv3_mobile_det.onnx",
    url: "https://huggingface.co/ducphamhoang/panel-ocr-latin-ocr-onnx/resolve/82e9c99be7284ba7842613f96f5dce9ea411b561/PP-OCRv3_mobile_det.onnx",
    sha256: "803077781e618a57491d288d7c19454aeb2025b04f4f51dfa78a8811d6b33512",
    requirement: Requirement::Optional,
};

/// The PP-OCRv5 Latin recogniser of the opt-in Latin OCR engine (spec §16.57 items 1 and 4),
/// converted from `PaddlePaddle/latin_PP-OCRv5_mobile_rec`; same host and commit as
/// [`LATIN_OCR_DETECTOR`], and `Optional` for the same reason.
pub const LATIN_OCR_RECOGNIZER: ModelSpec = ModelSpec {
    name: "latin-ocr-recognizer",
    file_name: "latin_PP-OCRv5_mobile_rec.onnx",
    url: "https://huggingface.co/ducphamhoang/panel-ocr-latin-ocr-onnx/resolve/82e9c99be7284ba7842613f96f5dce9ea411b561/latin_PP-OCRv5_mobile_rec.onnx",
    sha256: "81296a50560c324fc698ec3885551124fbaada5bff2f967b4a0993b01a163c5c",
    requirement: Requirement::Optional,
};

/// The registry exposed to model-management callers.''')
sub("crates/pc-models/src/lib.rs",
    "    &LAMA_MANGA_INPAINTER,\n];",
    "    &LAMA_MANGA_INPAINTER,\n    &LATIN_OCR_DETECTOR,\n    &LATIN_OCR_RECOGNIZER,\n];")

# ---------------------------------------------------------------- pc-cli models.rs
sub("crates/pc-cli/src/models.rs",
    '''        "lama-manga.onnx" => Some(207_482_644),
''',
    '''        "lama-manga.onnx" => Some(207_482_644),
        // spec §16.57 item 10: measured on the two Latin OCR files; §16.58 item 5 records the
        // same sizes from Hugging Face's response headers at the pinned commit.
        "PP-OCRv3_mobile_det.onnx" => Some(2_467_348),
        "latin_PP-OCRv5_mobile_rec.onnx" => Some(8_069_654),
''')
sub("crates/pc-cli/src/models.rs",
    '''/// **No registry entry is `Optional` today; its one production caller is the Latin OCR
/// branch, `crate::ocr::build_latin_factory` (`onnx` builds only), whose missing-file
/// refusal names it as §16.57 item 4 requires; its sha256-mismatch refusal names it too (LO-6 PLAN D5, a plan choice, not item 4)** — for two
/// files that are not registry entries yet, so until the registry task the command does not
/// fetch them (the missing-file message says so). §16.38 item 19(g) landed it for the LaMa
/// weights, and §16.46 item 11(b) promoted those to `Requirement::Required` — the inpainter
/// refusal now names the plain `models download` instead. It is kept, alongside the
/// partition machinery §16.46 item 11(c) also keeps, for the Latin models' future
/// `Optional` entries; `x1_args.rs` still pins its output.
''',
    '''/// **Its one production caller is the Latin OCR branch, `crate::ocr::build_latin_factory`
/// (`onnx` builds only), whose missing-file refusal names it as §16.57 item 4 requires; its
/// sha256-mismatch refusal names it too (LO-6 PLAN D5, a plan choice, not item 4).** The two
/// Latin files are the registry's `Optional` entries (`pc_models::LATIN_OCR_DETECTOR`,
/// `pc_models::LATIN_OCR_RECOGNIZER`, §16.57 items 4 and 10), so this command fetches them.
/// §16.38 item 19(g) landed it for the LaMa weights, and §16.46 item 11(b) promoted those to
/// `Requirement::Required` — the inpainter refusal names the plain `models download` instead.
/// `x1_args.rs` pins its output.
''')

# ---------------------------------------------------------------- pc-cli ocr.rs: the seam
sub("crates/pc-cli/src/ocr.rs",
    '''/// One Latin model file, resolved BY NAME in the models directory and checked against its sha256
/// (spec §16.57 items 3 and 4). Deliberately not a `pc_models::ModelSpec`: the two files are not
/// registry entries yet, and a `ModelSpec` outside `pc_models::ALL` is what §16.57 item 10 /
/// §16.38 item 19(a) reject (PLAN D1; the interim window is accepted in spec §16.58 item 4).
''',
    '''/// One Latin model file, resolved BY NAME in the models directory and checked against its sha256
/// (spec §16.57 items 3 and 4): the two fields of a registry entry the Latin branch reads. Kept as
/// its own type, filled from the `pc_models` entries, because [`build_latin_factory`] takes it to
/// inject toy files in tests (PLAN D2).
''')
sub("crates/pc-cli/src/ocr.rs",
    '''// The ONE place pc-cli holds the two Latin model names and digests (PLAN D1). The registry task
// replaces these two initialisers with the `pc_models` entries' fields and deletes the interim
// sentence of the missing-file message in `build_latin_factory`.
/// The PP-OCRv3 mobile line detector (spec §16.57 item 4; the upload bundle's `SHA256SUMS`).
pub const LATIN_DETECTOR_MODEL: LatinModelFile = LatinModelFile {
    file_name: "PP-OCRv3_mobile_det.onnx",
    sha256: "803077781e618a57491d288d7c19454aeb2025b04f4f51dfa78a8811d6b33512",
};
/// The PP-OCRv5 Latin recogniser (spec §16.57 item 4; the upload bundle's `SHA256SUMS`).
pub const LATIN_RECOGNIZER_MODEL: LatinModelFile = LatinModelFile {
    file_name: "latin_PP-OCRv5_mobile_rec.onnx",
    sha256: "81296a50560c324fc698ec3885551124fbaada5bff2f967b4a0993b01a163c5c",
};
''',
    '''// pc-cli holds no copy of the two Latin names or digests: both constants read the registry
// entries `models download --include-optional` fetches (spec §16.57 items 4 and 10).
/// The PP-OCRv3 mobile line detector: [`pc_models::LATIN_OCR_DETECTOR`]'s file name and digest.
pub const LATIN_DETECTOR_MODEL: LatinModelFile = LatinModelFile {
    file_name: pc_models::LATIN_OCR_DETECTOR.file_name,
    sha256: pc_models::LATIN_OCR_DETECTOR.sha256,
};
/// The PP-OCRv5 Latin recogniser: [`pc_models::LATIN_OCR_RECOGNIZER`]'s file name and digest.
pub const LATIN_RECOGNIZER_MODEL: LatinModelFile = LatinModelFile {
    file_name: pc_models::LATIN_OCR_RECOGNIZER.file_name,
    sha256: pc_models::LATIN_OCR_RECOGNIZER.sha256,
};
''')
sub("crates/pc-cli/src/ocr.rs",
    '''        if !missing.is_empty() {
            // The interim sentence states the code base's own state: until the registry task,
            // `--include-optional` (which §16.57 item 4 requires the message to name) does not
            // fetch these two files.
            return Err(StageError::Model(format!(
                "Latin OCR model file missing: {}; run `{command}`. The Latin models are not in \\
                 the download registry yet, so that command does not fetch them: place `{}` and \\
                 `{}` in `{}` by hand",
                missing.join(", "),
                detector.file_name,
                recognizer.file_name,
                models_dir.display()
            )));
        }
''',
    '''        if !missing.is_empty() {
            // §16.57 item 4: the message names `models download --include-optional`, which
            // fetches both registry entries.
            return Err(StageError::Model(format!(
                "Latin OCR model file missing: {}; run `{command}`",
                missing.join(", ")
            )));
        }
''')

# ---------------------------------------------------------------- pc-cli args.rs: user-visible help
sub("crates/pc-cli/src/args.rs",
    """        /// Also fetch optional models. No model is currently optional -- the LaMa inpainting
        /// weights became required with §16.46 item 11(b) -- so this fetches nothing extra
        /// today. Spec §13.1 as superseded by §16.38 item 19 and §16.46 item 11(c). Visible on
        /// purpose, unlike `--cache-dir`.
""",
    """        /// Also fetch optional models: the two Latin OCR model files (used only with
        /// `ocr_engine = "latin"`; spec §16.57 items 4 and 10), which a default run does not
        /// need. Spec §13.1 as superseded by §16.38 item 19. Visible on purpose, unlike
        /// `--cache-dir`.
""")
sub("crates/pc-cli/src/args.rs",
    """        /// Also report optional models. An absent optional model is reported and is not a
        /// failure; a corrupt one still is. No model is currently optional (§16.46 item
        /// 11(b)/(c)), so this adds no row today. Spec §13.1 as superseded by §16.38 item 19.
""",
    """        /// Also report optional models (the two Latin OCR model files). An absent optional
        /// model is reported and is not a failure; a corrupt one still is. Spec §13.1 as
        /// superseded by §16.38 item 19.
""")
print("reference applied")
