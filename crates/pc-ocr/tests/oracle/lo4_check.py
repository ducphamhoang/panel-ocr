# CHECKER: the second, independent derivation of every literal in
# crates/pc-ocr/tests/lo4_latin_compose.rs (Latin OCR task LO-4a, spec 16.57). It does NOT import
# OpenCV or Pillow:
#   * line boxes: closed form. A painted, isolated axis-aligned rectangle of bw x bh pixels
#     (bw, bh >= 2) is one contour whose bounding rectangle is the rectangle itself, whose
#     cv2.contourArea is (bw - 1) * (bh - 1) and whose filled mean is the painted value; the box is
#     then the reference's unclip/scale/shift/clamp/truncate formula. The script asserts the
#     preconditions (in bounds, pairwise separated by at least one background pixel, area >= 8,
#     value >= 0.6) instead of tracing anything;
#   * O1 on the integer key (y0 + y1, x0, y0, x1, y1), the line crop and the 6 px rule written out
#     again; the CTC collapse on the class-index lists directly (no argmax); the join;
#   * the detector and recogniser input tensors through lo3_reimpl.py, the LO-3 re-implementation
#     of OpenCV INTER_LINEAR u8 and Pillow BICUBIC that lo3_check.py --sweep validated against the
#     real libraries (6000 comparisons, 0 mismatches, latin_tests_frozen_v02/B_lo3/evidence).
# It requires its canonical lines to equal lo4_cases.py's (read from the producer's stdout, never
# copied in here), and every literal of the Rust test file to be bound to its own case: each
# det_call / rec_call triple to the case line it names, each rectangle list to its case, each
# scripted class sequence to the line its digest identifies, each expected text to a joined text.
#
# Pinned: Python 3.13.18, numpy 2.5.5 (+ opencv-python-headless 5.1.0.95 and Pillow 13.0.0 only in
# the producer subprocess).
# Run: python -I -B lo4_check.py <path to lo4_latin_compose.rs>   (from crates/pc-ocr/tests/oracle)
import hashlib
import importlib.util
import os
import re
import struct
import subprocess
import sys

_here = os.path.dirname(os.path.abspath(__file__))


