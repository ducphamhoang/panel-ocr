# Cut the detector's text boxes out of a page into crops/<page>_<NN>.png (boxes sorted by y1,x1; 3 px padding).
# usage: make_crops.py <pages_dir> <detector_dump_dir> <out_dir> <page_stem> [<page_stem> ...]
# <detector_dump_dir> holds <stem>_detector_blocks.json written by a temporary PC_DUMP_DIR build (not in the repo).
import sys, json, os
from PIL import Image
pages_dir, dump_dir, out_dir, *stems = sys.argv[1:]
os.makedirs(out_dir, exist_ok=True)
for p in stems:
    im = Image.open(f"{pages_dir}/{p}.jpg").convert("RGB"); W, H = im.size
    bl = json.load(open(f"{dump_dir}/{p}_detector_blocks.json"))
    boxes = sorted((b["rect"]["y1"], b["rect"]["x1"], b["rect"]["x2"], b["rect"]["y2"]) for b in bl)
    for k, (y1, x1, x2, y2) in enumerate(boxes):
        im.crop((max(0, x1 - 3), max(0, y1 - 3), min(W, x2 + 3), min(H, y2 + 3))).save(f"{out_dir}/{p}_{k:02d}.png")
