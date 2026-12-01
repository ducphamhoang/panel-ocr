import subprocess, os, re, sys
R=sys.argv[1]
P='crates/pc-config/src/profile.rs'; T='crates/pc-config/src/default_profile.toml'; RT='crates/pc-config/src/round_trip.rs'; V='crates/pc-config/src/validate.rs'
REC='profiles/20261127_panel-ocr_profile_recommended-tight-fill-and-small-text_v01.toml'
ENUM_OLD='''pub enum OcrEngine {
    #[default]
    MangaOcr,
    Latin,
}'''
def enum(new): return [(P, ENUM_OLD, new)]
M = {
 'M1 enum default flipped to Latin': enum('''pub enum OcrEngine {
    MangaOcr,
    #[default]
    Latin,
}'''),
 'M2 key missing from TABLES': [(P,'''                "ocr_language",
                "ocr_engine",
''','''                "ocr_language",
''')],
 'M3 wrong position in TABLES (after reading_order)': [(P,'''                "ocr_engine",
                "reading_order",
''','''                "reading_order",
                "ocr_engine",
''')],
 'M4 wrong position in default TOML (after reading_order)': [(T,'ocr_engine                   = "manga_ocr"    # manga_ocr | latin (§16.57; `latin` = opt-in PP-OCR Latin engine)\nreading_order                = "auto"         # auto | manga | comic\n','reading_order                = "auto"         # auto | manga | comic\nocr_engine                   = "manga_ocr"\n')],
 'M5 auto accepted via serde alias': enum('''pub enum OcrEngine {
    #[default]
    #[serde(alias = "auto")]
    MangaOcr,
    Latin,
}'''),
 'M6 unknown string -> Unknown variant, validate names bare `ocr_engine`': enum('''pub enum OcrEngine {
    #[default]
    MangaOcr,
    Latin,
    #[serde(other)]
    Unknown,
}''')+[(V,'pub fn validate_preprocessor(cfg: &PreprocessorConfig, out: &mut Vec<ConfigError>) {\n','pub fn validate_preprocessor(cfg: &PreprocessorConfig, out: &mut Vec<ConfigError>) {\n    if cfg.ocr_engine == crate::profile::OcrEngine::Unknown { out.push(ConfigError::Invalid { field: "ocr_engine".into(), message: "unknown engine".into() }); }\n')],
 'M7 silent fallback: serde(other) on MangaOcr': enum('''pub enum OcrEngine {
    #[default]
    #[serde(other)]
    MangaOcr,
    Latin,
}'''),
 'M7b silent fallback: serde(other) on MangaOcr (declared last)': enum('''pub enum OcrEngine {
    Latin,
    #[default]
    #[serde(other)]
    MangaOcr,
}'''),
 'M8 case-insensitive parsing (aliases Latin/LATIN)': enum('''pub enum OcrEngine {
    #[default]
    MangaOcr,
    #[serde(alias = "Latin", alias = "LATIN")]
    Latin,
}'''),
 'M9 shipped recommended profile selects latin': [(REC,'ocr_enabled                  = false','ocr_engine = "latin"\nocr_enabled                  = false')],
 'M10 missing key is a load error': [(RT,'        let profile = deserialize_profile(&doc)?;\n        profile.validate()?;','        let profile = deserialize_profile(&doc)?;\n        if !doc.get("preprocessor").and_then(|t| t.get("ocr_engine")).is_some() { return Err(ConfigError::Invalid { field: "preprocessor.ocr_engine".into(), message: "missing".into() }); }\n        profile.validate()?;')],
 'M11 serde names swapped': enum('''pub enum OcrEngine {
    #[default]
    #[serde(rename = "latin")]
    MangaOcr,
    #[serde(rename = "manga_ocr")]
    Latin,
}'''),
 'M12 serialises Latin as "Latin" (parse still "latin")': enum('''pub enum OcrEngine {
    #[default]
    MangaOcr,
    #[serde(rename(serialize = "Latin"))]
    Latin,
}'''),
 'M13 ocr_language = jpn forces manga-ocr': [(RT,'        let profile = deserialize_profile(&doc)?;\n        profile.validate()?;','        let mut profile = deserialize_profile(&doc)?;\n        if profile.preprocessor.ocr_language == crate::profile::OcrLanguageSetting::Jpn { profile.preprocessor.ocr_engine = crate::profile::OcrEngine::MangaOcr; }\n        profile.validate()?;')],
 'M14 default TOML ships "latin" (programmatic default unchanged)': [(T,'ocr_engine                   = "manga_ocr"','ocr_engine                   = "latin"')],
 'M15 manga-ocr kebab spelling accepted via alias': enum('''pub enum OcrEngine {
    #[default]
    #[serde(alias = "manga-ocr")]
    MangaOcr,
    Latin,
}'''),
 'M16 PreprocessorConfig::default uses Latin, enum default stays MangaOcr': [(P,'            ocr_engine: OcrEngine::default(),','            ocr_engine: OcrEngine::Latin,')],
}
os.chdir(R)
for name, edits in M.items():
    if len(sys.argv)>2 and not name.startswith(sys.argv[2]): continue
    saved={}
    ok=True
    for f,old,new in edits:
        s=saved.get(f) or open(f).read(); saved.setdefault(f,s)
        cur=open(f).read()
        if old not in cur: print(name,"PATCH NOT APPLIED",f); ok=False; break
        open(f,'w').write(cur.replace(old,new,1))
    if ok:
        out=subprocess.run(['cargo','test','-q','-p','pc-config','--test','lo5_ocr_engine_config','--test','defaults','--test','round_trip','--no-fail-fast'],capture_output=True,text=True)
        txt=out.stdout+out.stderr
        fails=sorted(set(re.findall(r'^test (\S+) \.\.\. FAILED',txt,re.M)) | set(re.findall(r'^    (\S+)$',txt,re.M)))
        comp='error[' in txt and 'could not compile' in txt
        res=re.findall(r'test result: \S+\. (\d+) passed; (\d+) failed',txt)
        print(f"== {name}: compile_error={comp} results={res}\n   red: {fails}")
    for f,s in saved.items(): open(f,'w').write(s)
