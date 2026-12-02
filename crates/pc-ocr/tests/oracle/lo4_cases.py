# PRODUCER of every literal in crates/pc-ocr/tests/lo4_latin_compose.rs (Latin OCR task LO-4a,
# spec 16.57 items 1, 3 and 7): one box crop end to end with a scripted detector map and scripted
# recogniser class sequences, computed by the REFERENCE code:
#   * the detector input: the first lines of `detect()` of
#     docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/order/ocr_order.py, copied token
#     for token up to the session input (as lo3_cases.py does);
#   * the scripted map replaces the session output `pm` (same shape nh x nw, float32);
#   * the DB post-processing, O1, line crop and join are those of ref.py (this directory): the
#     axis branch of `detect()` and the O1 lines of `run_variant(rgb, "O1")` with exactly the four
#     differences ratified in spec 16.57 item 7 applied;
#   * the recogniser input and the CTC decode: `rec_text()`, copied token for token, with the
#     scripted one-hot scores in place of the session output.
# Besides printing, it ASSERTS each property a test claims of its case (which boxes are kept,
# which are dropped and why, that O1 differs from both tracer orders, that clamping happens, that
# each rec digest moves when the crop rectangle moves by one pixel or the padding changes).
# The second, independent derivation is lo4_check.py (no OpenCV or Pillow).
#
# Pinned: Python 3.13.18, opencv-python-headless 5.1.0.95 (cv2 5.1.0), numpy 2.5.5, Pillow 13.0.0.
# Run: python -I -B lo4_cases.py   (from crates/pc-ocr/tests/oracle; inputs and ref.py are loaded
# by path from this directory, the dictionary from ../../assets)
import hashlib
import importlib.util
import os
import sys

import cv2
import numpy as np
import PIL
from PIL import Image

assert sys.version_info[:3] == (3, 13, 18), sys.version
assert cv2.__version__ == "5.1.0", cv2.__version__
assert np.__version__ == "2.5.5", np.__version__
assert PIL.__version__ == "13.0.0", PIL.__version__

_here = os.path.dirname(os.path.abspath(__file__))


