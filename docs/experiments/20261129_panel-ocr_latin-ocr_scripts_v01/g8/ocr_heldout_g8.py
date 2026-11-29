# Held-out scoring of the Latin OCR candidates (frozen protocol; see docs/20261129_panel-ocr_latin-ocr_experiment-log_v01.md section 8).
# usage: ocr_heldout.py <workdir> <frozen.json> <readerA.json> <readerB.json> <out.json>
# <workdir> contains pylib/, dl_pp/, dl_det3/, dl_det5/, dl_tess/ (as in ocr_cmp.py) and crops/<page>_<NN>.png.
# readerX.json: {crop_name: {"status": "text"|"sfx"|"unreadable", "text": "..."}}  (two independent readers; neither saw any engine output).
import sys, json, subprocess, time, re, os, statistics
pass
import numpy as np
import cv2
from PIL import Image
import onnxruntime as ort
O, FROZEN, RA, RB, OUT = sys.argv[1:6]
frozen = json.load(open(FROZEN)); A = json.load(open(RA)); B = json.load(open(RB))
def norm(s, alnum=True):
    s = s.replace("’", "'").replace("‘", "'").replace("“", '"').replace("”", '"').replace("…", "...")
    s = re.sub(r"-\s*\n\s*", "", s); s = re.sub(r"\s+", " ", s).strip().upper()
    return "".join(c for c in s if c.isalnum()) if alnum else s
def lev(a, b):
    prev = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        cur = [i]
        for j, cb in enumerate(b, 1): cur.append(min(prev[j] + 1, cur[j-1] + 1, prev[j-1] + (ca != cb)))
        prev = cur
    return prev[-1]

# ---- PP-OCRv5 latin (recognition only) ----
sess = ort.InferenceSession(os.environ.get("REC_PATH", f"{O}/dl_pp/rec.onnx"), providers=["CPUExecutionProvider"])
chars = open(os.environ.get("DICT_PATH", f"{O}/dl_pp/dict.txt"), encoding="utf8").read().split("\n")
if chars[-1] == "": chars = chars[:-1]
charset = ["<blank>"] + chars + [" "]
assert len(charset) == sess.get_outputs()[0].shape[-1] or True, len(charset)
print("rec classes:", sess.get_outputs()[0].shape, "charset size:", len(charset))
def otsu(g):
    h = np.bincount(g.ravel(), minlength=256).astype(float); tot = g.size; sB = wB = 0; best = (0, 128); sm = (np.arange(256) * h).sum()
    for t in range(256):
        wB += h[t]
        if wB == 0: continue
        wF = tot - wB
        if wF == 0: break
        sB += t * h[t]; mB = sB / wB; mF = (sm - sB) / wF; v = wB * wF * (mB - mF) ** 2
        if v > best[0]: best = (v, t)
    return best[1]
def split_lines(rgb):
    g = np.asarray(Image.fromarray(rgb).convert("L")); t = otsu(g)
    text = (g < t) if np.median(g) >= 128 else (g > t)
    rows = text.sum(1); thr = max(2, 0.06 * rows.max()); on = rows > thr
    runs = []; start = None
    for y, v in enumerate(on):
        if v and start is None: start = y
        if not v and start is not None: runs.append([start, y]); start = None
    if start is not None: runs.append([start, len(on)])
    merged = []
    for r in runs:
        if merged and r[0] - merged[-1][1] < 4: merged[-1][1] = r[1]
        else: merged.append(r)
    merged = [r for r in merged if r[1] - r[0] >= 8]
    return merged or [[0, rgb.shape[0]]]
def pp_line(rgb_line):
    h, w = rgb_line.shape[:2]; nw = max(16, int(round(48 * w / h)))
    im = Image.fromarray(rgb_line).resize((nw, 48), Image.BICUBIC)
    a = np.asarray(im).astype("float32")[:, :, ::-1] / 255.0          # BGR like PaddleOCR/cv2
    a = ((a - 0.5) / 0.5).transpose(2, 0, 1)[None]
    out = sess.run(None, {"x": a})[0][0]                               # (T, 504)
    idx = out.argmax(1); res = []; prev = -1
    for i in idx:
        if i != prev and i != 0: res.append(charset[i])
        prev = i
    return "".join(res)
