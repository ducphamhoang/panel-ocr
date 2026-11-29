# Held-out v2 scoring for the line-rectification / reading-order candidates (frozen protocol: see heldout2_frozen_v01.json and
# docs/20261129_panel-ocr_latin-ocr_experiment-log_v01.md section 11).
# usage: ocr_heldout2.py <workdir> <frozen.json> <readerA.json> <readerB.json> <out.json>   (workdir: ocrlab with g8/, dl_tess/, and crops2/ + the crops named in the readers' files)
# python: a venv with onnxruntime, opencv, pillow (see g8/README.md); Tesseract 5 on PATH.
import sys, json, re, os, math
import numpy as np, cv2
from PIL import Image
import onnxruntime as ort
O, FROZEN, RA, RB, OUT = sys.argv[1:6]; G = O + "/g8"
S = lambda p: ort.InferenceSession(p, providers=["CPUExecutionProvider"])
REC, DET = S(f"{G}/off_rec/official_converted.onnx"), S(f"{G}/off_det3/official_converted.onnx")
ch = open(f"{G}/gh_latin_dict_main.txt", encoding="utf8").read().split("\n"); ch = ch[:-1] if ch[-1] == "" else ch
CHARSET = ["<blank>"] + ch + [" "]
P = dict(scale=2.0, unclip=1.5, db_thresh=0.3, box_thresh=0.6)             # the frozen detector settings
MEAN = np.array([0.485, 0.456, 0.406], "float32"); STD = np.array([0.229, 0.224, 0.225], "float32")
def rec_text(line_rgb):
    h, w = line_rgb.shape[:2]; nw = max(16, int(round(48 * w / h)))
    a = np.asarray(Image.fromarray(line_rgb).resize((nw, 48), Image.BICUBIC)).astype("float32")[:, :, ::-1] / 255.0
    out = REC.run(None, {"x": (((a - 0.5) / 0.5).transpose(2, 0, 1)[None]).astype("float32")})[0][0]
    idx = out.argmax(1); res = []; prev = -1
    for i in idx:
        if i != prev and i != 0: res.append(CHARSET[i])
        prev = i
    return "".join(res)
def detect(rgb):
    """returns list of (cx, cy, w, h, angle) rotated boxes (original-crop coordinates, unclipped) and the axis-aligned boxes"""
    H0, W0 = rgb.shape[:2]; pd = np.pad(rgb, ((16, 16), (16, 16), (0, 0)), constant_values=255); h, w = pd.shape[:2]; sc = min(P["scale"], 960 / max(h, w))
    nh = max(32, int(round(h * sc / 32)) * 32); nw = max(32, int(round(w * sc / 32)) * 32)
    a = (cv2.resize(pd, (nw, nh))[:, :, ::-1].astype("float32") / 255.0 - MEAN) / STD
    pm = DET.run(None, {"x": a.transpose(2, 0, 1)[None].astype("float32")})[0][0, 0]
    cs, _ = cv2.findContours((pm > P["db_thresh"]).astype("uint8"), cv2.RETR_LIST, cv2.CHAIN_APPROX_SIMPLE)
    rot, axis = [], []; fx, fy = w / nw, h / nh
    for c in cs:
        if cv2.contourArea(c) < 8: continue
        x, y, bw, bh = cv2.boundingRect(c)
        if pm[y:y+bh, x:x+bw][cv2.drawContours(np.zeros((bh, bw), "uint8"), [c - [x, y]], -1, 1, -1) > 0].mean() < P["box_thresh"]: continue
        (cx, cy), (rw, rh), ang = cv2.minAreaRect(c)
        if rw < rh: rw, rh = rh, rw; ang += 90                               # long side first
        if ang > 90: ang -= 180
        if ang > 45: ang -= 90
        if ang < -45: ang += 90
        d = (rw * rh) * P["unclip"] / (2 * (rw + rh))
        rot.append(((cx * fx) - 16, (cy * fy) - 16, (rw + 2 * d) * fx, (rh + 2 * d) * fy, ang))
        d2 = (bw * bh) * P["unclip"] / (2 * (bw + bh))
        axis.append((int(max(0, (x - d2) * fx - 16)), int(max(0, (y - d2) * fy - 16)), int(min(W0, (x + bw + d2) * fx - 16)), int(min(H0, (y + bh + d2) * fy - 16))))
    return rot, axis
