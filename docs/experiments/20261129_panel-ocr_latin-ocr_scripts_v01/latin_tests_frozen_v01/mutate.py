# Mutation probes: apply one textual change to the scratch reference implementation, run the two
# test files, record which tests fail, restore. Usage: python3 mutate.py <repo> <out.txt>
import subprocess, sys, os, re
REPO, OUT = sys.argv[1], sys.argv[2]
L = REPO + "/crates/pc-ocr/src/latin/"
M = [
 ("M01 score: keep iff mean > 0.6 (`<` -> `<=` at box_thresh)", "db.rs",
  "if ((s / n as f64) as f32) < p.box_thresh {", "if ((s / n as f64) as f32) <= p.box_thresh {"),
 ("M02 score: f32 running sum instead of f64 mean cast", "db.rs",
  "if ((s / n as f64) as f32) < p.box_thresh {", "if { let mut t = 0f32; for yy in y..y + bh { for xx in x..x + bw { if inside_or_on(&pts, xx, yy) { t += map.data[yy as usize * map.width + xx as usize]; } } } t / n as f32 } < p.box_thresh {"),
 ("M03 score: uncast f64 mean compared with 0.6_f64", "db.rs",
  "if ((s / n as f64) as f32) < p.box_thresh {", "if (s / n as f64) < 0.6_f64 {"),
 ("M04 score: uncast f64 mean compared with 0.6_f32 widened", "db.rs",
  "if ((s / n as f64) as f32) < p.box_thresh {", "if (s / n as f64) < p.box_thresh as f64 {"),
 ("M05 crop: numpy wrap-around on negative end index", "geometry.rs",
  "    let x1 = (b.x1 + pad).min(crop_w as i64);\n    let y1 = (b.y1 + pad).min(crop_h as i64);",
  "    let wrap = |e: i64, n: i64| if e < 0 { (n + e).max(0) } else { e.min(n) };\n    let x1 = wrap(b.x1 + pad, crop_w as i64);\n    let y1 = wrap(b.y1 + pad, crop_h as i64);"),
 ("M06 O1: stable sort on (centre_y, x0) only", "order.rs",
  "        ca.total_cmp(&cb)\n            .then(a.x0.cmp(&b.x0))\n            .then(a.y0.cmp(&b.y0))\n            .then(a.x1.cmp(&b.x1))\n            .then(a.y1.cmp(&b.y1))",
  "        ca.total_cmp(&cb).then(a.x0.cmp(&b.x0))"),
 ("M07 O1: tie key order x1 before y0", "order.rs",
  "            .then(a.y0.cmp(&b.y0))\n            .then(a.x1.cmp(&b.x1))",
  "            .then(a.x1.cmp(&b.x1))\n            .then(a.y0.cmp(&b.y0))"),
 ("M08 O1: floor-division centre (g8 harness)", "order.rs",
  "let ca = (a.y0 + a.y1) as f64 / 2.0;\n        let cb = (b.y0 + b.y1) as f64 / 2.0;",
  "let ca = ((a.y0 + a.y1).div_euclid(2)) as f64;\n        let cb = ((b.y0 + b.y1).div_euclid(2)) as f64;"),
 ("M09 O1: deduplicate equal boxes", "order.rs",
  "    boxes\n}\npub fn join_lines", "    boxes.dedup();\n    boxes\n}\npub fn join_lines"),
 ("M10 join: no trim (drop only empty strings)", "order.rs",
  ".map(|l| l.as_ref().trim())", ".map(|l| l.as_ref())"),
 ("M11 join: trim but keep empty lines", "order.rs",
  "        .filter(|l| !l.is_empty())\n", ""),
 ("M12 join: collapse inner whitespace", "order.rs",
  ".map(|l| l.as_ref().trim())", ".map(|l| l.as_ref().trim())\n        .flat_map(|l| l.split_whitespace())"),
 ("M13 area: `< 8` -> `<= 8`", "db.rs",
  "if shoelace(&pts) < p.min_area {", "if shoelace(&pts) <= p.min_area {"),
 ("M14 area: pixel count of the filled contour instead of shoelace", "db.rs",
  "if shoelace(&pts) < p.min_area {", "if { let (x0, y0) = (pts.iter().map(|q| q.0).min().unwrap(), pts.iter().map(|q| q.1).min().unwrap()); let (x1, y1) = (pts.iter().map(|q| q.0).max().unwrap(), pts.iter().map(|q| q.1).max().unwrap()); let mut c = 0usize; for yy in y0..=y1 { for xx in x0..=x1 { if inside_or_on(&pts, xx, yy) { c += 1; } } } (c as f64) < p.min_area } {"),
 ("M15 contours: hole contours dropped", "db.rs",
  "    for c in contours {\n", "    for c in contours {\n        if c.border_type == imageproc::contours::BorderType::Hole {\n            continue;\n        }\n"),
 ("M16 contours: outer borders only, nothing inside a hole (RETR_EXTERNAL)", "db.rs",
  "    for c in contours {\n", "    for c in contours {\n        if c.parent.is_some() {\n            continue;\n        }\n"),
 ("M17 unclip from minAreaRect-like point extents (bw-1, bh-1)", "db.rs",
  "let (bwf, bhf) = (bw as f64, bh as f64);", "let (bwf, bhf) = ((bw - 1) as f64, (bh - 1) as f64);"),
 ("M18 score: mean over the component's own (foreground) pixels only", "db.rs",
  "if inside_or_on(&pts, xx, yy) {", "if inside_or_on(&pts, xx, yy) && map.data[yy as usize * map.width + xx as usize] > p.db_thresh {"),
 ("M19 binarise: `>=` instead of `>`", "db.rs",
  "] > p.db_thresh,", "] >= p.db_thresh,"),
 ("M20 binarise: f64 compare", "db.rs",
  "map.data[y as usize * map.width + x as usize] > p.db_thresh,", "map.data[y as usize * map.width + x as usize] as f64 > 0.3_f64,"),
 ("M21 db: no non-finite check", "db.rs",
  "    if map.data.iter().any(|v| !v.is_finite()) {", "    if false {"),
 ("M22 db: non-finite check only on the pixels a scored contour covers (global check removed)", "db.rs",
  ["    if map.data.iter().any(|v| !v.is_finite()) {", "                    s += map.data[yy as usize * map.width + xx as usize] as f64;"],
  ["    if false {", "                    if !map.data[yy as usize * map.width + xx as usize].is_finite() { return Err(StageError::Inference(\"nf\".into())); }\n                    s += map.data[yy as usize * map.width + xx as usize] as f64;"]),
 ("M23 db: floor instead of trunc on far edges", "db.rs",
  "x1: (((x as f64 + bwf + d) * fx - pad).min(cw as f64)) as i64,", "x1: (((x as f64 + bwf + d) * fx - pad).min(cw as f64)).floor() as i64,"),
 ("M24 db: wrong-length map returns Ok(vec![]) instead of Err", "db.rs",
  '        return Err(StageError::Inference("probability map size".into()));', "        return Ok(vec![]);"),
 ("M25 ctc: no non-finite check", "ctc.rs",
  "    if scores.iter().any(|v| !v.is_finite()) {", "    if false {"),
 ("M26 ctc: non-finite checked only for NaN", "ctc.rs",
  "    if scores.iter().any(|v| !v.is_finite()) {", "    if scores.iter().any(|v| v.is_nan()) {"),
 ("M27 ctc: argmax takes the last maximum", "ctc.rs", "if v > row[best] {", "if v >= row[best] {"),
 ("M28 ctc: no repeat collapse", "ctc.rs", "if best != prev && best != 0 {", "if best != 0 {"),
 ("M29 geometry: det size rounds ties away", "geometry.rs", "(h * sc / 32.0).round_ties_even()", "(h * sc / 32.0).round()"),
 ("M30 geometry: crop min side 5", "geometry.rs", "let m = MIN_LINE_SIDE as i64;", "let m = 5;"),
 ("M31 charset: no trailing space class", "charset.rs", '            symbols.push(" ");\n', ""),
 ("M32 db: scale with map/padded inverted (fx = 1)", "db.rs",
  "let (fx, fy) = (pw as f64 / map.width as f64, ph as f64 / map.height as f64);", "let (fx, fy) = (1.0, 1.0);"),
]
only = set(sys.argv[3:])
res = []
for name, f, a, b in M:
    if only and name.split()[0] not in only: continue
    p = L + f; orig = open(p).read()
    pairs = list(zip(a, b)) if isinstance(a, list) else [(a, b)]
    new = orig
    for x, y in pairs:
        assert new.count(x) >= 1, (name, "anchor not found", x)
        new = new.replace(x, y, 1)
    open(p, "w").write(new)
    try:
        r = subprocess.run(["cargo", "test", "-q", "-p", "pc-ocr", "--test", "lo1_latin_ctc", "--test", "lo2_latin_lines", "--no-fail-fast"],
                           cwd=REPO, capture_output=True, text=True)
        out = r.stdout + r.stderr
        failed = sorted(set(re.findall(r"^    (\w+)$", out, re.M)))
        if "error[E" in out or "error: could not compile" in out:
            failed = ["COMPILE ERROR: " + out[out.find("error"):][:400]]
    finally:
        open(p, "w").write(orig)
    line = f"{name}\n   red: {len(failed)} -> {', '.join(failed) if failed else 'NONE (stays green)'}"
    print(line, flush=True); res.append(line)
open(OUT, "w").write("\n".join(res) + "\n")
