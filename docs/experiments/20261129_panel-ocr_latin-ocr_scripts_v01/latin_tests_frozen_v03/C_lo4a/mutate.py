# Mutation probes for crates/pc-ocr/tests/lo4_latin_compose.rs (LO-4a). Each mutant is one exact
# text substitution in the scratch reference (crates/pc-ocr/src/latin/compose.rs) or in a merged
# module it calls; the harness applies it, runs the test file, records which tests fail, and
# restores the file byte for byte. A mutant whose substitution does not apply, or that does not
# compile, is reported as such and is NOT counted as killed.
# Run: python -I -B mutate.py <repo copy>   (env: CARGO_TARGET_DIR etc. as for the build)
import os
import re
import subprocess
import sys

REPO = sys.argv[1]
COMPOSE = "crates/pc-ocr/src/latin/compose.rs"
GEOM = "crates/pc-ocr/src/latin/geometry.rs"
DB = "crates/pc-ocr/src/latin/db.rs"

CALL_REC = "let (scores, classes) = recogniser.class_scores(&input.data, input.width)?;"
DECODE = "texts.push(greedy_decode(&scores, classes)?);"
CROP = "let line = image::imageops::crop_imm(crop, x, y, w, h).to_image();"
FOR = "for b in &boxes {"
LET_SOME = """        let Some((x, y, w, h)) = line_crop_rect(b, cw, ch) else {
            continue;
        };"""
DET_CALL = "let data = detector.probability_map(&det.data, det.width, det.height)?;"
JOIN = "Ok(join_lines(&texts))"
LB_ARGS = """        det.padded_width,
        det.padded_height,
        cw,
        ch,
        params,"""

MUTANTS = [
    # (name, file, old, new)
    ("lines read in tracer order (no order_o1)", COMPOSE, "let boxes = order_o1(line_boxes(", "let boxes = std::convert::identity(line_boxes("),
    ("lines read in reverse O1 order", COMPOSE, FOR, "let mut boxes = boxes; boxes.reverse();\n    " + FOR),
    ("line padding 3 instead of 4", GEOM, "let pad = i64::from(LINE_PAD);", "let pad = 3_i64;"),
    ("line padding 5 instead of 4", GEOM, "let pad = i64::from(LINE_PAD);", "let pad = 5_i64;"),
    ("no near-edge clamp of the line crop (x0, y0)", GEOM, "let x0 = (b.x0 - pad).max(0);\n    let y0 = (b.y0 - pad).max(0);", "let x0 = b.x0 - pad;\n    let y0 = b.y0 - pad;"),
    ("no far-edge clamp of the line crop (x1, y1)", GEOM, "let x1 = (b.x1 + pad).min(i64::from(crop_w));\n    let y1 = (b.y1 + pad).min(i64::from(crop_h));", "let x1 = b.x1 + pad;\n    let y1 = b.y1 + pad;"),
    ("recogniser input from the whole crop", COMPOSE, "let input = rec_tensor(&line)?;", "let _ = &line; let input = rec_tensor(crop)?;"),
    ("line crop cut from the 16 px padded crop", COMPOSE, CROP,
     "let mut padded = RgbImage::from_pixel(cw + 32, ch + 32, image::Rgb([255, 255, 255]));\n        image::imageops::replace(&mut padded, crop, 16, 16);\n        let line = image::imageops::crop_imm(&padded, x, y, w, h).to_image();"),
    ("line crop one pixel narrower", COMPOSE, CROP, "let line = image::imageops::crop_imm(crop, x, y, w - 1, h).to_image();"),
    ("detector input built with pad 15", COMPOSE, "let det = det_tensor(crop, params)?;", "let det = det_tensor(crop, &DbParams { pad: 15, ..*params })?;"),
    ("pad 15 used consistently (input and boxes)", COMPOSE, "let det = det_tensor(crop, params)?;", "let params = &DbParams { pad: 15, ..*params };\n    let det = det_tensor(crop, params)?;"),
    ("detector input built with scale 1.5", COMPOSE, "let det = det_tensor(crop, params)?;", "let det = det_tensor(crop, &DbParams { scale: 1.5, ..*params })?;"),
    ("map read transposed (rows/cols)", COMPOSE, "width: det.width as usize,\n        height: det.height as usize,", "width: det.height as usize,\n        height: det.width as usize,"),
    ("line_boxes given the map size as the padded size", COMPOSE, LB_ARGS, LB_ARGS.replace("det.padded_width", "det.width").replace("det.padded_height", "det.height")),
    ("line_boxes far clamp at the padded size", COMPOSE, LB_ARGS, LB_ARGS.replace("cw,\n        ch,", "det.padded_width,\n        det.padded_height,")),
    ("detector asked for the padded size", COMPOSE, DET_CALL, "let data = detector.probability_map(&det.data, det.padded_width, det.padded_height)?;"),
    ("detector asked for (height, width)", COMPOSE, DET_CALL, "let data = detector.probability_map(&det.data, det.height, det.width)?;"),
    ("join without trim or drop (reference plain join)", COMPOSE, JOIN, "Ok(texts.join(\" \"))"),
    ("join with trim but without dropping empty lines", COMPOSE, JOIN, "Ok(texts.iter().map(|t| t.trim()).collect::<Vec<_>>().join(\" \"))"),
    ("join without separator", COMPOSE, JOIN, "Ok(texts.iter().map(|t| t.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().concat())"),
    ("last line dropped", COMPOSE, FOR, "for b in boxes.iter().take(boxes.len().saturating_sub(1)) {"),
    ("under-6 px line sent to the recogniser as a 6x6 corner", COMPOSE, LET_SOME, "        let (x, y, w, h) = line_crop_rect(b, cw, ch).unwrap_or((0, 0, cw.min(6), ch.min(6)));"),
    ("6 px rule checks the width only", GEOM, "(w >= min_side && h >= min_side)", "(w >= min_side)"),
    ("6 px rule checks the height only", GEOM, "(w >= min_side && h >= min_side)", "(h >= min_side)"),
    ("empty detection still calls the recogniser on the whole crop", COMPOSE, JOIN,
     "if boxes.is_empty() {\n        let input = rec_tensor(crop)?;\n        let (s, c) = recogniser.class_scores(&input.data, input.width)?;\n        texts.push(greedy_decode(&s, c)?);\n    }\n    " + JOIN),
    ("non-finite map check dropped (db.rs)", DB, "if let Some(position) = map.data.iter().position(|v| !v.is_finite()) {", "if let Some(position) = map.data.iter().position(|_| false) {"),
    ("non-finite map values sanitised to 0 before line_boxes", COMPOSE, DET_CALL, DET_CALL + "\n    let data: Vec<f32> = data.into_iter().map(|v| if v.is_finite() { v } else { 0.0 }).collect();"),
    ("map resized to width*height before line_boxes", COMPOSE, DET_CALL, DET_CALL.replace("let data", "let mut data") + "\n    data.resize(det.width as usize * det.height as usize, 0.0);"),
    ("wrong class count accepted (decode with 838)", COMPOSE, DECODE, "let _ = classes; texts.push(greedy_decode(&scores, 838)?);"),
    ("partial score row dropped before decode", COMPOSE, DECODE, "let whole = scores.len() / classes.max(1) * classes.max(1); texts.push(greedy_decode(&scores[..whole], classes)?);"),
    ("non-finite scores sanitised before decode", COMPOSE, DECODE, "let scores: Vec<f32> = scores.into_iter().map(|v| if v.is_finite() { v } else { 0.0 }).collect(); " + DECODE),
    ("detector error swallowed into Ok(\"\")", COMPOSE, DET_CALL, "let Ok(data) = detector.probability_map(&det.data, det.width, det.height) else {\n        return Ok(String::new());\n    };"),
    ("detector error replaced by another Inference error", COMPOSE, DET_CALL, "let data = detector.probability_map(&det.data, det.width, det.height).map_err(|_| StageError::Inference(\"detector\".into()))?;"),
    ("line_boxes error swallowed (no lines)", COMPOSE, "        params,\n    )?);", "        params,\n    ).unwrap_or_default());"),
    ("recogniser error swallowed per line", COMPOSE, CALL_REC, "let Ok((scores, classes)) = recogniser.class_scores(&input.data, input.width) else {\n            continue;\n        };"),
    ("recogniser error swallowed into Ok(\"\")", COMPOSE, CALL_REC, "let Ok((scores, classes)) = recogniser.class_scores(&input.data, input.width) else {\n            return Ok(String::new());\n        };"),
    ("decode error swallowed into an empty line", COMPOSE, DECODE, "texts.push(greedy_decode(&scores, classes).unwrap_or_default());"),
    ("zero-size crop returns Ok(\"\")", COMPOSE, "let det = det_tensor(crop, params)?;", "if crop.width() == 0 || crop.height() == 0 {\n        return Ok(String::new());\n    }\n    let det = det_tensor(crop, params)?;"),
    ("recogniser given the line crop width instead of the input width", COMPOSE, CALL_REC, CALL_REC.replace("input.width)", "w)")),
    # control: an equivalent rewrite that must stay green (explicit FROZEN params ignore the argument)
    ("CONTROL equivalent: FROZEN_DB_PARAMS used instead of the argument", COMPOSE, "let det = det_tensor(crop, params)?;", "let params = &super::params::FROZEN_DB_PARAMS;\n    let det = det_tensor(crop, params)?;"),
]


