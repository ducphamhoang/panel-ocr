# Adaptive fill study (try-and-check variant): add F6/F7 to the table. Frozen: adaptive_check_frozen_v01.json
# usage: add_check_features.py <scratchpad> <items.json> <table.json> <out_table.json>
import sys, json, re
import numpy as np, cv2
SC, ITEMS, TABLE, OUT = sys.argv[1:5]
items = {i["id"]: i for i in json.load(open(ITEMS))}; table = json.load(open(TABLE)); res = []
for t in table:
    it = items[t["id"]]; page = it["image"].rsplit("/", 1)[1][:-4]; b1dir = f"{SC}/stage2/out_b1" if it["set"] == "stage2" else f"{SC}/manga/out_b1"
    orig = cv2.imread(it["image"], cv2.IMREAD_GRAYSCALE); out = cv2.imread(f"{b1dir}/{page}_clean.jpg", cv2.IMREAD_GRAYSCALE); H, W = orig.shape
    if out.shape != orig.shape: out = cv2.resize(out, (W, H))
    raw = cv2.imread(it["raw_mask_png"], cv2.IMREAD_UNCHANGED)
    if raw.ndim == 3: raw = raw[:, :, -1] if raw.shape[2] == 4 else raw[:, :, 0]
    if raw.shape != (H, W): raw = cv2.resize(raw, (W, H), interpolation=cv2.INTER_NEAREST)
    x0, y0, x1, y1 = it["region_rect"]; x0, y0, x1, y1 = max(0, x0), max(0, y0), min(W, x1), min(H, y1)
    m = raw[y0:y1, x0:x1] > 0; o = orig[y0:y1, x0:x1].astype(int); c = out[y0:y1, x0:x1].astype(int)
    dark = m & (o < 110)
    f6 = float((c[dark] < 110).mean()) if dark.sum() >= 10 else 0.0
    f7 = float((np.abs(c[m] - o[m]) < 30).mean()) if m.sum() >= 10 else 1.0
    t = dict(t); t["F6_survival"] = f6; t["F7_untouched"] = f7; res.append(t)
json.dump(res, open(OUT, "w"), indent=1); print(len(res), "items with F6/F7")