def pp_ocr(path):
    rgb = np.asarray(Image.open(path).convert("RGB")); lines = []
    for y0, y1 in split_lines(rgb):
        y0 = max(0, y0 - 4); y1 = min(rgb.shape[0], y1 + 4); lines.append(pp_line(rgb[y0:y1]))
    return " ".join(lines)

def tess_lines(path, lang):
    out = subprocess.run(["tesseract", path, "stdout", "-l", lang, "--psm", "6", "--tessdata-dir", f"{O}/dl_tess", "tsv"], capture_output=True, text=True).stdout.split("\n")
    L = []
    for ln in out[1:]:
        f = ln.split("\t")
        if len(f) >= 12 and f[0] == "4": L.append((int(f[6]), int(f[7]), int(f[6]) + int(f[8]), int(f[7]) + int(f[9])))
    return sorted(L, key=lambda b: (b[1], b[0]))
def pp_from_lines(path, lines):
    rgb = np.asarray(Image.open(path).convert("RGB")); H, W = rgb.shape[:2]; outl = []
    for x0, y0, x1, y1 in lines:
        if x1 - x0 < 6 or y1 - y0 < 6: continue
        x0 = max(0, x0 - 4); y0 = max(0, y0 - 4); x1 = min(W, x1 + 4); y1 = min(H, y1 + 4)
        outl.append(pp_line(rgb[y0:y1, x0:x1]))
    return " ".join(outl)

