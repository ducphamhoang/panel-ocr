# Mutation probes for crates/pc-ocr/tests/lo3_latin_preprocess.rs: each mutant is one textual
# change to the scratch reference implementation (reference_preprocess_SCRATCH.rs); the frozen
# test file is never touched. A mutant that leaves every test green is a defect in the TESTS.
# Usage: python3 mutate.py <repo copy> <reference .rs> <out log>
import re
import subprocess
import sys

repo, ref_path, out_path = sys.argv[1:4]
target = f"{repo}/crates/pc-ocr/src/latin/preprocess.rs"
REF = open(ref_path).read()

NOCLIP = '''pub fn pil_resize_bicubic_rgb(src: &RgbImage, width: u32, height: u32) -> Result<RgbImage, StageError> {
    let (sw, sh) = src.dimensions();
    if sw == 0 || sh == 0 || width == 0 || height == 0 {
        return Err(zero_size("bicubic resize", sw.min(width), sh.min(height)));
    }
    let dy = i64::from(sh) - i64::from(height);
    let dx = i64::from(sw) - i64::from(width);
    let horizontal_first = !(dy > 0 && dy > dx * 2);
    let buf: Vec<i64> = src.as_raw().iter().map(|&v| i64::from(v)).collect();
    let pass_h = |buf: &[i64], cw: u32, ch: u32| -> Vec<i64> {
        let co = pil_coeffs(cw, width);
        let mut o = vec![0_i64; (width * ch * 3) as usize];
        for y in 0..ch { for x in 0..width { let (xmin, k) = &co[x as usize]; for c in 0..3 {
            let mut ss: i64 = 1 << 21;
            for (i, &kv) in k.iter().enumerate() { ss += buf[((y * cw + (xmin + i) as u32) * 3 + c) as usize] * i64::from(kv); }
            o[((y * width + x) * 3 + c) as usize] = ss >> 22; } } }
        o
    };
    let pass_v = |buf: &[i64], cw: u32, ch: u32| -> Vec<i64> {
        let co = pil_coeffs(ch, height);
        let mut o = vec![0_i64; (cw * height * 3) as usize];
        for y in 0..height { for x in 0..cw { let (ymin, k) = &co[y as usize]; for c in 0..3 {
            let mut ss: i64 = 1 << 21;
            for (i, &kv) in k.iter().enumerate() { ss += buf[((((ymin + i) as u32) * cw + x) * 3 + c) as usize] * i64::from(kv); }
            o[((y * cw + x) * 3 + c) as usize] = ss >> 22; } } }
        o
    };
    let out = if horizontal_first {
        let a = if width != sw { pass_h(&buf, sw, sh) } else { buf };
        if height != sh { pass_v(&a, width, sh) } else { a }
    } else {
        let a = if height != sh { pass_v(&buf, sw, sh) } else { buf };
        if width != sw { pass_h(&a, sw, height) } else { a }
    };
    Ok(RgbImage::from_raw(width, height, out.iter().map(|&v| v.clamp(0, 255) as u8).collect()).unwrap())
}
'''
_start = REF.index("pub fn pil_resize_bicubic_rgb(")
_end = REF.index("// ----", _start)
NOCLIP_OLD = REF[_start:_end]

DET_SIZE_CALL = "let (nw, nh) = det_input_size(pw, ph, p);"
def det_size(expr_round, floor=True):
    side = f"(((v * sc / 32.0).{expr_round}() as u32) * 32)" + (".max(32)" if floor else "")
    return ("let (nw, nh) = { let sc = p.scale.min(p.max_side / f64::from(pw.max(ph))); "
            f"let side = |v: f64| {side}; (side(f64::from(pw)), side(f64::from(ph))) }};")

