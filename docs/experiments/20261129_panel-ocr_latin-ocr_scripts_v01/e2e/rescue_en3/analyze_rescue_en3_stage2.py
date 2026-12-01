# Rescue EN-3 stage 2, step 2 (run once, frozen formulas). usage: analyze_rescue_en2.py <scratchpad> <out_results.json> <sheet_dir>
import sys, json, os
import numpy as np
from PIL import Image, ImageDraw
SC, OUT, SHEETS = sys.argv[1:4]; R = SC + "/rescue3/s2"; os.makedirs(SHEETS, exist_ok=True)
pages = [l.strip() for l in open(R + "/pages.txt") if l.strip()]
def blocks(arm, p):
    f = f"{R}/raw_{arm}/{p}#raw.json"
    return None if not os.path.exists(f) else {tuple(b["rect"].values()): b for b in json.load(open(f))["blocks"]}
res = {"pages": len(pages), "M0_instrument": {"ok": True, "problems": []}, "M1_failures": [], "M2": {}, "M3_touched": [], "M4_residual": {}, "rescued": []}
img = lambda arm, p: np.array(Image.open(f"{R}/out_{arm}/{p}_clean.jpg").convert("L")).astype(int) if os.path.exists(f"{R}/out_{arm}/{p}_clean.jpg") else None
for p in pages:
    a, b = blocks("A", p), blocks("B", p); ia, ib = img("A", p), img("B", p)
    if a is None or b is None or ia is None or ib is None: res["M1_failures"].append(p); continue
    if set(b) - set(a): res["M0_instrument"]["ok"] = False; res["M0_instrument"]["problems"].append({"page": p, "in_B_not_A": [list(r) for r in set(b) - set(a)]})
    resc = sorted(set(a) - set(b))
    for r in resc:
        if not (a[r]["confidence"] >= 0.7 and a[r]["mask_coverage"] < 0.1): res["M0_instrument"]["ok"] = False; res["M0_instrument"]["problems"].append({"page": p, "rect": list(r), "conf": a[r]["confidence"], "cov": a[r]["mask_coverage"]})
        res["rescued"].append({"page": p, "rect": list(r), "confidence": round(a[r]["confidence"], 3), "coverage": round(a[r]["mask_coverage"], 4)})
    H, W = ia.shape; zone = np.zeros((H, W), bool)
    for x1, y1, x2, y2 in resc: zone[max(y1 - 136, 0):y2 + 136, max(x1 - 136, 0):x2 + 136] = True
    diff = ia != ib
    res["M2"][p] = {"rescued": len(resc), "changed_outside_zone": int((diff & ~zone).sum()), "changed_inside_zone": int((diff & zone).sum())}
    for k, (x1, y1, x2, y2) in enumerate(resc):
        d = np.abs(ia[y1:y2, x1:x2] - ib[y1:y2, x1:x2]); res["M3_touched"].append({"page": p, "rect": [x1, y1, x2, y2], "touched": bool((d > 24).sum() >= 5)})
        m = 20; box = (max(x1 - m, 0), max(y1 - m, 0), min(x2 + m, W), min(y2 + m, H))
        o = Image.open(f"{R}/in/{p}.jpg").convert("RGB"); ca = Image.open(f"{R}/out_A/{p}_clean.jpg").convert("RGB"); cb = Image.open(f"{R}/out_B/{p}_clean.jpg").convert("RGB")
        tiles = [t.crop(box) for t in (o, cb, ca)]; s = max(1, min(4, int(360 / max(tiles[0].size)))); tiles = [t.resize((t.width * s, t.height * s), Image.NEAREST) for t in tiles]
        sh = Image.new("RGB", (sum(t.width for t in tiles) + 20, tiles[0].height + 18), (235, 235, 235)); dr = ImageDraw.Draw(sh); dr.text((3, 2), f"{p} {[x1, y1, x2, y2]}  original | B (no rescue) | A (rescue)", fill=(0, 0, 160)); x = 0
        for t in tiles: sh.paste(t, (x, 18)); x += t.width + 10
        sh.save(f"{SHEETS}/{p}__{k}.png")
    ra, rb = f"{R}/res_A/{p}.json", f"{R}/res_B/{p}.json"
    if os.path.exists(ra) and os.path.exists(rb): res["M4_residual"][p] = {"A": json.load(open(ra))["residual_count"], "B": json.load(open(rb))["residual_count"]}
res["M2_summary"] = {"pages_with_rescue": [p for p, v in res["M2"].items() if v["rescued"]], "pages_with_changes_outside_zone": [p for p, v in res["M2"].items() if v["changed_outside_zone"] > 0],
                     "pages_without_rescue_but_different": [p for p, v in res["M2"].items() if not v["rescued"] and v["changed_outside_zone"] + v["changed_inside_zone"] > 0]}
res["M4_summary"] = {"A": sum(v["A"] for v in res["M4_residual"].values()), "B": sum(v["B"] for v in res["M4_residual"].values())}
res["rescued_total"] = len(res["rescued"]); res["touched_total"] = sum(x["touched"] for x in res["M3_touched"])
json.dump(res, open(OUT, "w"), indent=1); print(json.dumps({k: res[k] for k in ("pages", "M0_instrument", "M1_failures", "M2_summary", "M4_summary", "rescued_total", "touched_total")}, indent=1))