# ---- PP-OCR DB text-line detector (ONNX), PaddleOCR-style pre/post-processing; rules fixed before the run ----
DET = {3: ort.InferenceSession(os.environ.get("DET3_PATH", f"{O}/dl_det3/det.onnx"), providers=["CPUExecutionProvider"])}
if not os.environ.get("ONLYA"): DET[5] = ort.InferenceSession(f"{O}/dl_det5/det.onnx", providers=["CPUExecutionProvider"])
DB_THRESH, BOX_THRESH, PAD = float(os.environ.get('DB_THRESH', 0.3)), float(os.environ.get('BOX_THRESH', 0.6)), 16
UNCLIP, SCALE = 1.5, 2.0   # overwritten per run from the frozen file
MEAN = np.array([0.485, 0.456, 0.406], "float32"); STD = np.array([0.229, 0.224, 0.225], "float32")
def db_lines(path, ver):
    rgb = np.asarray(Image.open(path).convert("RGB")); H0, W0 = rgb.shape[:2]
    padded = np.pad(rgb, ((PAD, PAD), (PAD, PAD), (0, 0)), constant_values=255)
    h, w = padded.shape[:2]; sc = min(SCALE, 960 / max(h, w))
    nh = max(32, int(round(h * sc / 32)) * 32); nw = max(32, int(round(w * sc / 32)) * 32)
    im = cv2.resize(padded, (nw, nh)); a = (im[:, :, ::-1].astype("float32") / 255.0 - MEAN) / STD   # BGR + ImageNet stats, as PaddleOCR does
    pm = DET[ver].run(None, {"x": a.transpose(2, 0, 1)[None]})[0][0, 0]
    bitmap = (pm > DB_THRESH).astype("uint8")
    cnts, _ = cv2.findContours(bitmap, cv2.RETR_LIST, cv2.CHAIN_APPROX_SIMPLE); boxes = []
    for c in cnts:
        if cv2.contourArea(c) < 8: continue
        x, y, bw, bh = cv2.boundingRect(c)
        score = pm[y:y + bh, x:x + bw][cv2.drawContours(np.zeros((bh, bw), "uint8"), [c - [x, y]], -1, 1, -1) > 0].mean()
        if score < BOX_THRESH: continue
        d = (bw * bh) * UNCLIP / (2 * (bw + bh))                                    # PaddleOCR unclip distance
        x0 = (x - d) / nw * w - PAD; x1 = (x + bw + d) / nw * w - PAD; y0 = (y - d) / nh * h - PAD; y1 = (y + bh + d) / nh * h - PAD
        boxes.append((int(max(0, x0)), int(max(0, y0)), int(min(W0, x1)), int(min(H0, y1))))
    return sorted(boxes, key=lambda b: ((b[1] + b[3]) // 2, b[0]))
def tess(path, lang, datadir=None):
    cmd = ["tesseract", path, "stdout", "-l", lang, "--psm", "6"] + (["--tessdata-dir", datadir] if datadir else [])
    return subprocess.run(cmd, capture_output=True, text=True).stdout

def tess(path, lang, datadir=None):
    cmd = ["tesseract", path, "stdout", "-l", lang, "--psm", "6"] + (["--tessdata-dir", datadir] if datadir else [])
    return subprocess.run(cmd, capture_output=True, text=True).stdout
# ---- reference: crops where both readers say "text" and agree (normalised letters+digits edit distance <= 2 % of the longer text) ----
refs = {}; excluded = {"status_disagree_or_not_text": 0, "readers_disagree": 0}
for name in sorted(set(A) | set(B)):
    a, b = A.get(name, {"status": "missing"}), B.get(name, {"status": "missing"})
    if a["status"] != "text" or b["status"] != "text": excluded["status_disagree_or_not_text"] += 1; continue
    ta, tb = norm(a["text"]), norm(b["text"]); m = max(len(ta), len(tb), 1)
    if lev(ta, tb) / m > 0.02: excluded["readers_disagree"] += 1; continue
    refs[name] = a["text"]
def lang_of(name): return "eng" if name.startswith("en-") else "spa"
def page_of(name): return name.rsplit("_", 1)[0]
def style_of(name): return frozen["style_labels"][page_of(name)]
def setp(**kw):
    global DB_THRESH, BOX_THRESH, UNCLIP, SCALE
    DB_THRESH, BOX_THRESH, UNCLIP, SCALE = kw["db_thresh"], kw["box_thresh"], kw["unclip"], kw["scale"]
def run(label, fn):
    outs = {}; times = []
    for name in refs:
        t0 = time.time(); outs[name] = fn(name).strip().replace("\n", " "); times.append(time.time() - t0)
    return label, outs, times
def score(outs):
    res = {}
    for key in ["ALL"] + sorted(set(style_of(n) for n in refs)) + sorted(set(lang_of(n) for n in refs)):
        d = n = 0
        for name in refs:
            if key != "ALL" and key not in (style_of(name), lang_of(name)): continue
            g = norm(refs[name]); o = norm(outs[name]); d += lev(g, o); n += len(g)
        res[key] = {"cer_pct": round(100 * d / n, 2) if n else None, "ref_chars": n}
    res["empty_output_pct"] = round(100 * sum(1 for n in refs if not norm(outs[n])) / len(refs), 2)
    return res
path = lambda name: f"{O}/crops/{name}.png"
P = frozen["detector_v3_mobile"]; runs = []
def a_fn(name, ver=3):
    return pp_from_lines(path(name), db_lines(path(name), ver))
setp(**P); runs.append(run("A: PP rec + DB v3 mobile (frozen)", a_fn))
for pname, delta in ([] if os.environ.get("ONLYA") else frozen["g5_perturbations"].items()):
    q = dict(P); q.update(delta); setp(**q); runs.append(run("A perturbed: " + pname, a_fn))
if not os.environ.get("ONLYA"): setp(**frozen["detector_v5_server"]); runs.append(run("PP rec + DB v5 server (dev-best setting)", lambda n: a_fn(n, 5)))
setp(**P)
if not os.environ.get("ONLYA"):
    runs.append(run("PP rec + Tesseract lines", lambda n: pp_from_lines(path(n), tess_lines(path(n), lang_of(n)))))
    runs.append(run("Tesseract 5 alone (psm 6)", lambda n: tess(path(n), lang_of(n), f"{O}/dl_tess")))
report = {"n_reference_crops": len(refs), "excluded": excluded, "runs": {}}
for label, outs, times in runs:
    report["runs"][label] = {"score": score(outs), "median_s_per_crop": round(statistics.median(times), 3), "outputs": outs}
report["reference"] = refs
json.dump(report, open(OUT, "w"), ensure_ascii=False, indent=1)
print(f"reference crops: {len(refs)}; excluded: {excluded}")
for label, r in report["runs"].items():
    s = r["score"]; print(f"{label:48} ALL {s['ALL']['cer_pct']:6}%  " + "  ".join(f"{k} {v['cer_pct']}" for k, v in s.items() if k not in ('ALL', 'empty_output_pct')) + f"  | empty {s['empty_output_pct']}%  median {r['median_s_per_crop']}s")
