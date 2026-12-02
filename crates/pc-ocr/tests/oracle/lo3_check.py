# CHECKER: the second, independent derivation of every literal in
# crates/pc-ocr/tests/lo3_latin_preprocess.rs. Every canonical line below is computed by
# lo3_reimpl.py (numpy/pure-Python re-implementations of OpenCV's INTER_LINEAR u8 resize,
# Pillow's BICUBIC u8 resize and the reference's f32 normalisations, written from the
# documented algorithms) WITHOUT calling OpenCV or Pillow; the script then requires its lines
# to equal lo3_cases.py's output byte for byte (the producer's lines are read from its stdout,
# never copied in here) and requires every literal of the Rust test file to occur in them.
#
# A separate section (--sweep) validates the re-implementation itself against the real
# libraries on random sizes: that is where OpenCV and Pillow are imported, and only there.
#
# Pinned: Python 3.13.18, numpy 2.5.5 (+ opencv-python-headless 5.1.0.95 and Pillow 13.0.0
# for --sweep and for running the producer).
# Run: python -I lo3_check.py <path to lo3_latin_preprocess.rs> [--sweep N]
import hashlib
import importlib.util
import os
import random
import re
import subprocess
import sys

import numpy as np

_here = os.path.dirname(os.path.abspath(__file__))