def rot_crop(rgb, box):
    cx, cy, w, h, ang = box; w = max(8, w); h = max(8, h)
    box_pts = cv2.boxPoints(((cx, cy), (w, h), ang)).astype("float32")      # TL? order from OpenCV: bottom-left, top-left, top-right, bottom-right
    dst = np.array([[0, h], [0, 0], [w, 0], [w, h]], "float32")
    M = cv2.getPerspectiveTransform(box_pts, dst)
    return cv2.warpPerspective(rgb, M, (int(round(w)), int(round(h))), flags=cv2.INTER_CUBIC, borderMode=cv2.BORDER_REPLICATE)
def cluster_order(items, key_y, key_h, key_x):
    """items: list; group by vertical overlap of their y-intervals (>= 50 % of the smaller height), sort groups by mean y, items by x"""
    items = sorted(items, key=key_y); lines = []
    for it in items:
        y0, y1 = key_y(it) - key_h(it) / 2, key_y(it) + key_h(it) / 2
        for ln in lines:
            ov = min(ln["y1"], y1) - max(ln["y0"], y0)
            if ov >= 0.5 * min(ln["y1"] - ln["y0"], y1 - y0): ln["items"].append(it); ln["y0"] = min(ln["y0"], y0); ln["y1"] = max(ln["y1"], y1); break
        else: lines.append({"y0": y0, "y1": y1, "items": [it]})
    out = []
    for ln in sorted(lines, key=lambda l: (l["y0"] + l["y1"]) / 2): out += sorted(ln["items"], key=key_x)
    return out
def run_variant(rgb, variant):
    rot, axis = detect(rgb)
    if variant in ("O1", "O2"):
        items = [(b, ((b[0] + b[2]) / 2, (b[1] + b[3]) / 2, b[3] - b[1])) for b in axis]
        order = sorted(items, key=lambda t: (t[1][1], t[0][0])) if variant == "O1" else cluster_order(items, lambda t: t[1][1], lambda t: t[1][2], lambda t: t[0][0])
        crops = [rgb[max(0, b[1] - 4):b[3] + 4, max(0, b[0] - 4):b[2] + 4] for b, _ in order]
    else:
        if variant == "O3":                                                   # PaddleOCR-style: sort by (y, x) with a 10 px same-row swap
            order = sorted(rot, key=lambda b: (b[1], b[0]))
            for i in range(len(order) - 1):
                for j in range(i, -1, -1):
                    if abs(order[j + 1][1] - order[j][1]) < 10 and order[j + 1][0] < order[j][0]: order[j], order[j + 1] = order[j + 1], order[j]
                    else: break
        else:                                                                 # O5: tilt-aware: rotate centres by the median box angle, then cluster/sort
            th = math.radians(float(np.median([b[4] for b in rot]))) if rot else 0.0
            def rc(b): return (b[0] * math.cos(th) + b[1] * math.sin(th), -b[0] * math.sin(th) + b[1] * math.cos(th))
            order = cluster_order(rot, lambda b: rc(b)[1], lambda b: b[3], lambda b: rc(b)[0])
        crops = [rot_crop(rgb, (b[0], b[1], b[2] + 8, b[3] + 8, b[4])) for b in order]
    return " ".join(rec_text(c) for c in crops if c.shape[0] >= 6 and c.shape[1] >= 6)
def norm(s):
    s = re.sub(r"-\s*\n\s*", "", s.replace("…", "...")); s = re.sub(r"\s+", " ", s).strip().upper(); return "".join(c for c in s if c.isalnum())