def run():
    env = dict(os.environ)
    p = subprocess.run(["cargo", "test", "-p", "pc-ocr", "--test", "lo4_latin_compose"], cwd=REPO,
                       env=env, capture_output=True, text=True)
    out = p.stdout + p.stderr
    m = re.search(r"test result: \w+\. (\d+) passed; (\d+) failed", out)
    if not m:
        return None, out
    failed = sorted(re.findall(r"^    (\w+)$", out.split("failures:")[-1], re.M)) if int(m.group(2)) else []
    return (int(m.group(1)), int(m.group(2)), failed), out


results = []
for name, rel, old, new in MUTANTS:
    path = os.path.join(REPO, rel)
    src = open(path, encoding="utf8").read()
    n = src.count(old)
    if n != 1:
        results.append((name, f"NOT APPLIED (pattern found {n} times)", []))
        print(results[-1], flush=True)
        continue
    open(path, "w", encoding="utf8").write(src.replace(old, new))
    try:
        res, out = run()
    finally:
        open(path, "w", encoding="utf8").write(src)
    if res is None:
        err = "\n".join(l for l in out.splitlines() if l.startswith("error"))[:400]
        results.append((name, "COMPILE ERROR " + err, []))
    else:
        passed, failed, names = res
        results.append((name, f"{passed} passed, {failed} failed", names))
    print(results[-1], flush=True)

print("\n==== summary")
killed = 0
for name, status, names in results:
    verdict = "RED" if names else ("GREEN" if "failed" in status else "INVALID")
    if names:
        killed += 1
    print(f"[{verdict}] {name}: {status}")
    for t in names:
        print(f"        {t}")
print(f"\n{killed} of {len(results)} mutants turned at least one test red")
