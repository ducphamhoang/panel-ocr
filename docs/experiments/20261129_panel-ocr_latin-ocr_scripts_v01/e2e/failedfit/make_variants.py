# Failed-fit screening, step 1: render variants V0-V4 per page and the blind review images. Frozen protocol: failedfit_frozen_v01.json
# usage: make_variants.py <e2e_dir> <meta_hidden.json> <items.json> <panel_ocr_onnx_binary> <recommended_profile.toml> <cache_dir> <out_dir>
import sys, json, os, re, glob, random, subprocess, collections
import numpy as np, cv2
from PIL import Image, ImageDraw
E, META, ITEMS, BIN, PROF, CACHE, OUT = sys.argv[1:8]
M = json.load(open(META)); items = json.load(open(ITEMS)); os.makedirs(OUT + "/variants", exist_ok=True); os.makedirs(OUT + "/review", exist_ok=True)
prof = open(PROF).read()
for k, v in (("min_inpainting_radius", "1"), ("max_inpainting_radius", "2"), ("inpainting_radius_multiplier", "0.01"), ("inpainting_isolation_radius", "1"), ("inpainting_fade_radius", "1")):
    prof = re.sub(rf"^{k}\s*=\s*[0-9.]+", f"{k} = {v}", prof, flags=re.M)
open(OUT + "/prof_minimal.toml", "w").write(prof)
pages = sorted(set(M[i]["page"] for i in items)); rects = {}
for p in pages:
    md = json.load(open(f"{E}/cache/{p}#mask_data.json"))
    rects[p] = [(r["rect"]["x1"], r["rect"]["y1"], r["rect"]["x2"], r["rect"]["y2"]) for r in md["regions"] if r["failed"]]
def render(p):
    orig = cv2.imread(f"{E}/in/{p}.jpg"); H, W = orig.shape[:2]; v0 = cv2.imread(f"{E}/out/{p}_clean.jpg")
    if v0.shape != orig.shape: v0 = cv2.resize(v0, (W, H))
    raw = cv2.imread(glob.glob(f"{CACHE}/*_{p}_raw_mask.png")[0], cv2.IMREAD_UNCHANGED)
    if raw.ndim == 3: raw = raw[:, :, -1] if raw.shape[2] == 4 else raw[:, :, 0]
    if raw.shape != (H, W): raw = cv2.resize(raw, (W, H), interpolation=cv2.INTER_NEAREST)
    region = np.zeros((H, W), bool)
    for (x0, y0, x1, y1) in rects[p]: region[max(0, y0):y1, max(0, x0):x1] = True
    T = ((raw > 0) & region).astype(np.uint8); T = cv2.dilate(T, np.ones((3, 3), np.uint8))
    v = {"V0": v0.copy()}
    v["V1"] = cv2.inpaint(orig, T * 255, 3, cv2.INPAINT_TELEA); v["V2"] = cv2.inpaint(orig, T * 255, 3, cv2.INPAINT_NS)
    v3 = orig.copy(); n, lab = cv2.connectedComponents(T)
    for c in range(1, n):
        comp = (lab == c).astype(np.uint8); ring = cv2.dilate(comp, np.ones((9, 9), np.uint8)) & (1 - cv2.dilate(comp, np.ones((3, 3), np.uint8))) & (1 - T)
        if ring.sum() == 0: continue
        med = np.median(orig[ring > 0], axis=0); v3[comp > 0] = med.astype(np.uint8)
    v["V3"] = v3
    cv2.imwrite(f"{OUT}/tmp_orig.png", orig); rgba = np.zeros((H, W, 4), np.uint8); rgba[..., 3] = T * 255; cv2.imwrite(f"{OUT}/tmp_mask.png", rgba)
    r = subprocess.run([BIN, "inpaint", f"{OUT}/tmp_orig.png", "--mask", f"{OUT}/tmp_mask.png", "--output", f"{OUT}/tmp_v4.png", "--profile-path", OUT + "/prof_minimal.toml", "-q"], capture_output=True, text=True)
    if r.returncode != 0: raise SystemExit(r.stderr[-600:])
    v["V4"] = cv2.imread(f"{OUT}/tmp_v4.png")
    outs = {}
    for k, im in v.items():
        o = v0.copy()
        if k != "V0":
            for (x0, y0, x1, y1) in rects[p]:
                a, b, c_, d = max(0, x0 - 8), max(0, y0 - 8), min(W, x1 + 8), min(H, y1 + 8); o[b:d, a:c_] = im[b:d, a:c_]
        outs[k] = o; cv2.imwrite(f"{OUT}/variants/{p}_{k}.png", o)
    return orig, outs
cache_imgs = {}
for p in pages:
    cache_imgs[p] = render(p); print("rendered", p, flush=True)
mapping = {}; order = []
for iid in items:
    m = M[iid]; p = m["page"]; x0, y0, x1, y1 = m["box"]; mg = 12
    orig, outs = cache_imgs[p]; H, W = orig.shape[:2]; box = (max(0, x0 - mg), max(0, y0 - mg), min(W, x1 + mg), min(H, y1 + mg))
    names = ["V0", "V1", "V2", "V3", "V4"]; rnd = random.Random(f"20261206-{iid}"); rnd.shuffle(names); letters = "ABCDE"; mapping[iid] = {letters[k]: names[k] for k in range(5)}
    panels = [("ORIGINAL", orig)] + [(letters[k], outs[names[k]]) for k in range(5)]
    crops = []
    for lab, im in panels:
        c = Image.fromarray(cv2.cvtColor(im[box[1]:box[3], box[0]:box[2]], cv2.COLOR_BGR2RGB)); s = max(1, min(4, 300 / max(c.width, c.height))); c = c.resize((int(c.width * s), int(c.height * s)), Image.BICUBIC)
        pn = Image.new("RGB", (c.width, c.height + 18), (235, 235, 235)); ImageDraw.Draw(pn).text((4, 2), lab, fill=(200, 0, 0)); pn.paste(c, (0, 18)); crops.append(pn)
    w = max(c.width for c in crops); h = max(c.height for c in crops)
    sheet = Image.new("RGB", (3 * w + 20, 2 * h + 10 + 20), (255, 255, 255)); ImageDraw.Draw(sheet).text((4, 3), iid, fill=(0, 0, 200))
    for k, c in enumerate(crops): sheet.paste(c, ((k % 3) * (w + 10), 20 + (k // 3) * (h + 10)))
    sheet.save(f"{OUT}/review/{iid}.png"); order.append(iid)
json.dump(mapping, open(f"{OUT}/mapping_hidden.json", "w"), indent=1); random.Random(20261206).shuffle(order); json.dump(order, open(f"{OUT}/review/item_ids.json", "w")); print(len(order), "review images")
