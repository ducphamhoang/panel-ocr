# Line rectification + reading-order candidates for the PP-OCR pipeline (official recogniser + official v3 det, self-converted).
# usage: ocr_order.py <ocrlab> <heldout_dir> <heldout_report.json> <out.json>
import sys, json, re, os, math
import numpy as np, cv2
from PIL import Image
import onnxruntime as ort
O, H, REP, OUT = sys.argv[1:5]; G = O + "/g8"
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
# sets: dev (ground truth embedded in ocr_cmp.py) and held-out v1 (consensus reference from the report)
sets = {}
dev = {}
exec(open(f"{O}/../order/dev_gt.py").read(), dev)                            # defines DEV: {crop_name: text}
sets["dev (54 crops, design set)"] = {n: (f"{O}/crops/{n}.png", t) for n, t in dev["DEV"].items()}
ref = json.load(open(REP))["reference"]
sets["held-out v1 (spent: diagnostic only)"] = {n: (f"{H}/crops/{n}.png", t) for n, t in ref.items()}
res = {}
for sname, items in sets.items():
    res[sname] = {}
    for v in ("O1", "O2", "O3", "O5"):
        d = n = 0; per = {}
        for name, (path, gt) in items.items():
            out = run_variant(np.asarray(Image.open(path).convert("RGB")), v)
            e = lev(norm(gt), norm(out)); d += e; n += len(norm(gt))
            grp = name.split("_")[0].split("-")[1] if sname.startswith("held") else "dev"
            a = per.setdefault(grp, [0, 0]); a[0] += e; a[1] += len(norm(gt))
        res[sname][v] = {"ALL": round(100 * d / n, 2), "by_source": {k: round(100 * a[0] / max(a[1], 1), 1) for k, a in sorted(per.items())}}
        print(f"{sname:40} {v}  ALL {res[sname][v]['ALL']:6}%   " + "  ".join(f"{k}:{x}" for k, x in res[sname][v]["by_source"].items()), flush=True)
json.dump(res, open(OUT, "w"), indent=1)
