# Rescue end-to-end study, step 2 (run once, frozen formulas). usage: analyze_rescue_e2e.py <scratchpad> <frozen.json> <out_results.json> <sheet_dir>
import sys, json, os
import numpy as np
from PIL import Image, ImageDraw
SC, FZ, OUT, SHEETS = sys.argv[1:5]; R = SC + "/rescue_e2e"; fz = json.load(open(FZ)); os.makedirs(SHEETS, exist_ok=True)
pages = [(p, st) for st, ps in fz["pages"].items() for p in ps]
def blocks(arm, p):
    f = f"{R}/raw_{arm}/{p}#raw.json"
    return None if not os.path.exists(f) else sorted(tuple(b["rect"].values()) for b in json.load(open(f))["blocks"])
exp = {}
for e in fz["expected_rescued_blocks"]: exp.setdefault(e["page"], []).append(tuple(e["rect"]))
res = {"M0_instrument": {"ok": True, "differences": []}, "M1_failures": [], "M2_collateral": {}, "M3_cleaned": [], "M4_residual": {}, "pages": len(pages)}
img = lambda arm, p: np.array(Image.open(f"{R}/out_{arm}/{p}_clean.jpg").convert("L")).astype(int) if os.path.exists(f"{R}/out_{arm}/{p}_clean.jpg") else None
for p, st in pages:
    a, b = blocks("A", p), blocks("B", p)
    if a is None or b is None: res["M1_failures"].append({"page": p, "A_missing": a is None, "B_missing": b is None}); continue
    got = sorted(set(a) - set(b)); want = sorted(exp.get(p, []))
    if got != want or (set(b) - set(a)): res["M0_instrument"]["ok"] = False; res["M0_instrument"]["differences"].append({"page": p, "got": got, "want": want})
    ia, ib = img("A", p), img("B", p)
    if ia is None or ib is None: res["M1_failures"].append({"page": p, "A_image_missing": ia is None, "B_image_missing": ib is None}); continue
    H, W = ia.shape; zone = np.zeros((H, W), bool)
    for x1, y1, x2, y2 in want: zone[max(y1 - 136, 0):y2 + 136, max(x1 - 136, 0):x2 + 136] = True
    diff = ia != ib; res["M2_collateral"][p] = {"stratum": st, "changed_outside_zone": int((diff & ~zone).sum()), "changed_inside_zone": int((diff & zone).sum()), "has_rescued": bool(want)}
    for r in want:
        x1, y1, x2, y2 = r; d = np.abs(ia[y1:y2, x1:x2] - ib[y1:y2, x1:x2]); frac = float((d > 24).mean())
        res["M3_cleaned"].append({"page": p, "stratum": st, "rect": list(r), "frac_changed": round(frac, 3), "cleaned": frac >= 0.10})
    ra = f"{R}/res_A/{p}.json"; rb = f"{R}/res_B/{p}.json"
    if os.path.exists(ra) and os.path.exists(rb): res["M4_residual"][p] = {"stratum": st, "A": json.load(open(ra))["residual_count"], "B": json.load(open(rb))["residual_count"]}
    # crop sheet: original | B | A for every rescued block
    for k, (x1, y1, x2, y2) in enumerate(want):
        m = 20; box = (max(x1 - m, 0), max(y1 - m, 0), min(x2 + m, W), min(y2 + m, H))
        o = Image.open(f"{SC}/gate/in/{p}.jpg").convert("RGB"); ca = Image.open(f"{R}/out_A/{p}_clean.jpg").convert("RGB"); cb = Image.open(f"{R}/out_B/{p}_clean.jpg").convert("RGB")
        tiles = [t.crop(box) for t in (o, cb, ca)]; s = max(1, min(4, int(360 / max(tiles[0].size)))); tiles = [t.resize((t.width * s, t.height * s), Image.NEAREST) for t in tiles]
        sheet = Image.new("RGB", (sum(t.width for t in tiles) + 20, tiles[0].height + 18), (235, 235, 235)); d = ImageDraw.Draw(sheet); d.text((3, 2), f"{p} {list(want[k])}  original | B (no rescue) | A (rescue)", fill=(0, 0, 160))
        x = 0
        for t in tiles: sheet.paste(t, (x, 18)); x += t.width + 10
        sheet.save(f"{SHEETS}/{p}__{k}.png")
c = [v for v in res["M2_collateral"].values()]
res["M2_summary"] = {"pages_with_changes_outside_zone": [p for p, v in res["M2_collateral"].items() if v["changed_outside_zone"] > 0], "pages_without_rescue_not_identical": [p for p, v in res["M2_collateral"].items() if not v["has_rescued"] and (v["changed_outside_zone"] + v["changed_inside_zone"]) > 0]}
mg = [x for x in res["M3_cleaned"] if x["stratum"] == "manga_recommended"]; ot = [x for x in res["M3_cleaned"] if x["stratum"] != "manga_recommended"]
res["M3_summary"] = {"manga": [sum(x["cleaned"] for x in mg), len(mg)], "other": [sum(x["cleaned"] for x in ot), len(ot)]}
sm = lambda st, arm: sum(v[arm] for v in res["M4_residual"].values() if v["stratum"] == st)
res["M4_summary"] = {"manga_A": sm("manga_recommended", "A"), "manga_B": sm("manga_recommended", "B"), "other_A": sm("other_aged_print", "A"), "other_B": sm("other_aged_print", "B")}
mech = res["M0_instrument"]["ok"] and not res["M1_failures"] and not res["M2_summary"]["pages_with_changes_outside_zone"] and not res["M2_summary"]["pages_without_rescue_not_identical"] and res["M4_summary"]["manga_A"] <= res["M4_summary"]["manga_B"] and (len(mg) == 0 or res["M3_summary"]["manga"][0] * 2 >= len(mg))
res["mechanical_rules_met_before_visual_check"] = bool(mech)
json.dump(res, open(OUT, "w"), indent=1); print(json.dumps({k: res[k] for k in ("pages", "M0_instrument", "M1_failures", "M2_summary", "M3_summary", "M4_summary", "mechanical_rules_met_before_visual_check")}, indent=1))
