# Complexity audit, step 1: context images for the taggers. usage: make_tag_items.py <e2e_dir> <meta_hidden.json> <labelsA.json> <labelsB.json> <out_dir>
import sys, json, random, os
from PIL import Image, ImageDraw
E, META, LA, LB, OUT = sys.argv[1:6]
M = json.load(open(META)); A = json.load(open(LA)); B = json.load(open(LB)); os.makedirs(OUT + "/pairs", exist_ok=True)
ids = sorted(i for i, m in M.items() if m["group"] == "ENES" and A[i]["label"] == B[i]["label"] == "story_text_cleaned")
random.Random(20261205).shuffle(ids); json.dump(ids, open(OUT + "/item_ids.json", "w"))
for iid in ids:
    p = M[iid]["page"]; x0, y0, x1, y1 = M[iid]["box"]; mg = 60
    im = Image.open(f"{E}/in/{p}.jpg").convert("RGB"); W, H = im.size
    box = (max(0, x0 - mg), max(0, y0 - mg), min(W, x1 + mg), min(H, y1 + mg)); c = im.crop(box)
    d = ImageDraw.Draw(c); d.rectangle((x0 - box[0], y0 - box[1], x1 - box[0], y1 - box[1]), outline=(255, 0, 0), width=2)
    s = max(1, min(4, 520 / max(c.width, c.height))); c = c.resize((int(c.width * s), int(c.height * s)), Image.BICUBIC)
    out = Image.new("RGB", (c.width, c.height + 20), (235, 235, 235)); ImageDraw.Draw(out).text((4, 3), iid, fill=(200, 0, 0)); out.paste(c, (0, 20)); out.save(f"{OUT}/pairs/{iid}.png")
print(len(ids), "items")
