# End-to-end cleaning study, step 2: readable lines on the original page, residual flag on the cleaned page, cause attribution from the cache.
# usage: residual_scan.py <ocrlab_dir> <frozen_e2e.json> <detect_frozen.json> <in_dir> <out_dir_of_clean> <cache_dir_with_collected_json> <result_dir>
import sys, json, os, re
import numpy as np, cv2
from PIL import Image
import onnxruntime as ort
O, FZ, DFZ, IND, CLEAN, CACHE, RES = sys.argv[1:8]; G = O + "/g8"
dfz = json.load(open(DFZ)); strata = json.load(open(FZ))["strata"]; os.makedirs(RES, exist_ok=True)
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
def alnum(s): return "".join(c for c in s.upper() if c.isalnum())
def lev(a, b):
    p = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        c = [i]
        for j, cb in enumerate(b, 1): c.append(min(p[j] + 1, c[j - 1] + 1, p[j - 1] + (ca != cb)))
        p = c
    return p[-1]
def frac_inside(box, rects):
    x0, y0, x1, y1 = box; a = max(1, (x1 - x0) * (y1 - y0)); m = np.zeros((y1 - y0, x1 - x0), bool)
    for (rx0, ry0, rx1, ry1) in rects:
        ix0, iy0, ix1, iy1 = max(x0, rx0), max(y0, ry0), min(x1, rx1), min(y1, ry1)
        if ix1 > ix0 and iy1 > iy0: m[iy0 - y0:iy1 - y0, ix0 - x0:ix1 - x0] = True
    return m.sum() / a
summary = {}
for page in sorted(strata):
    orig = np.asarray(Image.open(f"{IND}/{page}.jpg").convert("RGB")); cl = Image.open(f"{CLEAN}/{page}_clean.jpg").convert("RGB")
    if cl.size != (orig.shape[1], orig.shape[0]): cl = cl.resize((orig.shape[1], orig.shape[0]))
    clean = np.asarray(cl); H0, W0 = orig.shape[:2]
    raw = json.load(open(f"{CACHE}/{page}#raw.json"))["blocks"]; cj = json.load(open(f"{CACHE}/{page}#clean.json")); md = json.load(open(f"{CACHE}/{page}#mask_data.json"))
    rr = [(b["rect"]["x1"], b["rect"]["y1"], b["rect"]["x2"], b["rect"]["y2"]) for b in raw]
    tb = [(b["rect"]["x1"], b["rect"]["y1"], b["rect"]["x2"], b["rect"]["y2"]) for b in cj["text_boxes"]]
    regs = [((r["rect"]["x1"], r["rect"]["y1"], r["rect"]["x2"], r["rect"]["y2"]), bool(r["failed"])) for r in md["regions"]]
    lines = []
    for k, (x0, y0, x1, y1) in enumerate(db_boxes(orig)):
        if x1 - x0 < 6 or y1 - y0 < 6: continue
        box = (x0, y0, x1, y1); pad = (max(0, x0 - 4), max(0, y0 - 4), min(W0, x1 + 4), min(H0, y1 + 4))
        t0, c0 = rec(orig[pad[1]:pad[3], pad[0]:pad[2]]); a0 = alnum(t0)
        if not (c0 >= 0.8 and len(a0) >= 3): continue                      # not a readable line
        t1, c1 = rec(clean[pad[1]:pad[3], pad[0]:pad[2]]); a1 = alnum(t1)
        sim = 1 - lev(a0, a1) / max(len(a0), len(a1), 1)
        flag = bool(c1 >= 0.8 and len(a1) >= 3 and sim >= 0.5)
        go = (cv2.cvtColor(orig[pad[1]:pad[3], pad[0]:pad[2]], cv2.COLOR_RGB2GRAY) < 110).sum(); gc = (cv2.cvtColor(clean[pad[1]:pad[3], pad[0]:pad[2]], cv2.COLOR_RGB2GRAY) < 110).sum()
        rec_ = {"k": k, "box": list(box), "text_orig": t0, "conf_orig": round(c0, 3), "text_clean": t1, "conf_clean": round(c1, 3), "sim": round(sim, 3), "flag": flag, "ink_ratio": round(float(gc) / max(float(go), 1.0), 3)}
        if flag:
            if frac_inside(box, rr) < 0.5: cause = "A"
            elif frac_inside(box, tb) < 0.5: cause = "B"
            else:
                failed = any(f and frac_inside(box, [r]) > 0 for r, f in regs); cause = "C" if failed else "D"
            rec_["cause"] = cause
        lines.append(rec_)
    summary[page] = {"stratum": strata[page], "size": [W0, H0], "readable_lines": len(lines), "flagged": sum(l["flag"] for l in lines), "lines": lines}
    print(f"{page:24} {strata[page]:13} readable {len(lines):3} flagged {summary[page]['flagged']:3}", flush=True)
json.dump(summary, open(f"{RES}/scan.json", "w"), indent=1, ensure_ascii=False)