def lev(a, b):
    p = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        c = [i]
        for j, cb in enumerate(b, 1): c.append(min(p[j] + 1, c[j - 1] + 1, p[j - 1] + (ca != cb)))
        p = c
    return p[-1]

import subprocess, time, statistics
frozen = json.load(open(FROZEN)); A = json.load(open(RA)); B = json.load(open(RB))
refs = {}; excluded = {"status_disagree_or_not_text": 0, "readers_disagree": 0}
for name in sorted(set(A) | set(B)):
    a, b = A.get(name, {"status": "missing"}), B.get(name, {"status": "missing"})
    if a["status"] != "text" or b["status"] != "text": excluded["status_disagree_or_not_text"] += 1; continue
    ta, tb = norm(a["text"]), norm(b["text"]); m = max(len(ta), len(tb), 1)
    if lev(ta, tb) / m > 0.02: excluded["readers_disagree"] += 1; continue
    refs[name] = a["text"]
page_of = lambda n: n.rsplit("_", 1)[0]
style_of = lambda n: frozen["style_labels"][page_of(n)]
lang_of = lambda n: "eng" if n.startswith("en-") else "spa"
tilt_of = lambda n: "slanted" if page_of(n) in frozen["slanted_pages"] else "upright"
path = lambda n: f"{O}/crops2/{n}.png"
def score(outs):
    r = {}
    for key in ["ALL", "digital", "printed", "handlettered", "slanted", "upright", "eng", "spa"]:
        d = c = 0
        for n in refs:
            if key != "ALL" and key not in (style_of(n), lang_of(n), tilt_of(n)): continue
            g = norm(refs[n]); d += lev(g, norm(outs[n])); c += len(g)
        r[key] = {"cer_pct": round(100 * d / c, 2) if c else None, "ref_chars": c}
    r["empty_output_pct"] = round(100 * sum(1 for n in refs if not norm(outs[n])) / len(refs), 2)
    return r
def tess(p, lang):
    return subprocess.run(["tesseract", p, "stdout", "-l", lang, "--psm", "6", "--tessdata-dir", f"{O}/dl_tess"], capture_output=True, text=True).stdout.strip().replace("\n", " ")
def run(label, fn):
    outs = {}; ts = []
    for n in refs:
        t0 = time.time(); outs[n] = fn(n); ts.append(time.time() - t0)
    return label, outs, ts
runs = []
P.update(frozen["detector"]); base = dict(P)
for v in frozen["variants"]:
    P.update(base); runs.append(run(f"{v} (frozen settings)", lambda n, v=v: run_variant(np.asarray(Image.open(path(n)).convert("RGB")), v)))
for pname, delta in frozen["g5_perturbations"].items():
    P.update(base); P.update(delta); runs.append(run(f"{frozen['variant_for_g5']} perturbed: {pname}", lambda n: run_variant(np.asarray(Image.open(path(n)).convert("RGB")), frozen["variant_for_g5"])))
P.update(base)
runs.append(run("Tesseract 5 alone (psm 6)", lambda n: tess(path(n), lang_of(n))))
report = {"n_reference_crops": len(refs), "excluded": excluded, "runs": {}}
for label, outs, ts in runs:
    report["runs"][label] = {"score": score(outs), "median_s_per_crop": round(statistics.median(ts), 3), "outputs": outs}
report["reference"] = refs
json.dump(report, open(OUT, "w"), ensure_ascii=False, indent=1)
print(f"reference crops: {len(refs)}; excluded: {excluded}")
for label, r in report["runs"].items():
    s = r["score"]; print(f"{label:46} ALL {s['ALL']['cer_pct']:6}%  " + "  ".join(f"{k} {s[k]['cer_pct']}" for k in ("digital", "printed", "handlettered", "slanted", "upright", "eng", "spa")) + f" | empty {s['empty_output_pct']}% median {r['median_s_per_crop']}s")
