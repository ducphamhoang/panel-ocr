# Complexity audit, step 2: automatic features F1-F4 per item. usage: features.py <e2e_dir> <meta_hidden.json> <ids.json> <out.json>
import sys, json
E, META, IDS, OUT = sys.argv[1:5]
M = json.load(open(META)); ids = json.load(open(IDS)); res = {}
def ov(a, b): return max(min(a[2], b[2]) - max(a[0], b[0]), 0) * max(min(a[3], b[3]) - max(a[1], b[1]), 0)
def gap(a, b):
    dx = max(b[0] - a[2], a[0] - b[2], 0); dy = max(b[1] - a[3], a[1] - b[3], 0); return (dx * dx + dy * dy) ** 0.5
for iid in ids:
    p = M[iid]["page"]; box = M[iid]["box"]
    md = json.load(open(f"{E}/cache/{p}#mask_data.json")); cj = json.load(open(f"{E}/cache/{p}#clean.json")); rw = json.load(open(f"{E}/cache/{p}#raw.json"))["blocks"]
    best = None
    for r in md["regions"]:
        rr = r["rect"]; rect = (rr["x1"], rr["y1"], rr["x2"], rr["y2"]); o = ov(box, rect)
        if o > 0 and (best is None or o > best[0]): best = (o, r)
    tb = [(b["rect"]["x1"], b["rect"]["y1"], b["rect"]["x2"], b["rect"]["y2"]) for b in cj["text_boxes"]]
    cov = max(tb, key=lambda t: ov(box, t), default=None)
    if cov is None or ov(box, cov) == 0: res[iid] = {"has_box": False}; continue
    others = [t for t in tb if t != cov]; gaps = sorted(gap(cov, t) for t in others)
    rb = max(rw, key=lambda b: ov(box, (b["rect"]["x1"], b["rect"]["y1"], b["rect"]["x2"], b["rect"]["y2"])), default=None)
    w, h = cov[2] - cov[0], cov[3] - cov[1]
    res[iid] = {"has_box": True, "F1_std": round(best[1]["std_deviation"], 2) if best else None, "failed": bool(best[1]["failed"]) if best else None,
                "F2_nearest_gap_px": round(gaps[0], 1) if gaps else 9999.0, "F2_count_40": sum(g <= 40 for g in gaps), "F2_count_256": sum(g <= 256 for g in gaps),
                "F3_mask_coverage": round(float(rb["mask_coverage"]), 4) if rb else None, "F4_aspect": round(h / max(w, 1), 3)}
json.dump(res, open(OUT, "w"), indent=1); print(len(res), "items;", sum(1 for v in res.values() if not v["has_box"]), "without a covering text box")