def _load(name):
    spec = importlib.util.spec_from_file_location(name, os.path.join(_here, name + ".py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


cl = _load("lo4_case_list")
ref = _load("ref")

# ---- reference code (ocr_order.py lines 10-11, 13-22 and 23-28) --------------------------------
ch = open(os.path.join(_here, "..", "..", "assets", "ppocrv5_latin_dict.txt"), encoding="utf8").read().split("\n"); ch = ch[:-1] if ch[-1] == "" else ch
CHARSET = ["<blank>"] + ch + [" "]
P = dict(scale=2.0, unclip=1.5, db_thresh=0.3, box_thresh=0.6)
MEAN = np.array([0.485, 0.456, 0.406], "float32"); STD = np.array([0.229, 0.224, 0.225], "float32")


def rec_input(line_rgb):
    h, w = line_rgb.shape[:2]; nw = max(16, int(round(48 * w / h)))
    a = np.asarray(Image.fromarray(line_rgb).resize((nw, 48), Image.BICUBIC)).astype("float32")[:, :, ::-1] / 255.0
    return (((a - 0.5) / 0.5).transpose(2, 0, 1)[None]).astype("float32"), nw


def rec_decode(out):
    idx = out.argmax(1); res = []; prev = -1
    for i in idx:
        if i != prev and i != 0: res.append(CHARSET[i])
        prev = i
    return "".join(res)


def det_input(rgb):
    H0, W0 = rgb.shape[:2]; pd = np.pad(rgb, ((16, 16), (16, 16), (0, 0)), constant_values=255); h, w = pd.shape[:2]; sc = min(P["scale"], 960 / max(h, w))
    nh = max(32, int(round(h * sc / 32)) * 32); nw = max(32, int(round(w * sc / 32)) * 32)
    a = (cv2.resize(pd, (nw, nh))[:, :, ::-1].astype("float32") / 255.0 - MEAN) / STD
    return a.transpose(2, 0, 1)[None].astype("float32"), nw, nh, w, h
# ---------------------------------------------------------------------------------------------


def sha(b):
    return hashlib.sha256(b).hexdigest()


def f32sha(t):
    return sha(np.ascontiguousarray(t).astype("<f4").tobytes())


def paint(nw, nh, rects):
    pm = np.zeros((nh, nw), np.float32)
    for x0, y0, x1, y1 in rects:
        assert 0 <= x0 < x1 <= nw and 0 <= y0 < y1 <= nh, (x0, y0, x1, y1, nw, nh)
        pm[y0:y1, x0:x1] = np.float32(cl.MAP_VALUE)
    return pm


def one_hot(names):
    out = np.zeros((len(names), len(CHARSET)), np.float32)
    for t, n in enumerate(names):
        out[t, cl.CLASS[n]] = 1.0
    return out


def crop_sha(rgb, rect):
    x, y, w, h = rect
    t, nw = rec_input(np.ascontiguousarray(rgb[y:y + h, x:x + w]))
    return f32sha(t), nw, t.size


# Class indices: each name is the symbol at that index of the reference CHARSET.
assert len(CHARSET) == 838
for name, i in cl.CLASS.items():
    want = {"blank": "<blank>", "space": " "}.get(name, name)
    assert CHARSET[i] == want, (name, i, CHARSET[i])

lines = []
case_rects = {label: (size, rects) for label, size, rects in cl.CASES}
results = {}
for label, (W0, H0), rects in cl.CASES:
    rgb = cl.pattern(W0, H0)
    t, nw, nh, pw, ph = det_input(rgb)
    assert t.shape == (1, 3, nh, nw)
    lines.append(f"{label} crop={W0}x{H0} padded={pw}x{ph} det={nw}x{nh} det_len={t.size} det_sha={f32sha(t)}")
    pm = paint(nw, nh, rects)
    table = ref.contour_table(pm)
    assert all(r["fate"] == "kept" for r in table), (label, table)       # every painted rect is a kept line
    assert len(table) == len(rects), label                                 # and nothing else is
    boxes = ref.axis_boxes(pm, pw, ph, W0, H0)                             # tracer (OpenCV) order
    order = ref.o1(boxes)
    # the order a raster-scanning tracer discovers rectangles in: by top row, then left column
    raster = [b for _, b in sorted(zip([(r[1], r[0]) for r in rects], [None] * len(rects)))]
    kept, dropped = [], []
    for b in order:
        rect = ref.crop_rect(b, W0, H0)
        if rect is None:
            dropped.append(b)
            lines.append(f"{label} box={b} dropped (line crop under 6 px)")
            continue
        s, rw, n = crop_sha(rgb, rect)
        kept.append((b, rect, s, rw, n))
        lines.append(f"{label} box={b} rect={rect} rec_width={rw} rec_len={n} rec_sha={s}")
    results[label] = dict(rgb=rgb, boxes=boxes, order=order, kept=kept, dropped=dropped, size=(W0, H0),
                          det=(nw, nh))

    # The digest of every kept line pins its rectangle: moving any edge by one pixel, padding by 3
    # or 5 instead of 4, or reading the whole crop all give a different digest.
    for b, (x, y, w, h), s, _, _ in kept:
        alts = []
        for dx0, dy0, dx1, dy1 in [(-1, 0, 0, 0), (1, 0, 0, 0), (0, -1, 0, 0), (0, 1, 0, 0),
                                   (0, 0, -1, 0), (0, 0, 1, 0), (0, 0, 0, -1), (0, 0, 0, 1)]:
            r = (x + dx0, y + dy0, w - dx0 + dx1, h - dy0 + dy1)
            if r[0] >= 0 and r[1] >= 0 and r[0] + r[2] <= W0 and r[1] + r[3] <= H0 and r[2] >= 1 and r[3] >= 1:
                alts.append(r)
        for pad in (3, 5):
            x0 = max(0, b[0] - pad); y0 = max(0, b[1] - pad); x1 = min(W0, b[2] + pad); y1 = min(H0, b[3] + pad)
            if (x0, y0, x1 - x0, y1 - y0) != (x, y, w, h):
                alts.append((x0, y0, x1 - x0, y1 - y0))
        alts.append((0, 0, W0, H0))
        for r in alts:
            assert crop_sha(rgb, r)[0] != s, (label, b, r)

# ---- case-specific claims ---------------------------------------------------------------------
three = results["three"]
assert len(three["kept"]) == 3 and not three["dropped"]
assert three["order"] != three["boxes"], "O1 must differ from OpenCV's returned order"
r3 = case_rects["three"][1]


# map each painted rect to its box: the box whose centre lies inside the rect, in map coordinates
def box_of(res, rect):
    (W0, H0), (nw, nh) = res["size"], res["det"]
    pw, ph = W0 + 32, H0 + 32
    hits = [b for b in res["boxes"]
            if rect[0] <= ((b[0] + b[2]) / 2 + 16) * nw / pw < rect[2] and rect[1] <= ((b[1] + b[3]) / 2 + 16) * nh / ph < rect[3]]
    assert len(hits) == 1, (rect, hits)
    return hits[0]
raster_order = [box_of(three, r) for r in sorted(r3, key=lambda r: (r[1], r[0]))]
paint_order = [box_of(three, r) for r in r3]
assert three["order"] != raster_order, "O1 must differ from raster discovery order"
assert three["order"] != paint_order, "O1 must differ from the painting order"
lines.append(f"three tracer_order={three['boxes']} raster_order={raster_order} paint_order={paint_order} o1={three['order']}")

borders = results["borders"]
assert len(borders["kept"]) == 2 and not borders["dropped"]
W0, H0 = borders["size"]
tl, br = borders["kept"][0], borders["kept"][1]
assert tl[0][0] - 4 < 0 and tl[0][1] - 4 < 0 and tl[1][:2] == (0, 0), "top-left line is clamped at x=0 and y=0"
assert br[0][2] + 4 > W0 and br[0][3] + 4 > H0, "bottom-right line is clamped at the far edges"
assert br[1][0] + br[1][2] == W0 and br[1][1] + br[1][3] == H0
# the box itself is clamped by the DB step too (far edges at the crop size)
assert br[0][2] == W0 and br[0][3] == H0, br[0]

u6 = results["under6"]
assert len(u6["kept"]) == 1 and len(u6["dropped"]) == 1
db = u6["dropped"][0]
W0, H0 = u6["size"]
assert min(W0, db[2] + 4) - max(0, db[0] - 4) < 6, db                   # under 6 px wide
assert min(H0, db[3] + 4) - max(0, db[1] - 4) >= 6, db                  # but not under 6 px tall
# the measured script (numpy slice, which wraps a negative end) skips it too
assert ref.numpy_crop_rect(db, *u6["size"]) is None

short = results["short"]
assert len(short["boxes"]) == 1 and not short["kept"] and len(short["dropped"]) == 1
sb = short["dropped"][0]
assert min(short["size"][1], sb[3] + 4) - max(0, sb[1] - 4) < 6        # under 6 px tall
assert min(short["size"][0], sb[2] + 4) - max(0, sb[0] - 4) >= 6       # but not under 6 px wide
assert ref.numpy_crop_rect(sb, *short["size"]) is None

cc = results["clamped_centre"]
assert len(cc["kept"]) == 2 and not cc["dropped"]
W0, H0 = cc["size"]; nw, nh = cc["det"]
# the same map with the far edges clamped to the PADDED size instead of the crop size
loose = ref.axis_boxes(paint(nw, nh, case_rects["clamped_centre"][1]), W0 + 32, H0 + 32, W0 + 32, H0 + 32)
assert sorted(b[0] for b in loose) == sorted(b[0] for b in cc["boxes"])     # x0 identifies a line
first = cc["order"][0]
assert first[3] == H0 and [b for b in loose if b[0] == first[0]][0][3] > H0  # clamped by the DB step
assert [b[0] for b in ref.o1(loose)] != [b[0] for b in cc["order"]]          # and that decides O1
lines.append(f"clamped_centre unclamped_boxes={ref.o1(loose)} o1_unclamped_x0={[b[0] for b in ref.o1(loose)]}")

for label in ("empty", "capped"):
    assert results[label]["boxes"] == []
assert results["capped"]["det"][0] == 960                               # the 960 cap applied
assert 2 * (results["capped"]["size"][0] + 32) > 960

# no case needs the numpy wrap-around (spec 16.57 item 7(a)): reference crops == port crops
for label, res in results.items():
    for b, rect, _, _, _ in res["kept"]:
        assert ref.numpy_crop_rect(b, *res["size"]) == rect, (label, b)

# ---- texts ------------------------------------------------------------------------------------
def text(case, script):
    res = results[case]; seqs = cl.SCRIPTS[script]
    assert len(seqs) == len(res["kept"])
    raw = [rec_decode(one_hot(s)) for s in seqs]
    return raw, ref.join_lines(raw), " ".join(raw)


for case, script in [("one", "one"), ("three", "three_order"), ("three", "three_join"),
                     ("borders", "borders"), ("under6", "under6"), ("clamped_centre", "clamped_centre")]:
    raw, joined, plain = text(case, script)
    lines.append(f"text {script} lines={raw!r} joined={joined!r} plain_join={plain!r}")

raw, joined, plain = text("three", "three_join")
assert joined != plain and "" in [r.strip() for r in raw]               # trim and drop both matter
assert joined.count("  ") == 0 and " " in joined

print("\n".join(lines))
