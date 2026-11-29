# Manga check, step 1: items from the B0 cache text boxes. usage: m_prepare.py <cache_b0_dir> <manga_frozen.json> <out.json>
import sys, json, random
CACHE, FZ, OUT = sys.argv[1:4]; fz = json.load(open(FZ)); items = []
def ov(a, b): return max(min(a[2], b[2]) - max(a[0], b[0]), 0) * max(min(a[3], b[3]) - max(a[1], b[1]), 0)
for p in fz["pages"]:
    cj = json.load(open(f"{CACHE}/{p}#clean.json")); md = json.load(open(f"{CACHE}/{p}#mask_data.json"))
    regs = [((r["rect"]["x1"], r["rect"]["y1"], r["rect"]["x2"], r["rect"]["y2"]), bool(r["failed"])) for r in md["regions"]]
    for k, b in enumerate(cj["text_boxes"]):
        box = (b["rect"]["x1"], b["rect"]["y1"], b["rect"]["x2"], b["rect"]["y2"]); best = max(range(len(regs)), key=lambda i: ov(box, regs[i][0]), default=None)
        failed = bool(best is not None and ov(box, regs[best][0]) > 0 and regs[best][1])
        items.append({"id": f"{p}__{k:03d}", "page": p, "box": list(box), "failed": failed, "series": p.split("-")[0]})
rnd = random.Random(20261209); pick = items if len(items) <= 80 else rnd.sample(items, 80)
for i in pick: i["weight"] = len(items) / len(pick)
json.dump({"population": len(items), "sample": pick}, open(OUT, "w"), indent=1); print("population", len(items), "sample", len(pick), "failed in sample", sum(i["failed"] for i in pick))
