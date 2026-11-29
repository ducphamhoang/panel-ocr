# Adaptive fill study, step 1: item list with source, content, region rectangle and raw-mask path (no grades needed).
# usage: build_items.py <scratchpad> <out_items.json>
import sys, json, glob, re
SC = sys.argv[1]; out = []
def ov(a, b): return max(min(a[2], b[2]) - max(a[0], b[0]), 0) * max(min(a[3], b[3]) - max(a[1], b[1]), 0)
# aged: stage 2 failed-class items
P = json.load(open(f"{SC}/stage2/prepared.json"))
for it in P["sample"]:
    if it["class"] not in ("fa", "fi"): continue
    p = it["page"]; reg = P["regions"][p][it["region"]]; md = json.load(open(f"{SC}/stage2/cache_b0/{p}#mask_data.json")); std = md["regions"][it["region"]]["std_deviation"]
    out.append({"id": it["id"], "content": "aged", "source": re.sub(r"-p\d+$", "", p), "image": f"{SC}/stage2/in/{p}.jpg", "raw_mask_png": glob.glob(f"{SC}/stage2/cache_b0/*_{p}_raw_mask.png")[0], "region_rect": reg["rect"], "region_std": std, "set": "stage2"})
# manga: all items lying in failed regions (15 sampled + 7 extra)
fz = json.load(open("/home/user/panel-ocr/docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/e2e/manga/manga_frozen_v01.json"))
for p in fz["pages"]:
    cj = json.load(open(f"{SC}/manga/cache_b0/{p}#clean.json")); md = json.load(open(f"{SC}/manga/cache_b0/{p}#mask_data.json"))
    regs = [((r["rect"]["x1"], r["rect"]["y1"], r["rect"]["x2"], r["rect"]["y2"]), bool(r["failed"]), r["std_deviation"]) for r in md["regions"]]
    for k, b in enumerate(cj["text_boxes"]):
        box = (b["rect"]["x1"], b["rect"]["y1"], b["rect"]["x2"], b["rect"]["y2"]); best = max(range(len(regs)), key=lambda i: ov(box, regs[i][0]), default=None)
        if best is not None and ov(box, regs[best][0]) > 0 and regs[best][1]:
            out.append({"id": f"{p}__{k:03d}", "content": "manga", "source": p.split("-")[0], "image": f"{SC}/manga/in/{p}.jpg", "raw_mask_png": glob.glob(f"{SC}/manga/cache_b0/*_{p}_raw_mask.png")[0], "region_rect": list(regs[best][0]), "region_std": regs[best][2], "set": "manga"})
json.dump(out, open(sys.argv[2], "w"), indent=1); print(len(out), "items:", sum(1 for o in out if o["content"] == "aged"), "aged,", sum(1 for o in out if o["content"] == "manga"), "manga")