def _load(name):
    spec = importlib.util.spec_from_file_location(name, os.path.join(_here, name + ".py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


cl = _load("lo4_case_list")
R = _load("lo3_reimpl")
assert "cv2" not in sys.modules and "PIL" not in sys.modules

PAD, LINE_PAD, MIN_SIDE, UNCLIP = 16, 4, 6, 1.5


def sha(b):
    return hashlib.sha256(b).hexdigest()


def f32(v):
    return struct.unpack("<f", struct.pack("<f", v))[0]


raw = open(os.path.join(_here, "..", "..", "assets", "ppocrv5_latin_dict.txt"), "rb").read().decode("utf-8")
entries = raw[:-1].split("\n") if raw.endswith("\n") else raw.split("\n")
SYMBOLS = [None] + entries + [" "]                      # index 0 is the blank, never emitted
assert len(SYMBOLS) == 838
for name, i in cl.CLASS.items():
    assert SYMBOLS[i] == {"blank": None, "space": " "}.get(name, name), (name, i)


def box_of_rect(rect, nw, nh, pw, ph, W0, H0):
    x0, y0, x1, y1 = rect
    bw, bh = x1 - x0, y1 - y0
    fx, fy = pw / nw, ph / nh
    d = (bw * bh) * UNCLIP / (2 * (bw + bh))
    return (int(max(0, (x0 - d) * fx - PAD)), int(max(0, (y0 - d) * fy - PAD)),
            int(min(W0, (x0 + bw + d) * fx - PAD)), int(min(H0, (y0 + bh + d) * fy - PAD)))


def preconditions(rects, nw, nh):
    for r in rects:
        x0, y0, x1, y1 = r
        assert 0 <= x0 and x1 <= nw and 0 <= y0 and y1 <= nh, r
        assert x1 - x0 >= 2 and y1 - y0 >= 2 and (x1 - x0 - 1) * (y1 - y0 - 1) >= 8, r
    for i, a in enumerate(rects):
        for b in rects[i + 1:]:
            assert a[2] < b[0] or b[2] < a[0] or a[3] < b[1] or b[3] < a[1], (a, b)  # 8-separated
    assert f32(cl.MAP_VALUE) > f32(0.3) and f32(cl.MAP_VALUE) >= f32(0.6)


def o1(boxes):
    return sorted(boxes, key=lambda b: (b[1] + b[3], b[0], b[1], b[2], b[3]))


def crop_rect(b, W, H):
    x0, y0 = max(0, b[0] - LINE_PAD), max(0, b[1] - LINE_PAD)
    x1, y1 = min(W, b[2] + LINE_PAD), min(H, b[3] + LINE_PAD)
    return (x0, y0, x1 - x0, y1 - y0) if x1 - x0 >= MIN_SIDE and y1 - y0 >= MIN_SIDE else None


def ctc(names):
    out, prev = [], None
    for n in names:
        i = cl.CLASS[n]
        if i != prev and SYMBOLS[i] is not None:
            out.append(SYMBOLS[i])
        prev = i
    return "".join(out)


def join(texts):
    kept = [t.strip() for t in texts]
    return " ".join(t for t in kept if t)


lines, info, case_rects = [], {}, {}
for label, (W0, H0), rects in cl.CASES:
    rgb = cl.pattern(W0, H0)
    t, nw, nh, pw, ph = R.det_tensor(rgb)
    lines.append(f"{label} crop={W0}x{H0} padded={pw}x{ph} det={nw}x{nh} det_len={t.size} det_sha={sha(t.tobytes())}")
    preconditions(rects, nw, nh)
    boxes = [box_of_rect(r, nw, nh, pw, ph, W0, H0) for r in rects]
    kept = []
    for b in o1(boxes):
        rect = crop_rect(b, W0, H0)
        if rect is None:
            lines.append(f"{label} box={b} dropped (line crop under 6 px)")
            continue
        x, y, w, h = rect
        rt, rw = R.rec_tensor(rgb[y:y + h, x:x + w].copy())
        kept.append((b, rect, sha(rt.tobytes()), rw, rt.size))
        lines.append(f"{label} box={b} rect={rect} rec_width={rw} rec_len={rt.size} rec_sha={kept[-1][2]}")
    info[label] = dict(boxes=boxes, kept=kept, size=(W0, H0), det=(nw, nh, pw, ph), rects=rects)
    case_rects[label] = rects

# the order claims of case "three" that need no tracer: raster discovery order (top row, then left
# column of each rectangle) and painting order both differ from O1
th = info["three"]
by_rect = dict(zip(th["rects"], th["boxes"]))
raster = [by_rect[r] for r in sorted(th["rects"], key=lambda r: (r[1], r[0]))]
paint = [by_rect[r] for r in th["rects"]]
o1_three = o1(th["boxes"])
assert raster != o1_three and paint != o1_three
three_claims = [f"raster_order={raster}", f"paint_order={paint}", f"o1={o1_three}"]

# case "clamped_centre": the boxes with the far edges clamped to the padded size, and their order
cc = info["clamped_centre"]
nw, nh, pw, ph = cc["det"]
loose = o1([box_of_rect(r, nw, nh, pw, ph, pw, ph) for r in cc["rects"]])
assert [b[0] for b in loose] != [b[0] for b in o1(cc["boxes"])]
lines.append(f"clamped_centre unclamped_boxes={loose} o1_unclamped_x0={[b[0] for b in loose]}")

texts = {}
for case, script in [("one", "one"), ("three", "three_order"), ("three", "three_join"),
                     ("borders", "borders"), ("under6", "under6"), ("clamped_centre", "clamped_centre")]:
    seqs = cl.SCRIPTS[script]
    assert len(seqs) == len(info[case]["kept"])
    rawt = [ctc(s) for s in seqs]
    texts[script] = join(rawt)
    lines.append(f"text {script} lines={rawt!r} joined={texts[script]!r} plain_join={' '.join(rawt)!r}")

# ---- 1. the producer's lines, byte for byte -------------------------------------------------------
prod = subprocess.run([sys.executable, "-I", "-B", os.path.join(_here, "lo4_cases.py")],
                      capture_output=True, text=True, check=True).stdout.splitlines()
tracer_line = [l for l in prod if l.startswith("three tracer_order=")]
assert len(tracer_line) == 1 and all(c in tracer_line[0] for c in three_claims), tracer_line
prod_rest = [l for l in prod if not l.startswith("three tracer_order=")]
assert prod_rest == lines, [x for x in zip(prod_rest, lines) if x[0] != x[1]][:3] or (len(prod_rest), len(lines))
print(f"canonical lines identical: {len(lines)} (+1 tracer-order line checked on its 3 tracer-free claims)")

# ---- 2. every literal of the test file bound to its own case --------------------------------------
src = open(sys.argv[1], encoding="utf8").read()
const_pairs = re.findall(r'const (\w+): &str =\s*"([0-9a-f]{64})";', src)
consts = dict(const_pairs)
assert len(consts) == len(const_pairs) == 9, const_pairs                # names are unique
classes = {k: int(v) for k, v in re.findall(r"const (\w+): usize = (\d+);", src)}
assert classes.pop("N") == 838
names = {"BLANK": "blank", "DIGIT_0": "0", "UPPER_A": "A", "UPPER_L": "L", "LOWER_B": "b",
         "LOWER_C": "c", "LOWER_D": "d", "LOWER_X": "x", "LOWER_Y": "y", "SPACE": "space"}
assert set(classes) == set(names), set(classes) ^ set(names)
for k, v in classes.items():
    assert cl.CLASS[names[k]] == v, k
assert re.search(r"const MAP_VALUE: f32 = 0\.9;", src) and cl.MAP_VALUE == 0.9
assert "(x * x + 3 * y * y + x * y + 7 * x + 13 * y + 29 * c) % 256" in src
all_hex = set(re.findall(r"[0-9a-f]{64}", src))
bound = set()

det_calls = re.findall(r"det_call\(\s*(\d+),\s*(\d+),\s*(\d+),\s*\"([0-9a-f]{64})\"", src)
assert len(det_calls) == 3, det_calls
for w, h, n, hx in det_calls:
    assert any(f"det={w}x{h} det_len={n} det_sha={hx}" in l for l in lines), (w, h, n, hx)
    bound.add(hx)

rec_calls = re.findall(r"rec_call\((\d+), (\d+), (\w+)\)", src)
assert len(rec_calls) == 9, rec_calls
sha_line = {}
for w, n, name in rec_calls:
    hx = consts[name]
    hit = [l for l in lines if f"rec_width={w} rec_len={n} rec_sha={hx}" in l]
    assert len(hit) == 1, (w, n, name)
    sha_line[hx] = hit[0]
    bound.add(hx)
assert all_hex == bound, all_hex ^ bound

# rectangle lists: each must be the rectangles of one case, in the same (painting) order
def rect_lists(s):
    out = []
    for m in re.finditer(r"\[\[(\d+), (\d+), (\d+), (\d+)\](?:, \[(\d+), (\d+), (\d+), (\d+)\])*\]", s):
        nums = list(map(int, re.findall(r"\d+", m.group(0))))
        out.append([tuple(nums[i:i + 4]) for i in range(0, len(nums), 4)])
    return out
lists = rect_lists(src)
assert len(lists) == 6, lists
for rl in lists:
    assert any(rl == rs for rs in case_rects.values()), rl
assert set(map(tuple, map(tuple, lists))) == {tuple(case_rects[c]) for c in
                                              ("one", "three", "borders", "under6", "short", "clamped_centre")}
assert re.search(r"const ONE: \(u32, u32\) = \(120, 24\);", src) and dict((c[0], c[1]) for c in cl.CASES)["one"] == (120, 24)
assert re.search(r"const THREE: \(u32, u32\) = \(64, 48\);", src) and dict((c[0], c[1]) for c in cl.CASES)["three"] == (64, 48)
for w, h, rl in [(80, 40, "[[120, 90, 215, 120], [24, 28, 86, 52]]"), (64, 32, "[[60, 60, 150, 76], [0, 50, 20, 70]]"),
                 (40, 5, "[[20, 24, 100, 40]]"), (80, 40, "[[130, 96, 200, 104], [40, 90, 100, 124]]")]:
    # the rectangles and the crop size of each inline case occur in the same test function
    fn = [f for f in src.split("#[test]") if rl in f]
    assert len(fn) == 1 and f"pattern({w}, {h})" in fn[0], (w, h, rl)
assert "(1000, 100)" in src and dict((c[0], c[1]) for c in cl.CASES)["capped"] == (1000, 100)

# scripted class sequences keyed by digest: each must be the script line of the line it names
n_scripted = 0
for m in re.finditer(r"Key::Input\((\w+)\),\s*RecReply::Classes\(vec!\[([\w, ]*)\]\)", src):
    hx = consts[m.group(1)]
    seq = [names[c.strip()] for c in m.group(2).split(",") if c.strip()]
    line = sha_line[hx]
    case = line.split()[0]
    pos = [l for l in lines if l.startswith(case + " box=") and "rec_sha=" in l].index(line)
    ok = [s for s, seqs in cl.SCRIPTS.items() if (s == case or s.startswith(case + "_"))
          and len(seqs) == len(info[case]["kept"]) and seqs[pos] == seq]
    assert ok, (m.group(1), seq)
    n_scripted += 1

# expected texts: each must be a joined text of the oracle, or "" for a case with no recognised line
# expected texts, each bound to the case of its own test function: the case is named by the
# rectangle list the function's detector paints (an empty list: no line, so the text must be "")
case_of_list = {tuple(r): c for c, r in case_rects.items() if r}
case_of_list[("ONE_RECTS",)] = "one"; case_of_list[("THREE_RECTS",)] = "three"
n_texts = 0
chunks = [c.split("\n// ------")[0].split("\nfn one_control")[0] for c in src.split("#[test]")[1:]]
chunks.append(src[src.index("fn one_control"):src.index("#[test]", src.index("fn one_control"))])
for chunk in chunks:
    want = re.findall(r'assert_eq!\(out\.unwrap\(\), "([^"]*)"[,)]', chunk) + \
        (["Lx"] if "fn one_control" in chunk else [])
    if not want:
        continue
    m = re.search(r"detector\(&(\[\]|\[\[.*?\]\]|ONE_RECTS|THREE_RECTS), ", chunk)
    key = (m.group(1),) if m.group(1) in ("ONE_RECTS", "THREE_RECTS") else \
        tuple(tuple(map(int, q)) for q in re.findall(r"\[(\d+), (\d+), (\d+), (\d+)\]", m.group(1)))
    case = case_of_list.get(key)
    assert key == () or case is not None, key
    if key == ():
        allowed = {""}
    elif not info[case]["kept"]:
        allowed = {""}
    else:
        allowed = {texts[sc] for sc in texts if sc == case or sc.startswith(case + "_")}
    for t in want:
        assert t in allowed, (t, case, allowed)
        n_texts += 1
assert len(re.findall(r'assert_eq!\(one_control\(\), "Lx"\);', src)) == 6 and texts["one"] == "Lx"
assert n_scripted == 12 and n_texts == 9, (n_scripted, n_texts)
print(f"literals bound: {len(det_calls)} det_call, {len(rec_calls)} rec_call, {len(all_hex)} distinct digests, "
      f"{len(lists)} rectangle lists, {len(classes)} class constants, {n_scripted} digest-keyed scripts, "
      f"{n_texts} expected texts")
