# Rescue EN-3: stage 1 summary and stage-2 page selection (run once). usage: select_stage2.py <scratchpad> <frozen.json> <out_summary.json>
import sys, json, os, math, csv
SC, FZ, OUT = sys.argv[1:4]; R = SC + "/rescue3"; fz = json.load(open(FZ))
meta = {p["file"].replace(".jpg", ""): p for p in fz["pages"]}
pages = sorted(meta)
def blocks(arm, p):
    f = f"{R}/s1_raw_{arm}/{p}#raw.json"
    return None if not os.path.exists(f) else {tuple(b["rect"].values()): b for b in json.load(open(f))["blocks"]}
res = {"pages": len(pages), "instrument_ok": True, "problems": [], "missing": [], "rescued": [], "per_page": {}}
for p in pages:
    a, b = blocks("A", p), blocks("B", p)
    if a is None or b is None: res["missing"].append(p); continue
    if set(b) - set(a): res["instrument_ok"] = False; res["problems"].append({"page": p, "in_B_not_A": [list(r) for r in set(b) - set(a)]})
    rs = sorted(set(a) - set(b))
    for r in rs:
        if not (a[r]["confidence"] >= 0.7 and a[r]["mask_coverage"] < 0.1): res["instrument_ok"] = False; res["problems"].append({"page": p, "rect": list(r), "conf": a[r]["confidence"], "cov": a[r]["mask_coverage"]})
        res["rescued"].append({"page": p, "group": f'{meta[p]["language"]}-{meta[p]["type"]}', "rect": list(r), "confidence": round(a[r]["confidence"], 3), "coverage": round(a[r]["mask_coverage"], 4)})
    res["per_page"][p] = len(rs)
def wilson(k, n, z=1.96):
    if n == 0: return [0, 0]
    ph = k / n; d = 1 + z * z / n; c = ph + z * z / (2 * n); h = z * math.sqrt(ph * (1 - ph) / n + z * z / (4 * n * n)); return [round((c - h) / d, 3), round((c + h) / d, 3)]
groups = {}
for p in pages:
    g = f'{meta[p]["language"]}-{meta[p]["type"]}'; d = groups.setdefault(g, {"pages": 0, "pages_with_rescue": 0, "rescued_blocks": 0})
    d["pages"] += 1; n = res["per_page"].get(p, 0); d["pages_with_rescue"] += n > 0; d["rescued_blocks"] += n
for g, d in groups.items(): d["wilson95_pages_with_rescue"] = wilson(d["pages_with_rescue"], d["pages"])
res["groups"] = groups; res["rescued_total"] = len(res["rescued"]); res["pages_with_rescue"] = sum(1 for v in res["per_page"].values() if v > 0)
res["wilson95_pages_with_rescue"] = wilson(res["pages_with_rescue"], len(pages))
with_r = sorted(p for p, v in res["per_page"].items() if v > 0); without = [p for p in pages if res["per_page"].get(p, 0) == 0][:3]
res["stage2_pages"] = with_r + without; res["stage2_controls"] = without
json.dump(res, open(OUT, "w"), indent=1)
print(json.dumps({k: res[k] for k in ("pages", "instrument_ok", "missing", "rescued_total", "pages_with_rescue", "wilson95_pages_with_rescue", "groups", "stage2_controls")}, indent=1)); print("stage2 pages:", len(res["stage2_pages"]))