MUTANTS = [
    ("cv2 coefficient scale 2047, not 2048",
     "const CV_COEF_SCALE: f32 = 2048.0;", "const CV_COEF_SCALE: f32 = 2047.0;"),
    ("cv2 coefficient scale 4096 with the shifts rebalanced (>> 6)",
     [("const CV_COEF_SCALE: f32 = 2048.0;", "const CV_COEF_SCALE: f32 = 4096.0;"),
      ("((b0 * (hor[r0 * row_len + i] >> 4)) >> 16)", "((b0 * (hor[r0 * row_len + i] >> 6)) >> 16)"),
      ("((b1 * (hor[r1 * row_len + i] >> 4)) >> 16)", "((b1 * (hor[r1 * row_len + i] >> 6)) >> 16)")]),
    ("cv2 vertical step rounds (+ 1 << 15) instead of truncating",
     [("((b0 * (hor[r0 * row_len + i] >> 4)) >> 16)", "((b0 * (hor[r0 * row_len + i] >> 4) + (1 << 15)) >> 16)"),
      ("((b1 * (hor[r1 * row_len + i] >> 4)) >> 16)", "((b1 * (hor[r1 * row_len + i] >> 4) + (1 << 15)) >> 16)")]),
    ("cv2 final step truncates (v >> 2, no + 2)",
     "((v + 2) >> 2).clamp(0, 255)", "(v >> 2).clamp(0, 255)"),
    ("cv2 one-step FixedPtCast (v0 + v1 + 2^21) >> 22 instead of the mul_hi form",
     [("let v = ((b0 * (hor[r0 * row_len + i] >> 4)) >> 16)\n                + ((b1 * (hor[r1 * row_len + i] >> 4)) >> 16);",
       "let v = ((i64::from(b0) * i64::from(hor[r0 * row_len + i]) + i64::from(b1) * i64::from(hor[r1 * row_len + i]) + (1 << 21)) >> 22) as i32;"),
      ("((v + 2) >> 2).clamp(0, 255)", "v.clamp(0, 255)")]),
    ("cv2 vertical coefficients clamped at the borders like the horizontal ones",
     "let ya = cv_axis(sh, height, false);", "let ya = cv_axis(sh, height, true);"),
    ("cv2 coefficients rounded half away from zero",
     [("((1.0_f32 - f) * CV_COEF_SCALE).round_ties_even()", "((1.0_f32 - f) * CV_COEF_SCALE).round()"),
      ("(f * CV_COEF_SCALE).round_ties_even()", "(f * CV_COEF_SCALE).round()")]),
    ("cv2 source offset in f64 instead of f32",
     [("let mut f = ((f64::from(d) + 0.5) * scale - 0.5) as f32;\n        let mut s = f.floor() as i64;\n        f -= s as f32;",
       "let mut f64v = (f64::from(d) + 0.5) * scale - 0.5;\n        let mut s = f64v.floor() as i64;\n        f64v -= s as f64;\n        let mut f = f64v as f32;")]),
    ("EQUIVALENT-MUTANT CONTROL, expected green: cv2 same-size shortcut removed (at scale 1 every coefficient is (2048, 0), so resampling is the identity)",
     "    if (sw, sh) == (width, height) {\n        return Ok(src.clone());\n    }\n    let xa", "    let xa"),
    ("pil bicubic a = -0.75", "const A: f64 = -0.5;", "const A: f64 = -0.75;"),
    ("pil no u8 clip between the two passes", NOCLIP_OLD, NOCLIP),
    ("pil passes always horizontal first", "let horizontal_first = !(dy > 0 && dy > dx * 2);", "let horizontal_first = true;"),
    ("pil vertical first when the height shrinks by more than ONCE the width's amount",
     "let horizontal_first = !(dy > 0 && dy > dx * 2);", "let horizontal_first = !(dy > 0 && dy > dx);"),
    ("pil vertical first when the height shrink is >= (not >) twice the width's",
     "let horizontal_first = !(dy > 0 && dy > dx * 2);", "let horizontal_first = !(dy > 0 && dy >= dx * 2);"),
    ("pil accumulator truncates (starts at 0, not 2^21), both passes [ALL]",
     "let mut ss = [1_i32 << (PIL_PRECISION_BITS - 1); 3];", "let mut ss = [0_i32; 3];"),
    ("pil support not widened when downscaling", "let filterscale = scale.max(1.0);", "let filterscale = 1.0_f64;"),
    ("pil negative coefficients rounded like positive ones",
     "(-0.5 + s) as i32", "(0.5 + s) as i32"),
    ("pil coefficients not normalised by their sum", "let v = if ww != 0.0 { v / ww } else { v };", "let v = v;"),
    ("det pad 15", "let (pw, ph) = (w + 2 * p.pad, h + 2 * p.pad);",
     "let p = &DbParams { pad: 15, ..*p };\n    let (pw, ph) = (w + 2 * p.pad, h + 2 * p.pad);"),
    ("det pad 17", "let (pw, ph) = (w + 2 * p.pad, h + 2 * p.pad);",
     "let p = &DbParams { pad: 17, ..*p };\n    let (pw, ph) = (w + 2 * p.pad, h + 2 * p.pad);"),
    ("det padding black, not white", "Rgb([255, 255, 255])", "Rgb([0, 0, 0])"),
    ("det cap 961", DET_SIZE_CALL, "let (nw, nh) = det_input_size(pw, ph, &DbParams { max_side: p.max_side + 1.0, ..*p });"),
    ("det cap 959", DET_SIZE_CALL, "let (nw, nh) = det_input_size(pw, ph, &DbParams { max_side: p.max_side - 1.0, ..*p });"),
    ("det sizes rounded ties away from zero", DET_SIZE_CALL, det_size("round")),
    ("det size floor 32 removed", DET_SIZE_CALL, det_size("round_ties_even", floor=False)),
    ("det/rec BGR not swapped (det)", "let bgr = [rgb[2], rgb[1], rgb[0]];\n    std::array::from_fn",
     "let bgr = [rgb[0], rgb[1], rgb[2]];\n    std::array::from_fn"),
    ("rec BGR not swapped", "let bgr = [rgb[2], rgb[1], rgb[0]];\n    bgr.map", "let bgr = [rgb[0], rgb[1], rgb[2]];\n    bgr.map"),
    ("det mean/std in RGB order (arrays reversed)",
     [("const DET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];", "const DET_MEAN: [f32; 3] = [0.406, 0.456, 0.485];"),
      ("const DET_STD: [f32; 3] = [0.229, 0.224, 0.225];", "const DET_STD: [f32; 3] = [0.225, 0.224, 0.229];")]),
    ("det mean and std swapped",
     [("const DET_MEAN: [f32; 3] = [0.485, 0.456, 0.406];", "const DET_MEAN: [f32; 3] = [0.229, 0.224, 0.225];"),
      ("const DET_STD: [f32; 3] = [0.229, 0.224, 0.225];", "const DET_STD: [f32; 3] = [0.485, 0.456, 0.406];")]),
    ("det normalisation in f64",
     "(f32::from(bgr[i]) / 255.0 - DET_MEAN[i]) / DET_STD[i]",
     "((f64::from(bgr[i]) / 255.0 - f64::from(DET_MEAN[i])) / f64::from(DET_STD[i])) as f32"),
    ("det x * (1/255) instead of x / 255",
     "(f32::from(bgr[i]) / 255.0 - DET_MEAN[i])", "(f32::from(bgr[i]) * (1.0 / 255.0) - DET_MEAN[i])"),
    ("rec normalisation (x - 0.5) / 0.5 in f64",
     "bgr.map(|v| (f32::from(v) / 255.0 - 0.5) / 0.5)", "bgr.map(|v| ((f64::from(v) / 255.0 - 0.5) / 0.5) as f32)"),
    ("EQUIVALENT-MUTANT CONTROL, expected green: rec x * 2 - 1 instead of (x - 0.5) / 0.5 (bit-identical in f32 for all 256 inputs: scaling by 2 commutes with rounding)",
     "bgr.map(|v| (f32::from(v) / 255.0 - 0.5) / 0.5)", "bgr.map(|v| f32::from(v) / 255.0 * 2.0 - 1.0)"),
    ("rec width rounded ties away from zero", "let nw = rec_input_width(w, h);",
     "let nw = ((48.0 * f64::from(w) / f64::from(h)).round() as u32).max(16);"),
    ("rec minimum width 16 removed", "let nw = rec_input_width(w, h);",
     "let nw = ((48.0 * f64::from(w) / f64::from(h)).round_ties_even() as u32).max(1);"),
    ("rec resize height 47", "let resized = pil_resize_bicubic_rgb(line, nw, REC_HEIGHT)?;",
     "let resized = pil_resize_bicubic_rgb(line, nw, REC_HEIGHT - 1)?;"),
    ("rec uses the cv2 resizer instead of Pillow bicubic", "let resized = pil_resize_bicubic_rgb(line, nw, REC_HEIGHT)?;",
     "let resized = cv2_resize_linear_u8(line, nw, REC_HEIGHT)?;"),
    ("NHWC instead of NCHW", "data[c * plane + i] = v[c];", "data[i * 3 + c] = v[c];"),
    ("det zero-size guard removed", "    if w == 0 || h == 0 {\n        return Err(zero_size(\"detector input\", w, h));\n    }\n", ""),
    ("EQUIVALENT-MUTANT CONTROL, expected green: rec zero-size guard removed (the Pillow resizer's own guard returns the same Inference error)",
     "    if w == 0 || h == 0 {\n        return Err(zero_size(\"recogniser input\", w, h));\n    }\n", ""),
    ("resizers: zero target size not rejected (cv2)",
     "    if sw == 0 || sh == 0 || width == 0 || height == 0 {\n        return Err(zero_size(\"cv2 resize\"",
     "    if sw == 0 || sh == 0 {\n        return Err(zero_size(\"cv2 resize\""),
    ("resizers: zero-size error is InvalidInput, not Inference",
     "StageError::Inference(format!(\"latin {what}", "StageError::InvalidInput(format!(\"latin {what}"),
]

