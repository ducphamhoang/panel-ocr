# PRODUCER of the literals of the opt-in real-weights tests in
# crates/pc-ocr/tests/lo4b_latin_engine_real.rs (Latin OCR task LO-4b, spec 16.57 items 1 and 3).
# The oracle is the measured reference of spec 16.57 item 1, `run_variant(rgb, "O1")` of
# docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/order/ocr_order.py with the REAL
# models run by onnxruntime:
#   * `detect()`'s first lines and `rec_text()`, token for token (as lo4_cases.py of LO-4a);
#   * the DB post-processing, O1, line crop and join from ref.py of latin_tests_frozen_v01 (the
#     reference lines with the four differences of spec 16.57 item 7);
#   * and, as a cross-check, the verbatim `detect()` + `run_variant(rgb, "O1")` lines (no item-7
#     difference applied): the producer asserts both give the same text on every crop.
# The model files are read from the environment (PANEL_OCR_LATIN_DETECTOR,
# PANEL_OCR_LATIN_RECOGNIZER), never from the repository; their sha256 must be the two digests of
# the upload bundle (spec 16.57 item 4).
#
# Printed per crop: the RGB pixel digest of the committed PNG, the detector input size, 16 sampled
# detector-map values, each kept line's crop rectangle, recogniser time steps and text, and the
# joined text. ASSERTED, to justify comparing texts exactly across two onnxruntime builds:
#   (1) stability of the detector: the kept-box list is unchanged when the map is perturbed by
#       uniform noise of +-1e-3 (8 seeds) -- ten times the tolerance the Rust test allows on the
#       sampled map values (1e-4);
#   (2) stability of the recogniser: on every time step of every kept line the best class beats
#       the second by at least 1e-3 (the outputs are softmax probabilities), so a drift below
#       5e-4 per value cannot change an argmax.
#
# Pinned: Python 3.13.18, opencv-python-headless 5.1.0.95, numpy 2.5.5, Pillow 13.0.0,
# onnxruntime 1.32.0. Run: python -I -B lo4b_real_cases.py  (from crates/pc-ocr/tests/oracle; the
# crops are read from ../data/lo4b)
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
DET_SHA = "803077781e618a57491d288d7c19454aeb2025b04f4f51dfa78a8811d6b33512"   # PP-OCRv3_mobile_det.onnx
REC_SHA = "81296a50560c324fc698ec3885551124fbaada5bff2f967b4a0993b01a163c5c"   # latin_PP-OCRv5_mobile_rec.onnx
CROPS = ["real_one_line.png", "real_two_lines.png", "real_three_lines.png", "real_spanish.png"]
N_SAMPLES = 16


def _load(name):
    spec = importlib.util.spec_from_file_location(name, os.path.join(_here, name + ".py"))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


ref = _load("ref")


