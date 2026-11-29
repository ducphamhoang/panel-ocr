# G8 functional comparison: official (self-converted) vs community ONNX, on real pipeline inputs.
import sys, json, glob, os
import numpy as np, cv2
from PIL import Image
import onnxruntime as ort
O, H = sys.argv[1], sys.argv[2]; G = O + "/g8"
S = lambda p: ort.InferenceSession(p, providers=["CPUExecutionProvider"])
rec_c, rec_o = S(f"{O}/dl_pp/rec.onnx"), S(f"{G}/off_rec/official_converted.onnx")
det_c, det_o = S(f"{O}/dl_det3/det.onnx"), S(f"{G}/off_det3/official_converted.onnx")
def mk(path):
    ch = open(path, encoding="utf8").read().split("\n")
    if ch[-1] == "": ch = ch[:-1]
    return ["<blank>"] + ch + [" "]
CS_C, CS_O = mk(f"{O}/dl_pp/dict.txt"), mk(f"{G}/gh_latin_dict_main.txt")
def decode(out, charset):
    idx = out[0].argmax(1); res = []; prev = -1
    for i in idx:
        if i != prev and i != 0: res.append(charset[i])
        prev = i
    return "".join(res)
def rec_in(rgb_line):
    h, w = rgb_line.shape[:2]; nw = max(16, int(round(48 * w / h)))
    a = np.asarray(Image.fromarray(rgb_line).resize((nw, 48), Image.BICUBIC)).astype("float32")[:, :, ::-1] / 255.0
    return (((a - 0.5) / 0.5).transpose(2, 0, 1)[None]).astype("float32")
P = dict(scale=2.0, unclip=1.5, db_thresh=0.3, box_thresh=0.6, pad=16)
MEAN = np.array([0.485, 0.456, 0.406], "float32"); STD = np.array([0.229, 0.224, 0.225], "float32")
def det_in(rgb):
    pd = np.pad(rgb, ((16, 16), (16, 16), (0, 0)), constant_values=255); h, w = pd.shape[:2]; sc = min(P["scale"], 960 / max(h, w))
    nh = max(32, int(round(h * sc / 32)) * 32); nw = max(32, int(round(w * sc / 32)) * 32)
    a = (cv2.resize(pd, (nw, nh))[:, :, ::-1].astype("float32") / 255.0 - MEAN) / STD
    return a.transpose(2, 0, 1)[None].astype("float32"), (h, w, nh, nw)
def lines_from_pm(pm, dims, W0, H0):
    h, w, nh, nw = dims; bm = (pm > P["db_thresh"]).astype("uint8"); cs, _ = cv2.findContours(bm, cv2.RETR_LIST, cv2.CHAIN_APPROX_SIMPLE); out = []
    for c in cs:
        if cv2.contourArea(c) < 8: continue
        x, y, bw, bh = cv2.boundingRect(c)
        sc = pm[y:y+bh, x:x+bw][cv2.drawContours(np.zeros((bh, bw), "uint8"), [c - [x, y]], -1, 1, -1) > 0].mean()
        if sc < P["box_thresh"]: continue
        d = (bw * bh) * P["unclip"] / (2 * (bw + bh))
        out.append((int(max(0, (x - d) / nw * w - 16)), int(max(0, (y - d) / nh * h - 16)), int(min(W0, (x + bw + d) / nw * w - 16)), int(min(H0, (y + bh + d) / nh * h - 16))))
    return sorted(out, key=lambda b: ((b[1] + b[3]) // 2, b[0]))
crops = sorted(glob.glob(f"{H}/crops/*.png")) + sorted(glob.glob(f"{O}/crops/*.png"))
det_diffs = []; boxes_same = 0; rec_diffs = []; text_same = 0; n_lines = 0; e2e_same = 0; mism = []
for f in crops:
    rgb = np.asarray(Image.open(f).convert("RGB")); H0, W0 = rgb.shape[:2]
    x, dims = det_in(rgb)
    pc = det_c.run(None, {"x": x})[0][0, 0]; po = det_o.run(None, {"x": x})[0][0, 0]
    det_diffs.append(float(np.abs(pc - po).max()))
    lc = lines_from_pm(pc, dims, W0, H0); lo = lines_from_pm(po, dims, W0, H0); boxes_same += (lc == lo)
    # recogniser on the community-detector lines, both recognisers
    texts_c = []; texts_o = []
    for (x0, y0, x1, y1) in lc:
        if x1 - x0 < 6 or y1 - y0 < 6: continue
        ln = rgb[max(0, y0-4):min(H0, y1+4), max(0, x0-4):min(W0, x1+4)]; a = rec_in(ln)
        oc = rec_c.run(None, {"x": a})[0]; oo = rec_o.run(None, {"x": a})[0]
        n_lines += 1; tc, to = decode(oc, CS_C), decode(oo, CS_O); text_same += (tc == to)
        texts_c.append(tc); texts_o.append(to)
        if tc != to and len(mism) < 8: mism.append((os.path.basename(f), tc, to))
    # end to end: official det + official rec vs community det + community rec
    ec = " ".join(texts_c)
    texts_oo = []
    for (x0, y0, x1, y1) in lo:
        if x1 - x0 < 6 or y1 - y0 < 6: continue
        ln = rgb[max(0, y0-4):min(H0, y1+4), max(0, x0-4):min(W0, x1+4)]; texts_oo.append(decode(rec_o.run(None, {"x": rec_in(ln)})[0], CS_O))
    e2e_same += (ec == " ".join(texts_oo))
r = {"crops": len(crops), "det_prob_map_max_abs_diff": {"max": max(det_diffs), "median": float(np.median(det_diffs))}, "det_same_line_boxes_crops": boxes_same,
     "rec_lines": n_lines, "rec_same_decoded_text_lines": text_same,
     "rec_same_text_pct": round(100 * text_same / n_lines, 3), "e2e_same_text_crops": e2e_same, "e2e_same_text_pct": round(100 * e2e_same / len(crops), 2), "mismatch_examples": mism}
print(json.dumps(r, indent=1, ensure_ascii=False)); json.dump(r, open(f"{G}/g8_functional.json", "w"), indent=1, ensure_ascii=False)