log = open(out_path, "w")
green = []
for name, *rest in MUTANTS:
    reps = rest[0] if isinstance(rest[0], list) else [(rest[0], rest[1])]
    src = REF
    for old, new in reps:
        assert src.count(old) == 1 or ("[ALL]" in name and src.count(old) > 1), (name, old[:60], src.count(old))
        src = src.replace(old, new)
    open(target, "w").write(src)
    r = subprocess.run(f"ulimit -v 6000000; cargo test -q -p pc-ocr --test lo3_latin_preprocess 2>&1",
                       shell=True, cwd=repo, capture_output=True, text=True, executable="/bin/bash")
    out = r.stdout
    if "error[" in out or "could not compile" in out:
        res = "BUILD ERROR\n" + "\n".join(l for l in out.splitlines() if "error" in l)[:2000]
        green.append(name + " (build error)")
    else:
        failed = sorted(set(re.findall(r"^    ([a-z0-9_]+)$", out, re.M)))
        m = re.search(r"test result: \w+\. (\d+) passed; (\d+) failed", out)
        res = f"{m.group(1) if m else '?'} passed, {m.group(2) if m else '?'} failed: {failed}"
        if not failed and "EQUIVALENT" not in name:
            green.append(name)
            if not m:
                res += "\n" + out[-1500:]
    line = f"[{name}] {res}"
    print(line, flush=True)
    log.write(line + "\n")
    log.flush()
open(target, "w").write(REF)
n_real = sum("EQUIVALENT" not in m[0] for m in MUTANTS)
summary = f"{n_real} mutants (+ {len(MUTANTS) - n_real} equivalent-mutant control), {n_real - len(green)} turned at least one test red; green or broken: {green}"
print(summary)
log.write(summary + "\n")
