# Damage re-grading, pixel metric CC (frozen in damage_frozen_v01.json). usage: pixel_damage.py <e2e_dir> <scan.json> <meta_hidden.json> <out.json>
import sys, json
import numpy as np, cv2
from PIL import Image
E, SCAN, META, OUT = sys.argv[1:5]
S = json.load(open(SCAN)); M = json.load(open(META)); res = {}
for iid, m in M.items():
    p = m["page"]; x0, y0, x1, y1 = m["box"]
    o = cv2.cvtColor(np.asarray(Image.open(f"{E}/in/{p}.jpg").convert("RGB")), cv2.COLOR_RGB2GRAY)
    c = np.asarray(Image.open(f"{E}/out/{p}_clean.jpg").convert("L"))
    if c.shape != o.shape: c = cv2.resize(c, (o.shape[1], o.shape[0]))
    H, W = o.shape
    def rect(mask, a, b, c_, d, m_):
        mask[max(0, b - m_):min(H, d + m_), max(0, a - m_):min(W, c_ + m_)] = True
    outer = np.zeros((H, W), bool); inner = np.zeros((H, W), bool); text = np.zeros((H, W), bool)
    rect(outer, x0, y0, x1, y1, 18); rect(inner, x0, y0, x1, y1, 6)
    for l in S[p]["lines"]: rect(text, *l["box"], 6)
    ring = outer & ~inner & ~text
    n = int(ring.sum())
    if n == 0: res[iid] = {"CC": None, "ring_px": 0}; continue
    d = int(((o < 110) & (c > 160) & ring).sum()); v = int(((o > 160) & (c < 110) & ring).sum())
    res[iid] = {"CC": round(100 * (d + v) / n, 3), "destroyed_pct": round(100 * d / n, 3), "invented_pct": round(100 * v / n, 3), "ring_px": n}
json.dump(res, open(OUT, "w"), indent=1); print(len(res), "items")
