# Manga check, step 2: blind review images. usage: m_render.py <manga_dir> <prepared.json> <out_b0_dir> <out_b1_dir>
import sys, json, os, random
import cv2
from PIL import Image, ImageDraw
MG, PREP, B0, B1 = sys.argv[1:5]; P = json.load(open(PREP)); OUT = MG + "/render"; os.makedirs(OUT + "/review", exist_ok=True); mapping = {}; order = []
for it in P["sample"]:
    p = it["page"]; orig = cv2.imread(f"{MG}/in/{p}.jpg"); H, W = orig.shape[:2]; outs = {}
    for n, d in (("B0", B0), ("B1", B1)):
        im = cv2.imread(f"{d}/{p}_clean.jpg")
        if im.shape != orig.shape: im = cv2.resize(im, (W, H))
        outs[n] = im
    x0, y0, x1, y1 = it["box"]; mg = 12; box = (max(0, x0 - mg), max(0, y0 - mg), min(W, x1 + mg), min(H, y1 + mg))
    names = ["B0", "B1"]; rnd = random.Random(f"20261210-{it['id']}"); rnd.shuffle(names); mapping[it["id"]] = {"A": names[0], "B": names[1]}
    panels = [("ORIGINAL", orig), ("A", outs[names[0]]), ("B", outs[names[1]])]; crops = []
    for lab, im in panels:
        c = Image.fromarray(cv2.cvtColor(im[box[1]:box[3], box[0]:box[2]], cv2.COLOR_BGR2RGB)); s = max(1, min(4, 300 / max(c.width, c.height))); c = c.resize((int(c.width * s), int(c.height * s)), Image.BICUBIC)
        pn = Image.new("RGB", (c.width, c.height + 18), (235, 235, 235)); ImageDraw.Draw(pn).text((4, 2), lab, fill=(200, 0, 0)); pn.paste(c, (0, 18)); crops.append(pn)
    w = max(c.width for c in crops); h = max(c.height for c in crops); sheet = Image.new("RGB", (3 * w + 20, h + 20), (255, 255, 255)); ImageDraw.Draw(sheet).text((4, 3), it["id"], fill=(0, 0, 200))
    for k, c in enumerate(crops): sheet.paste(c, (k * (w + 10), 20))
    sheet.save(f"{OUT}/review/{it['id']}.png"); order.append(it["id"])
json.dump(mapping, open(f"{OUT}/mapping_hidden.json", "w"), indent=1); random.Random(20261210).shuffle(order); json.dump(order, open(f"{OUT}/review/item_ids.json", "w")); print(len(order), "review images")
