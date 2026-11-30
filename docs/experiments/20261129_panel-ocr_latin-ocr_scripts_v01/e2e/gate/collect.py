# Gate measurement, step 2: rescued blocks (G1 minus G0), review images. usage: collect.py <scratchpad> <gate_frozen.json> <out_dir>
import sys, json, os, random
from PIL import Image, ImageDraw
SC, FZ, OUT = sys.argv[1:4]; G = SC + "/gate"; fz = json.load(open(FZ)); os.makedirs(OUT + "/review", exist_ok=True); rescued = []
for p, grp in sorted(fz["pages"].items()):
    b0 = {tuple(b["rect"].values()) for b in json.load(open(f"{G}/raw_g0/{p}#raw.json"))["blocks"]}
    for b in json.load(open(f"{G}/raw_g1/{p}#raw.json"))["blocks"]:
        r = tuple(b["rect"].values())
        if r not in b0: rescued.append({"page": p, "group": grp, "rect": list(r), "confidence": round(b["confidence"], 3), "coverage": round(b["mask_coverage"], 4)})
rnd = random.Random(20261211); sel = []; byg = {}
for r in rescued: byg.setdefault(r["group"], []).append(r)
if len(rescued) <= 300: sel = rescued; [r.update(weight=1.0) for r in sel]
else:
    for g, lst in byg.items():
        k = max(1, round(300 * len(lst) / len(rescued))); pick = lst if len(lst) <= k else rnd.sample(lst, k)
        for r in pick: r["weight"] = len(lst) / len(pick)
        sel += pick
for k, r in enumerate(sel): r["id"] = f"b{k:03d}"
meta = {r["id"]: r for r in sel}; json.dump(meta, open(OUT + "/meta_hidden.json", "w"), indent=1)
for r in sel:
    im = Image.open(f"{G}/in/{r['page']}.jpg").convert("RGB"); W, H = im.size; x1, y1, x2, y2 = r["rect"]; mg = 25
    box = (max(0, x1 - mg), max(0, y1 - mg), min(W, x2 + mg), min(H, y2 + mg)); c = im.crop(box); d = ImageDraw.Draw(c); d.rectangle((x1 - box[0], y1 - box[1], x2 - box[0], y2 - box[1]), outline=(255, 0, 0), width=1)
    s = max(1, min(5, 320 / max(c.size))); c = c.resize((int(c.width * s), int(c.height * s)), Image.BICUBIC); o = Image.new("RGB", (max(c.width, 140), c.height + 16), (235, 235, 235)); ImageDraw.Draw(o).text((3, 2), r["id"], fill=(0, 0, 200)); o.paste(c, (0, 16)); o.save(f"{OUT}/review/{r['id']}.png")
ids = [r["id"] for r in sel]; random.Random(20261211).shuffle(ids); json.dump(ids, open(OUT + "/review/item_ids.json", "w"))
print("rescued", len(rescued), "| per group", {g: len(v) for g, v in byg.items()}, "| reviewed", len(sel))
