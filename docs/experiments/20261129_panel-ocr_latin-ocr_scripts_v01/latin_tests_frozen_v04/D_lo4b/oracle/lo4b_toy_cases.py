# PRODUCER of the toy end-to-end literals in crates/pc-ocr/tests/lo4b_latin_engine.rs (Latin OCR
# task LO-4b, spec 16.57 items 1 and 3): box crops drawn from coloured blocks, read by the
# REFERENCE pipeline with the toy models (data/lo4b/det_ok.onnx, rec_ok.onnx, written and checked
# by lo4b_toy_models.py) run by onnxruntime in place of the two real sessions:
#   * the detector input: the first lines of `detect()` of
#     docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/order/ocr_order.py, token for
#     token (as lo4_cases.py of LO-4a does), then `DET.run` with the toy detector;
#   * the DB post-processing, O1, line crop and join: ref.py of latin_tests_frozen_v01 (the axis
#     branch of `detect()` and the O1 lines of `run_variant(rgb, "O1")` with the four differences
#     of spec 16.57 item 7);
#   * `rec_text()`, token for token, with the toy recogniser as `REC`.
# Nothing is read from the Rust code. Besides the literals it ASSERTS the margins that make an
# exact text comparison across two onnxruntime builds safe: no detector-map value within 1e-4 of
# the 0.3 threshold, no kept-or-dropped box score within 1e-3 of 0.6, no contour area within 0.25
# of 8, and on every recogniser time step a gap of at least 1e-2 between the best and the second
# score. It also asserts the text each crop was drawn to produce (black 'L', red 'a', green 't',
# blue 'i'), so a toy model that silently changed would fail here.
#
# Pinned: Python 3.13.18, opencv-python-headless 5.1.0.95, numpy 2.5.5, Pillow 13.0.0,
# onnxruntime 1.32.0. Run: python -I -B lo4b_toy_cases.py  (from crates/pc-ocr/tests/oracle; the
# models are read from ../data/lo4b, ref.py and the dictionary by path)
import hashlib
import importlib.util
import os
import sys

import cv2
import numpy as np
import onnxruntime as ort
import PIL
from PIL import Image

assert sys.version_info[:3] == (3, 13, 18), sys.version
assert cv2.__version__ == "5.1.0", cv2.__version__
assert np.__version__ == "2.5.5", np.__version__
assert PIL.__version__ == "13.0.0", PIL.__version__
assert ort.__version__ == "1.32.0", ort.__version__

_here = os.path.dirname(os.path.abspath(__file__))
DATA = os.path.join(_here, "..", "data", "lo4b")


def _load(name):
    spec = importlib.util.spec_from_file_location(name, os.path.join(_here, name + ".py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


ref = _load("ref")
cl = _load("lo4b_case_list")

# the toy models must be the bytes lo4b_toy_models.py wrote and checked
for fname, digest in cl.TOY_SHA256.items():
    with open(os.path.join(DATA, fname), "rb") as f:
        assert hashlib.sha256(f.read()).hexdigest() == digest, fname

S = lambda p: ort.InferenceSession(p, providers=["CPUExecutionProvider"])
DET, REC = S(os.path.join(DATA, "det_ok.onnx")), S(os.path.join(DATA, "rec_ok.onnx"))

# ---- reference code (ocr_order.py lines 10-11, 13-22, 23-28), toy sessions -----------------------
ch = open(os.path.join(_here, "..", "..", "assets", "ppocrv5_latin_dict.txt"), encoding="utf8").read().split("\n"); ch = ch[:-1] if ch[-1] == "" else ch
CHARSET = ["<blank>"] + ch + [" "]
P = dict(scale=2.0, unclip=1.5, db_thresh=0.3, box_thresh=0.6)
MEAN = np.array([0.485, 0.456, 0.406], "float32"); STD = np.array([0.229, 0.224, 0.225], "float32")
MARGINS = []


def rec_text(line_rgb):
    h, w = line_rgb.shape[:2]; nw = max(16, int(round(48 * w / h)))
    a = np.asarray(Image.fromarray(line_rgb).resize((nw, 48), Image.BICUBIC)).astype("float32")[:, :, ::-1] / 255.0
    out = REC.run(None, {"x": (((a - 0.5) / 0.5).transpose(2, 0, 1)[None]).astype("float32")})[0][0]
    top2 = np.sort(out, axis=1)[:, -2:]; MARGINS.append(float((top2[:, 1] - top2[:, 0]).min()))
    assert out.shape == (nw, 838), out.shape
    idx = out.argmax(1); res = []; prev = -1
    for i in idx:
        if i != prev and i != 0: res.append(CHARSET[i])
        prev = i
    return "".join(res)


def det_map(rgb):
    H0, W0 = rgb.shape[:2]; pd = np.pad(rgb, ((16, 16), (16, 16), (0, 0)), constant_values=255); h, w = pd.shape[:2]; sc = min(P["scale"], 960 / max(h, w))
    nh = max(32, int(round(h * sc / 32)) * 32); nw = max(32, int(round(w * sc / 32)) * 32)
    a = (cv2.resize(pd, (nw, nh))[:, :, ::-1].astype("float32") / 255.0 - MEAN) / STD
    pm = DET.run(None, {"x": a.transpose(2, 0, 1)[None].astype("float32")})[0][0, 0]
    return pm, w, h, nw, nh
# ---------------------------------------------------------------------------------------------


def main():
    for label, (W0, H0), lines, want in cl.TOY_CASES:
        rgb = cl.draw(W0, H0, lines)
        pm, pw, ph, nw, nh = det_map(rgb)
        assert pm.shape == (nh, nw) and pm.dtype == np.float32
        thr_margin = float(np.abs(pm - np.float32(0.3)).min())
        assert thr_margin >= 1e-4, (label, thr_margin)
        table = ref.contour_table(pm)
        for r in table:
            assert abs(r["area"] - 8) >= 0.25, (label, r)
            if "s64cast" in r:
                assert abs(r["s64cast"] - 0.6) >= 1e-3, (label, r)
        boxes = ref.o1(ref.axis_boxes(pm, pw, ph, W0, H0))
        texts = []
        for b in boxes:
            rect = ref.crop_rect(b, W0, H0)
            if rect is None:
                continue
            x, y, w, h = rect
            texts.append(rec_text(np.ascontiguousarray(rgb[y:y + h, x:x + w])))
        text = ref.join_lines(texts)
        assert text == want, (label, text, want)
        kept = sum(r["fate"] == "kept" for r in table)
        print(f"{label} crop={W0}x{H0} det={nw}x{nh} kept_boxes={kept} boxes={boxes} lines={texts!r} "
              f"text={text!r} map_threshold_margin={thr_margin:.6f}")
    print(f"min recogniser top1-top2 margin over all time steps: {min(MARGINS):.6f}")
    assert min(MARGINS) >= 1e-2, min(MARGINS)


if __name__ == "__main__":
    main()