def _sha_file(p):
    with open(p, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


det_path, rec_path = os.environ["PANEL_OCR_LATIN_DETECTOR"], os.environ["PANEL_OCR_LATIN_RECOGNIZER"]
assert _sha_file(det_path) == DET_SHA, det_path
assert _sha_file(rec_path) == REC_SHA, rec_path

# ---- reference code (ocr_order.py lines 8-28), real sessions ------------------------------------
S = lambda p: ort.InferenceSession(p, providers=["CPUExecutionProvider"])
REC, DET = S(rec_path), S(det_path)
ch = open(os.path.join(_here, "..", "..", "assets", "ppocrv5_latin_dict.txt"), encoding="utf8").read().split("\n"); ch = ch[:-1] if ch[-1] == "" else ch
CHARSET = ["<blank>"] + ch + [" "]
P = dict(scale=2.0, unclip=1.5, db_thresh=0.3, box_thresh=0.6)
MEAN = np.array([0.485, 0.456, 0.406], "float32"); STD = np.array([0.229, 0.224, 0.225], "float32")


def rec_out(line_rgb):
    h, w = line_rgb.shape[:2]; nw = max(16, int(round(48 * w / h)))
    a = np.asarray(Image.fromarray(line_rgb).resize((nw, 48), Image.BICUBIC)).astype("float32")[:, :, ::-1] / 255.0
    out = REC.run(None, {"x": (((a - 0.5) / 0.5).transpose(2, 0, 1)[None]).astype("float32")})[0][0]
    return out, nw


def decode(out):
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


def rec_text(line_rgb):
    return decode(rec_out(line_rgb)[0])


def run_variant_o1_verbatim(rgb):
    """`detect()` (axis branch) and the O1 lines of `run_variant(rgb, "O1")` of ocr_order.py token
    for token: OpenCV tracer, numpy f32 score mean, stable sort, numpy slicing, plain join. Used only
    to show that the four item-7 differences do not change these crops' texts."""
    H0, W0 = rgb.shape[:2]; pd = np.pad(rgb, ((16, 16), (16, 16), (0, 0)), constant_values=255); h, w = pd.shape[:2]; sc = min(P["scale"], 960 / max(h, w))
    nh = max(32, int(round(h * sc / 32)) * 32); nw = max(32, int(round(w * sc / 32)) * 32)
    a = (cv2.resize(pd, (nw, nh))[:, :, ::-1].astype("float32") / 255.0 - MEAN) / STD
    pm = DET.run(None, {"x": a.transpose(2, 0, 1)[None].astype("float32")})[0][0, 0]
    cs, _ = cv2.findContours((pm > P["db_thresh"]).astype("uint8"), cv2.RETR_LIST, cv2.CHAIN_APPROX_SIMPLE)
    axis = []; fx, fy = w / nw, h / nh
    for c in cs:
        if cv2.contourArea(c) < 8: continue
        x, y, bw, bh = cv2.boundingRect(c)
        if pm[y:y+bh, x:x+bw][cv2.drawContours(np.zeros((bh, bw), "uint8"), [c - [x, y]], -1, 1, -1) > 0].mean() < P["box_thresh"]: continue
        d2 = (bw * bh) * P["unclip"] / (2 * (bw + bh))
        axis.append((int(max(0, (x - d2) * fx - 16)), int(max(0, (y - d2) * fy - 16)), int(min(W0, (x + bw + d2) * fx - 16)), int(min(H0, (y + bh + d2) * fy - 16))))
    items = [(b, ((b[0] + b[2]) / 2, (b[1] + b[3]) / 2, b[3] - b[1])) for b in axis]
    order = sorted(items, key=lambda t: (t[1][1], t[0][0]))
    crops = [rgb[max(0, b[1] - 4):b[3] + 4, max(0, b[0] - 4):b[2] + 4] for b, _ in order]
    return " ".join(rec_text(c) for c in crops if c.shape[0] >= 6 and c.shape[1] >= 6)
# ---------------------------------------------------------------------------------------------


def samples(pm):
    """N_SAMPLES map indices: 8 spread over the whole map and 8 spread by rank over the pixels
    strictly between 0.05 and 0.95, where a numerical drift would show first."""
    flat = pm.reshape(-1); n = flat.size
    even = [(k * n) // 8 + (k * 7919) % max(1, n // 8) for k in range(8)]
    mid = np.flatnonzero((flat > 0.05) & (flat < 0.95))
    assert mid.size >= 8, mid.size
    order = mid[np.argsort(flat[mid], kind="stable")]
    ranked = [int(order[(k * (order.size - 1)) // 7]) for k in range(8)]
    return even + ranked


def main():
    min_margin = 1.0
    for fname in CROPS:
        rgb = np.asarray(Image.open(os.path.join(DATA, fname)).convert("RGB"))
        H0, W0 = rgb.shape[:2]
        pix = hashlib.sha256(np.ascontiguousarray(rgb).tobytes()).hexdigest()
        pm, pw, ph, nw, nh = det_map(rgb)
        assert pm.shape == (nh, nw) and pm.dtype == np.float32
        boxes = ref.o1(ref.axis_boxes(pm, pw, ph, W0, H0))
        rng = np.random.default_rng(57)
        for _ in range(8):
            noisy = (pm + rng.uniform(-1e-3, 1e-3, pm.shape)).astype(np.float32)
            assert ref.o1(ref.axis_boxes(noisy, pw, ph, W0, H0)) == boxes, fname
        idx = samples(pm)
        flat = pm.reshape(-1)
        print(f"{fname} pixels_sha256={pix} crop={W0}x{H0} det={nw}x{nh}")
        print(f"  map_samples=[{', '.join(f'({i}, {float(flat[i])!r})' for i in idx)}]")
        texts = []
        for b in boxes:
            rect = ref.crop_rect(b, W0, H0)
            if rect is None:
                print(f"  box={b} dropped (line crop under 6 px)")
                continue
            x, y, w, h = rect
            out, rw = rec_out(np.ascontiguousarray(rgb[y:y + h, x:x + w]))
            assert out.ndim == 2 and out.shape[1] == 838, out.shape
            top2 = np.sort(out, axis=1)[:, -2:]
            m = float((top2[:, 1] - top2[:, 0]).min()); min_margin = min(min_margin, m)
            assert m >= 1e-3, (fname, b, m)
            t = decode(out); texts.append(t)
            print(f"  rect={rect} rec_width={rw} time_steps={out.shape[0]} line={t!r} margin={m:.4f}")
        text = ref.join_lines(texts)
        verbatim = run_variant_o1_verbatim(np.ascontiguousarray(rgb))
        assert verbatim == text, (fname, verbatim, text)
        print(f"  text={text!r} (equal to the verbatim run_variant(rgb, 'O1'))")
    white = np.full((48, 160, 3), 255, np.uint8)
    pm, pw, ph, nw, nh = det_map(white)
    assert ref.o1(ref.axis_boxes(pm, pw, ph, 160, 48)) == [] and run_variant_o1_verbatim(white) == ""
    print(f"white 160x48: det={nw}x{nh} no kept box, text='' (max map value {float(pm.max())!r})")
    print(f"min recogniser top1-top2 margin: {min_margin:.4f}")


if __name__ == "__main__":
    main()
