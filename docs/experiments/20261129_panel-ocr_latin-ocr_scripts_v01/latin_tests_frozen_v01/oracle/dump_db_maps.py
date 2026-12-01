# COPY of the adjudicator's dump script (scratchpad fable_adj/dump_maps.py, 2026-12-01), committed
# as the provenance of the maps.bin/expected.txt format read by the opt-in differential in
# lo2_latin_lines.rs. It runs the real detector and needs local crops and models; it is NOT run
# in CI. Usage: python dump_db_maps.py <scratch root with ocrlab/, heldout/, rescue3/> <repo> <out dir>
# Pinned: Python 3.13.18, opencv-python-headless 5.1.0.95, numpy 2.5.5, Pillow 13.0.0, onnxruntime 1.32.0.
# Its expected.txt holds the measured script's kept boxes (numpy f32 pairwise score); spec 16.57 item 7(d)
# measured 0 decision flips against the ratified f64-mean-cast rule on these maps.
# Dump real DB probability maps + the reference's (OpenCV) kept boxes, and measure score/area margins.
import sys, json, os, struct
import numpy as np, cv2
from PIL import Image
SC, REPO, OUTD = sys.argv[1:4]
D = REPO + "/docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01"
src = open(D + "/order/ocr_heldout2.py").read(); src = src[:src.index("import subprocess, time, statistics")]
src = src.replace('O, FROZEN, RA, RB, OUT = sys.argv[1:6]; G = O + "/g8"', 'O = SC + "/ocrlab"; G = O + "/g8"')
ns = {"sys": sys, "SC": SC}; exec(compile(src, "ref", "exec"), ns)
DET, P, MEAN, STD, detect = ns["DET"], ns["P"], ns["MEAN"], ns["STD"], ns["detect"]
def pm_of(rgb):  # copy of detect() up to DET.run
    pd = np.pad(rgb, ((16, 16), (16, 16), (0, 0)), constant_values=255); h, w = pd.shape[:2]; sc = min(P["scale"], 960 / max(h, w))
    nh = max(32, int(round(h * sc / 32)) * 32); nw = max(32, int(round(w * sc / 32)) * 32)
    a = (cv2.resize(pd, (nw, nh))[:, :, ::-1].astype("float32") / 255.0 - MEAN) / STD
    return DET.run(None, {"x": a.transpose(2, 0, 1)[None].astype("float32")})[0][0, 0], w, h
load = lambda p: np.asarray(Image.open(p).convert("RGB"))
work = []
for n in sorted(os.listdir(SC + "/ocrlab/crops2")): work.append(("h2:" + n, load(f"{SC}/ocrlab/crops2/{n}")))
for n in sorted(os.listdir(SC + "/heldout/crops")): work.append(("h1:" + n, load(f"{SC}/heldout/crops/{n}")))
fz = json.load(open(D + "/e2e/rescue_en3/rescue_en3_frozen_v01.json"))
for p in sorted(x["file"].replace(".jpg", "") for x in fz["pages"]):
    j = json.load(open(f"{SC}/rescue3/s1_raw_B/{p}#raw.json")); rgb = load(f"{SC}/rescue3/in/{p}.jpg"); Hh, Ww = rgb.shape[:2]
    for i, b in enumerate(j["blocks"]):
        r = b["rect"]; x1, y1, x2, y2 = max(0, r["x1"] - 2), max(0, r["y1"] - 2), min(Ww, r["x2"] + 5), min(Hh, r["y2"] + 2)
        if x2 > x1 and y2 > y1: work.append((f"g7:{p}#{i}", rgb[y1:y2, x1:x2].copy()))
os.makedirs(OUTD, exist_ok=True); idx = []
ncont = 0; nkept = 0; n_area = 0; n_score = 0; min_sm = (9, None); min_am = (9, None); f64_flip = 0; maxdiff = 0.0; comp_only_flip = 0; holes = 0
bin_out = open(OUTD + "/maps.bin", "wb")
for name, rgb in work:
    pm, w, h = pm_of(rgb); H0, W0 = rgb.shape[:2]; nh, nw = pm.shape
    _, axis = detect(rgb)
    cs, hier = cv2.findContours((pm > P["db_thresh"]).astype("uint8"), cv2.RETR_CCOMP, cv2.CHAIN_APPROX_SIMPLE)
    cs2, _ = cv2.findContours((pm > P["db_thresh"]).astype("uint8"), cv2.RETR_LIST, cv2.CHAIN_APPROX_SIMPLE)
    nlab, lab = cv2.connectedComponents((pm > P["db_thresh"]).astype("uint8"), connectivity=8)
    for c in cs2:
        ncont += 1; ar = cv2.contourArea(c)
        if abs(ar - 8) < min_am[0]: min_am = (abs(ar - 8), name)
        if ar < 8: n_area += 1; continue
        x, y, bw, bh = cv2.boundingRect(c)
        m = cv2.drawContours(np.zeros((bh, bw), "uint8"), [c - [x, y]], -1, 1, -1) > 0
        v = pm[y:y+bh, x:x+bw][m]; s32 = v.mean(); s64 = float(v.astype("float64").mean())
        maxdiff = max(maxdiff, abs(float(s32) - s64))
        if (s32 < P["box_thresh"]) != (np.float32(s64) < np.float32(P["box_thresh"])) or (s32 < P["box_thresh"]) != (s64 < P["box_thresh"]): f64_flip += 1
        if abs(float(s32) - 0.6) < min_sm[0]: min_sm = (abs(float(s32) - 0.6), name)
        # wrong-but-plausible implementation: mean over the component's own pixels only
        l = lab[c[0][0][1], c[0][0][0]]; cm = lab[y:y+bh, x:x+bw] == l
        if cm.any():
            if (pm[y:y+bh, x:x+bw][cm].mean() < P["box_thresh"]) != (s32 < P["box_thresh"]): comp_only_flip += 1
        if s32 < P["box_thresh"]: n_score += 1; continue
        nkept += 1
    holes += int((hier[0][:, 3] >= 0).sum()) if hier is not None else 0
    bin_out.write(struct.pack("<6I", nw, nh, w, h, W0, H0)); bin_out.write(pm.astype("<f4").tobytes())
    idx.append({"name": name, "boxes": [list(b) for b in axis]})
bin_out.close(); json.dump(idx, open(OUTD + "/expected.json", "w"))
# flat text form for the Rust side: one line per map: n then 4n ints (cv2 order)
with open(OUTD + "/expected.txt", "w") as f:
    for e in idx: f.write(" ".join(str(v) for v in [len(e["boxes"])] + [q for b in e["boxes"] for q in b]) + "\n")
print(json.dumps({"maps": len(work), "contours_RETR_LIST": ncont, "hole_contours": holes, "dropped_area_lt_8": n_area, "dropped_score_lt_0.6": n_score, "kept": nkept,
  "min_abs_score_minus_0.6": min_sm, "min_abs_area_minus_8": min_am, "max_abs_f32pairwise_minus_f64_mean": maxdiff, "decisions_flipped_by_f64_mean": f64_flip,
  "decisions_flipped_by_component_pixels_only_mean": comp_only_flip}, indent=1))
