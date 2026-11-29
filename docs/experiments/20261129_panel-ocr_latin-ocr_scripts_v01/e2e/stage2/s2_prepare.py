# Stage 2, step 2: items, classes, sampling. Frozen protocol: stage2_frozen_v01.json (+ detect_frozen_v01.json for the DB settings)
# usage: s2_prepare.py <ocrlab> <detect_frozen.json> <stage2_frozen.json> <in_dir> <b0_cache_dir> <out.json>
import sys, json, random
import numpy as np, cv2
from PIL import Image
import onnxruntime as ort
O, DFZ, FZ, IND, CACHE, OUT = sys.argv[1:7]; G = O + "/g8"
dfz = json.load(open(DFZ)); fz = json.load(open(FZ)); pages = sorted(fz["pages"])
S = lambda p: ort.InferenceSession(p, providers=["CPUExecutionProvider"])
REC, DET = S(f"{G}/off_rec/official_converted.onnx"), S(f"{G}/off_det3/official_converted.onnx")
ch = open(f"{G}/gh_latin_dict_main.txt", encoding="utf8").read().split("\n"); ch = ch[:-1] if ch[-1] == "" else ch
CHARSET = ["<blank>"] + ch + [" "]
g = dfz["candidate_generator"]; DB_T, BOX_T, UNCLIP = g["db_thresh"], g["box_thresh"], g["unclip"]
MEAN = np.array([0.485, 0.456, 0.406], "float32"); STD = np.array([0.229, 0.224, 0.225], "float32")
def db_boxes(rgb):
    H0, W0 = rgb.shape[:2]; pd = np.pad(rgb, ((16, 16), (16, 16), (0, 0)), constant_values=255); h, w = pd.shape[:2]
    sc = min(2.0, 1920 / max(h, w)); nh = max(32, int(round(h * sc / 32)) * 32); nw = max(32, int(round(w * sc / 32)) * 32)
    a = (cv2.resize(pd, (nw, nh))[:, :, ::-1].astype("float32") / 255.0 - MEAN) / STD
    pm = DET.run(None, {"x": a.transpose(2, 0, 1)[None].astype("float32")})[0][0, 0]
    cs, _ = cv2.findContours((pm > DB_T).astype("uint8"), cv2.RETR_LIST, cv2.CHAIN_APPROX_SIMPLE); out = []
    for c in cs:
        if cv2.contourArea(c) < 8: continue
        x, y, bw, bh = cv2.boundingRect(c)
        if pm[y:y+bh, x:x+bw][cv2.drawContours(np.zeros((bh, bw), "uint8"), [c - [x, y]], -1, 1, -1) > 0].mean() < BOX_T: continue
        d = (bw * bh) * UNCLIP / (2 * (bw + bh)); fx, fy = w / nw, h / nh
        out.append((int(max(0, (x - d) * fx - 16)), int(max(0, (y - d) * fy - 16)), int(min(W0, (x + bw + d) * fx - 16)), int(min(H0, (y + bh + d) * fy - 16))))
    return sorted(out, key=lambda b: ((b[1] + b[3]) // 2, b[0]))
def rec(line_rgb):
    h, w = line_rgb.shape[:2]; nw = max(16, int(round(48 * w / h)))
    a = np.asarray(Image.fromarray(line_rgb).resize((nw, 48), Image.BICUBIC)).astype("float32")[:, :, ::-1] / 255.0
    out = REC.run(None, {"x": (((a - 0.5) / 0.5).transpose(2, 0, 1)[None]).astype("float32")})[0][0]
    if not np.allclose(out.sum(-1), 1.0, atol=1e-3): e = np.exp(out - out.max(-1, keepdims=True)); out = e / e.sum(-1, keepdims=True)
    idx = out.argmax(1); mx = out.max(1); res = []; prev = -1
    for i in idx:
        if i != prev and i != 0: res.append(CHARSET[i])
        prev = i
    nb = idx != 0
    return "".join(res), float(mx[nb].mean()) if nb.any() else 0.0
def ov(a, b): return max(min(a[2], b[2]) - max(a[0], b[0]), 0) * max(min(a[3], b[3]) - max(a[1], b[1]), 0)
def gap(a, b):
    dx = max(b[0] - a[2], a[0] - b[2], 0); dy = max(b[1] - a[3], a[1] - b[3], 0); return (dx * dx + dy * dy) ** 0.5
allitems = []; region_info = {}
for p in pages:
    rgb = np.asarray(Image.open(f"{IND}/{p}.jpg").convert("RGB")); H0, W0 = rgb.shape[:2]
    md = json.load(open(f"{CACHE}/{p}#mask_data.json")); cj = json.load(open(f"{CACHE}/{p}#clean.json"))
    regs = [((r["rect"]["x1"], r["rect"]["y1"], r["rect"]["x2"], r["rect"]["y2"]), bool(r["failed"])) for r in md["regions"]]
    tb = [(b["rect"]["x1"], b["rect"]["y1"], b["rect"]["x2"], b["rect"]["y2"]) for b in cj["text_boxes"]]
    info = []
    for idx, (rect, failed) in enumerate(regs):
        inside = [t for t in tb if rect[0] <= (t[0] + t[2]) / 2 <= rect[2] and rect[1] <= (t[1] + t[3]) / 2 <= rect[3]]; outside = [t for t in tb if t not in inside]
        gmin = min((gap(a, b) for a in inside for b in outside), default=9999.0)
        info.append({"rect": list(rect), "failed": failed, "min_gap_px": round(gmin, 1), "adjacent": bool(gmin <= 40)})
    region_info[p] = info
    for k, box in enumerate(db_boxes(rgb)):
        x0, y0, x1, y1 = box
        if x1 - x0 < 6 or y1 - y0 < 6: continue
        t, c = rec(rgb[max(0, y0 - 4):min(H0, y1 + 4), max(0, x0 - 4):min(W0, x1 + 4)])
        if not (c >= 0.8 and sum(ch_.isalnum() for ch_ in t) >= 3): continue
        best = max(range(len(regs)), key=lambda i: ov(box, regs[i][0]), default=None)
        if best is None or ov(box, regs[best][0]) == 0: continue
        cls = "fit" if not info[best]["failed"] else ("fa" if info[best]["adjacent"] else "fi")
        allitems.append({"id": f"{p}__{k:03d}", "page": p, "box": list(box), "region": best, "class": cls, "style": fz["pages"][p]})
    print(p, "items so far", len(allitems), flush=True)
rnd = random.Random(20261207); sample = []; pop = {}
for cls in ("fit", "fa", "fi"):
    pool = [i for i in allitems if i["class"] == cls]; pop[cls] = len(pool)
    pick = pool if len(pool) <= 60 else rnd.sample(pool, 60)
    for i in pick: i["weight"] = len(pool) / len(pick); sample.append(i)
json.dump({"population": pop, "sample": sample, "regions": region_info}, open(OUT, "w"), indent=1)
print("population per class:", pop, "| sample:", len(sample))
