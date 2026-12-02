# PRODUCER of every literal in crates/pc-ocr/tests/lo3_latin_preprocess.rs (Latin OCR task LO-3,
# spec §16.57 items 1, 3 and 5). It calls OpenCV, Pillow and numpy exactly as the measured
# reference does: `det_tensor` and `rec_tensor` below are the first lines of `detect()` and of
# `rec_text()` of docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/order/ocr_order.py,
# copied token for token up to the ONNX session input.
# The second, independent derivation of the same literals is lo3_check.py (no OpenCV/Pillow).
#
# Pinned: Python 3.13.18, opencv-python-headless 5.1.0.95 (x86_64 wheel, IPP HAL present; the
# HAL does not take 8-bit INTER_LINEAR, resize_ipp.cpp impl table), numpy 2.5.5, Pillow 13.0.0.
# Run: python -I lo3_cases.py   (from this directory; the case list is loaded by path)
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
_spec = importlib.util.spec_from_file_location("cl", os.path.join(_here, "lo3_case_list.py"))
cl = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(cl)

# ---- reference code (ocr_order.py, lines 13-17 and 23-28, up to the session input) ----------
P = dict(scale=2.0, unclip=1.5, db_thresh=0.3, box_thresh=0.6)
MEAN = np.array([0.485, 0.456, 0.406], "float32"); STD = np.array([0.229, 0.224, 0.225], "float32")


def rec_tensor(line_rgb):
    h, w = line_rgb.shape[:2]; nw = max(16, int(round(48 * w / h)))
    a = np.asarray(Image.fromarray(line_rgb).resize((nw, 48), Image.BICUBIC)).astype("float32")[:, :, ::-1] / 255.0
    return (((a - 0.5) / 0.5).transpose(2, 0, 1)[None]).astype("float32"), nw


def det_tensor(rgb):
    H0, W0 = rgb.shape[:2]; pd = np.pad(rgb, ((16, 16), (16, 16), (0, 0)), constant_values=255); h, w = pd.shape[:2]; sc = min(P["scale"], 960 / max(h, w))
    nh = max(32, int(round(h * sc / 32)) * 32); nw = max(32, int(round(w * sc / 32)) * 32)
    a = (cv2.resize(pd, (nw, nh))[:, :, ::-1].astype("float32") / 255.0 - MEAN) / STD
    return a.transpose(2, 0, 1)[None].astype("float32"), nw, nh, w, h
# ---------------------------------------------------------------------------------------------


def sha(b):
    return hashlib.sha256(b).hexdigest()


def f32hex(v):
    return "0x%08x" % int(np.float32(v).view(np.uint32))


def u8_line(label, out, spots):
    h, w = out.shape[:2]
    px = " ".join(f"px({x},{y})={out[y, x].tolist()}" for x, y in spots)
    return f"{label} size={w}x{h} sha={sha(np.ascontiguousarray(out).tobytes())} {px}"


def pil(a, w, h):
    return np.asarray(Image.fromarray(a).resize((w, h), Image.BICUBIC))


# The pass order each two-axis case must show ("either": both orders give the same bytes).
ORDER = {"pil_up": "horizontal_first", "pil_down": "horizontal_first",
         "pil_vertical_first": "vertical_first", "pil_down_vertical_first": "vertical_first",
         "pil_one_by_one": "either",
         # height shrink exactly twice the width's (152 = 2 * 76): still horizontal first
         "pil_twice_boundary": "horizontal_first",
         # height shrink between once and twice the width's (61 < 102 <= 122)
         "pil_between_once_and_twice": "horizontal_first"}

lines = []
for label, (sw, sh), (w, h), spots in cl.CV2_CASES:
    a = cl.pattern(sw, sh)
    out = cv2.resize(a, (w, h))  # INTER_LINEAR is the default, as in detect()
    if (sw, sh) == (w, h):
        assert np.array_equal(out, a), label
    lines.append(u8_line(label, out, spots))

for label, (sw, sh), (w, h), spots in cl.PIL_CASES:
    a = cl.pattern(sw, sh)
    out = pil(a, w, h)
    if (sw, sh) == (w, h):
        assert np.array_equal(out, a), label
    if sw != w and sh != h:
        # Pass order, shown with Pillow alone: a one-axis resize runs exactly one pass, so
        # resizing one axis then the other reproduces one of the two orders.
        hf = np.array_equal(out, pil(pil(a, w, sh), w, h))
        vf = np.array_equal(out, pil(pil(a, sw, h), w, h))
        assert hf or vf, label
        order = "either" if hf and vf else ("horizontal_first" if hf else "vertical_first")
        assert order == ORDER[label], (label, order)
        lines.append(f"{label} order={order}")
    lines.append(u8_line(label, out, spots))

# The clipping case: both bounds are reached in the output (lo3_check.py shows the overshoot).
up = pil(cl.pattern(10, 20), 24, 48)
assert up.min() == 0 and up.max() == 255

for label, (w, h), spots in cl.DET_CASES:
    t, nw, nh, pw, ph = det_tensor(cl.pattern(w, h))
    t = np.ascontiguousarray(t)
    assert t.dtype == np.float32 and t.shape == (1, 3, nh, nw)
    sp = " ".join(f"t({c},{y},{x})={f32hex(t[0, c, y, x])}" for c, y, x in spots)
    lines.append(f"{label} in={w}x{h} padded={pw}x{ph} size={nw}x{nh} len={t.size} "
                 f"sha={sha(t.astype('<f4').tobytes())} {sp}")

for label, (w, h), spots in cl.REC_CASES:
    t, nw = rec_tensor(cl.pattern(w, h))
    t = np.ascontiguousarray(t)
    assert t.dtype == np.float32 and t.shape == (1, 3, 48, nw)
    sp = " ".join(f"t({c},{y},{x})={f32hex(t[0, c, y, x])}" for c, y, x in spots)
    lines.append(f"{label} in={w}x{h} width={nw} len={t.size} sha={sha(t.astype('<f4').tobytes())} {sp}")

# Normalisations, written exactly as the reference writes them, on a 1 x N x 3 image.
px = np.array([[[255, 128, 0]]], np.uint8)
d = (px[:, :, ::-1].astype("float32") / 255.0 - MEAN) / STD
r = ((px.astype("float32")[:, :, ::-1] / 255.0) - 0.5) / 0.5
lines.append("det_norm(255,128,0) BGR=" + ",".join(f32hex(v) for v in d[0, 0]))
lines.append("rec_norm(255,128,0) BGR=" + ",".join(f32hex(v) for v in r[0, 0]))
tri = np.array([cl.norm_triples()], np.uint8)
dt = ((tri[:, :, ::-1].astype("float32") / 255.0 - MEAN) / STD).astype("<f4")
rt = (((tri[:, :, ::-1].astype("float32") / 255.0) - 0.5) / 0.5).astype("<f4")
assert dt.dtype == np.float32 and rt.dtype == np.float32
lines.append(f"det_norm_table sha={sha(dt.tobytes())}")
lines.append(f"rec_norm_table sha={sha(rt.tobytes())}")
lines.append(f"pattern(13,7) sha={sha(cl.pattern(13, 7).tobytes())}")
lines.append(f"pattern(30,48) sha={sha(cl.pattern(30, 48).tobytes())}")

print("\n".join(lines))
