# Detector recall study, step 1: full-page DB line candidates, covered/new split, recogniser confidence. Frozen protocol: detect_frozen_v01.json
# usage: gen_candidates.py <ocrlab_dir> <frozen.json> <out_dir> <page_spec.json>
# page_spec.json: {page_name: {"image": path, "blocks": path_to_detector_blocks_json}}
import sys, json, os
import numpy as np, cv2
from PIL import Image
import onnxruntime as ort
O, FROZEN, OUT, SPEC = sys.argv[1:5]; G = O + "/g8"
fz = json.load(open(FROZEN)); spec = json.load(open(SPEC)); os.makedirs(OUT + "/crops", exist_ok=True)
S = lambda p: ort.InferenceSession(p, providers=["CPUExecutionProvider"])
REC, DET = S(f"{G}/off_rec/official_converted.onnx"), S(f"{G}/off_det3/official_converted.onnx")
ch = open(f"{G}/gh_latin_dict_main.txt", encoding="utf8").read().split("\n"); ch = ch[:-1] if ch[-1] == "" else ch
CHARSET = ["<blank>"] + ch + [" "]
g = fz["candidate_generator"]; DB_T, BOX_T, UNCLIP = g["db_thresh"], g["box_thresh"], g["unclip"]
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
summary = {}
for page, sp in sorted(spec.items()):
    rgb = np.asarray(Image.open(sp["image"]).convert("RGB")); H0, W0 = rgb.shape[:2]
    blocks = json.load(open(sp["blocks"])); cover = np.zeros((H0, W0), bool)
    for b in blocks:
        r = b["rect"]; cover[max(0, r["y1"]):r["y2"], max(0, r["x1"]):r["x2"]] = True
    cands = []
    for k, (x0, y0, x1, y1) in enumerate(db_boxes(rgb)):
        if x1 - x0 < 6 or y1 - y0 < 6: continue
        area = (x1 - x0) * (y1 - y0); inside = cover[y0:y1, x0:x1].sum() / area; covered = bool(inside >= 0.5)
        c = {"k": k, "box": [x0, y0, x1, y1], "covered": covered, "inside_frac": round(float(inside), 3)}
        if not covered:
            m = 6; crop = rgb[max(0, y0 - m):min(H0, y1 + m), max(0, x0 - m):min(W0, x1 + m)]
            text, conf = rec(rgb[max(0, y0 - 4):min(H0, y1 + 4), max(0, x0 - 4):min(W0, x1 + 4)])
            alnum = sum(ch.isalnum() for ch in text); c.update({"text": text, "conf": round(conf, 4), "alnum": alnum, "filter_pass": bool(conf >= 0.8 and alnum >= 3)})
            Image.fromarray(crop).save(f"{OUT}/crops/{page}__{k:03d}.png")
        cands.append(c)
    summary[page] = {"stratum": fz["strata"][page], "size": [W0, H0], "n_detector_blocks": len(blocks), "n_db_lines": len(cands), "n_covered": sum(c["covered"] for c in cands),
                     "n_new": sum(not c["covered"] for c in cands), "n_new_pass": sum((not c["covered"]) and c["filter_pass"] for c in cands), "candidates": cands}
    print(f"{page:24} {summary[page]['stratum']:13} blocks {len(blocks):3} dbLines {len(cands):3} covered {summary[page]['n_covered']:3} new {summary[page]['n_new']:3} newPass {summary[page]['n_new_pass']:3}", flush=True)
json.dump(summary, open(f"{OUT}/candidates.json", "w"), indent=1, ensure_ascii=False)