def _load(name):
    spec = importlib.util.spec_from_file_location(name, os.path.join(_here, name + ".py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


cl = _load("lo3_case_list")
R = _load("lo3_reimpl")
assert "cv2" not in sys.modules and "PIL" not in sys.modules


def sha(b):
    return hashlib.sha256(b).hexdigest()


def f32hex(v):
    return "0x%08x" % int(np.float32(v).view(np.uint32))


def u8_line(label, out, spots):
    h, w = out.shape[:2]
    px = " ".join(f"px({x},{y})={out[y, x].tolist()}" for x, y in spots)
    return f"{label} size={w}x{h} sha={sha(np.ascontiguousarray(out).tobytes())} {px}"


lines = []
for label, (sw, sh), (w, h), spots in cl.CV2_CASES:
    lines.append(u8_line(label, R.cv2_linear_u8(cl.pattern(sw, sh), w, h), spots))

for label, (sw, sh), (w, h), spots in cl.PIL_CASES:
    a = cl.pattern(sw, sh)
    out = R.pil_bicubic_u8(a, w, h)
    if sw != w and sh != h:
        hf = R._pil_pass(np.clip(R._pil_pass(a.astype(np.int64), w, 1), 0, 255), h, 0)
        vf = R._pil_pass(np.clip(R._pil_pass(a.astype(np.int64), h, 0), 0, 255), w, 1)
        hf, vf = (np.clip(x, 0, 255).astype(np.uint8) for x in (hf, vf))
        if np.array_equal(hf, vf):
            order = "either"
        else:
            order = "horizontal_first" if R.horizontal_first(sw, sh, w, h) else "vertical_first"
        lines.append(f"{label} order={order}")
    lines.append(u8_line(label, out, spots))

for label, (w, h), spots in cl.DET_CASES:
    t, nw, nh, pw, ph = R.det_tensor(cl.pattern(w, h))
    sp = " ".join(f"t({c},{y},{x})={f32hex(t[c, y, x])}" for c, y, x in spots)
    lines.append(f"{label} in={w}x{h} padded={pw}x{ph} size={nw}x{nh} len={t.size} "
                 f"sha={sha(t.tobytes())} {sp}")

for label, (w, h), spots in cl.REC_CASES:
    t, nw = R.rec_tensor(cl.pattern(w, h))
    sp = " ".join(f"t({c},{y},{x})={f32hex(t[c, y, x])}" for c, y, x in spots)
    lines.append(f"{label} in={w}x{h} width={nw} len={t.size} sha={sha(t.tobytes())} {sp}")

lines.append("det_norm(255,128,0) BGR=" + ",".join(f32hex(v) for v in R.det_norm([255, 128, 0])))
lines.append("rec_norm(255,128,0) BGR=" + ",".join(f32hex(v) for v in R.rec_norm([255, 128, 0])))
dt = np.array([R.det_norm(t) for t in cl.norm_triples()], "<f4")
rt = np.array([R.rec_norm(t) for t in cl.norm_triples()], "<f4")
lines.append(f"det_norm_table sha={sha(dt.tobytes())}")
lines.append(f"rec_norm_table sha={sha(rt.tobytes())}")
lines.append(f"pattern(13,7) sha={sha(cl.pattern(13, 7).tobytes())}")
lines.append(f"pattern(30,48) sha={sha(cl.pattern(30, 48).tobytes())}")

# ---- 1. agreement with the producer, byte for byte ------------------------------------------
prod = subprocess.run([sys.executable, "-I", os.path.join(_here, "lo3_cases.py")],
                      check=True, capture_output=True, text=True).stdout.splitlines()
mine = lines
if prod != mine:
    for a, b in zip(prod, mine):
        if a != b:
            print("PRODUCER:", a)
            print("CHECKER: ", b)
    raise SystemExit(f"producer and checker disagree ({len(prod)} vs {len(mine)} lines)")
print(f"agreement: {len(mine)} canonical lines identical between lo3_cases.py and lo3_check.py")

# ---- 2. every literal in the Rust test occurs in those lines --------------------------------
src = open(sys.argv[1], encoding="utf8").read()
blob = "\n".join(mine)
hexes = set(re.findall(r'"([0-9a-f]{64})"', src))
bits = {"0x" + m.replace("_", "") for m in re.findall(r"0x([0-9a-f]{4}_[0-9a-f]{4})", src)}
missing = sorted(h for h in hexes if h not in blob) + sorted(b for b in bits if b not in blob)
assert not missing, f"literals in the test file not produced by the oracle: {missing}"
print(f"literals: {len(hexes)} sha256 digests and {len(bits)} f32 bit patterns in the test file, all present in the oracle lines")
# Bind the non-digest literals to their case: every `get_pixel(x, y).0, [r, g, b]` must occur on
# an oracle line that carries one of the digests asserted in the same test function, and every
# det/rec case row must match one oracle line in size, digest and spot.
bound = 0
for body in re.split(r"\n#\[test\]", src)[1:]:
    shas = re.findall(r'"([0-9a-f]{64})"', body)
    olines = [l for l in mine if any(h in l for h in shas)]
    for x, y, rgb in re.findall(r"get_pixel\((\d+), (\d+)\)\.0, \[([0-9, ]+)\]", body):
        want = f"px({x},{y})=[{rgb}]"
        assert any(want in l for l in olines), f"{want} not on a line of its test's digests"
        bound += 1
S = r"\s*"  # rustfmt puts each tuple element of a case row on its own line
for w, h, nw, nh, dg, c, y, x, bt in re.findall(rf'\({S}\((\d+), (\d+)\),{S}\((\d+), (\d+)\),{S}"([0-9a-f]{{64}})",{S}\((\d+), (\d+), (\d+)\),{S}0x([0-9a-f_]+),?{S}\)', src):
    want = [f"in={w}x{h} padded={int(w)+32}x{int(h)+32} size={nw}x{nh} ", f"sha={dg}", f"t({c},{y},{x})=0x{bt.replace('_', '')}"]
    assert any(all(p in l for p in want) for l in mine), want
    bound += 1
for w, h, nw, dg, c, y, x, bt in re.findall(rf'\({S}\((\d+), (\d+)\),{S}(\d+),{S}"([0-9a-f]{{64}})",{S}\((\d+), (\d+), (\d+)\),{S}0x([0-9a-f_]+),?{S}\)', src):
    want = [f"in={w}x{h} width={nw} ", f"sha={dg}", f"t({c},{y},{x})=0x{bt.replace('_', '')}"]
    assert any(all(p in l for p in want) for l in mine), want
    bound += 1
assert bound == 42, bound  # 28 pixel spots + 6 det rows + 8 rec rows: a regex that matches nothing must not pass
print(f"bound: {bound} pixel spots and tensor case rows matched to the oracle line of their own case")
produced = set(re.findall(r"sha=([0-9a-f]{64})", blob))
unused = sorted(produced - hexes)
print(f"oracle digests not used by the test file: {len(unused)} {unused}")

# ---- 3. properties the test comments claim --------------------------------------------------
# (a) the clipping case: both passes overshoot [0, 255], and not clipping between them changes
#     the output.
(h0, h1), (v0, v1) = R.pil_unclipped_extremes(cl.pattern(10, 20), 24, 48)
assert h0 < 0 and h1 > 255 and v0 < 0 and v1 > 255, ((h0, h1), (v0, v1))
noclip = R.pil_bicubic_u8(cl.pattern(10, 20), 24, 48, clip_between=False)
assert not np.array_equal(noclip, R.pil_bicubic_u8(cl.pattern(10, 20), 24, 48))
print(f"clip: pil_up first pass range [{h0}, {h1}], second pass [{v0}, {v1}]; "
      f"no clip between passes changes {int((noclip != R.pil_bicubic_u8(cl.pattern(10, 20), 24, 48)).sum())} bytes")
# (b) OpenCV's vertical coefficients are NOT clamped at the borders: clamping them like the
#     horizontal ones changes cv_up's row 0, at px(1,0).
def cv_clamped_vertical(img, w, h):
    sh, sw = img.shape[:2]
    xo, xc = R._cv_axis(sw, w, True)
    yo, yc = R._cv_axis(sh, h, True)
    src = img.astype(np.int64)
    hor = np.zeros((sh, w, 3), np.int64)
    for d, ((s0, s1), (a0, a1)) in enumerate(zip(xo, xc)):
        hor[:, d] = src[:, s0] * a0 + src[:, s1] * a1
    out = np.zeros((h, w, 3), np.int64)
    for d, ((r0, r1), (b0, b1)) in enumerate(zip(yo, yc)):
        out[d] = (((b0 * (hor[r0] >> 4)) >> 16) + ((b1 * (hor[r1] >> 4)) >> 16) + 2) >> 2
    return np.clip(out, 0, 255).astype(np.uint8)
cc = cv_clamped_vertical(cl.pattern(9, 5), 23, 13)
ok = R.cv2_linear_u8(cl.pattern(9, 5), 23, 13)
assert cc[0, 1].tolist() != ok[0, 1].tolist(), (cc[0, 1], ok[0, 1])
print(f"vertical border: cv_up px(1,0) is {ok[0, 1].tolist()}, {cc[0, 1].tolist()} if the vertical coefficients were clamped")
# (c) the tie cases really are ties, and the other rounding gives a different size.
assert 232 * 2.0 / 32 == 14.5 and 40.5 == 48 * 27 / 32 and 18.5 == 48 * 37 / 96
assert 96 * (960 / 640) / 32 == 4.5 and 160 * (960 / 640) / 32 == 7.5
assert 33 * (960 / 2032) / 32 < 0.5
print("ties: 14.5 (det_tie_even), 4.5 (det_cap_tie_even), 7.5 (det_cap_tie_up), 40.5 (rec_tie_even), 18.5 (rec_tie_even_above_min) are exact; det_floor rounds to 0 before the 32 floor")

# ---- 4. optional sweep of the re-implementation against the real libraries ------------------
if "--sweep" in sys.argv:
    n = int(sys.argv[sys.argv.index("--sweep") + 1])
    import cv2
    from PIL import Image
    rnd = random.Random(20261201)
    bad = 0
    for _ in range(n):
        sw, sh = rnd.randint(1, 90), rnd.randint(1, 90)
        w, h = rnd.randint(1, 200), rnd.randint(1, 200)
        a = cl.pattern(sw, sh)
        bad += not np.array_equal(cv2.resize(a, (w, h)), R.cv2_linear_u8(a, w, h))
        bad += not np.array_equal(np.asarray(Image.fromarray(a).resize((w, h), Image.BICUBIC)),
                                  R.pil_bicubic_u8(a, w, h))
        # random content as well as the pattern
        a = np.random.default_rng(rnd.randint(0, 2**32)).integers(0, 256, (sh, sw, 3), dtype=np.uint8)
        bad += not np.array_equal(cv2.resize(a, (w, h)), R.cv2_linear_u8(a, w, h))
        bad += not np.array_equal(np.asarray(Image.fromarray(a).resize((w, h), Image.BICUBIC)),
                                  R.pil_bicubic_u8(a, w, h))
    print(f"sweep: {n} random size pairs x 2 images x 2 resizers = {4 * n} comparisons, {bad} mismatches")
    assert bad == 0
