# Stage 2, step 3: V4c/V4a renderings and the blind review images. usage: s2_render.py <stage2_dir> <prepared.json> <panel_ocr_onnx> <recommended_profile> <b0_cache_dir> <b0_out_dir> <b1_out_dir>
import sys, json, os, re, glob, random, subprocess
import numpy as np, cv2
from PIL import Image, ImageDraw
S2, PREP, BIN, PROF, CACHE, B0, B1 = sys.argv[1:8]
P = json.load(open(PREP)); items = P["sample"]; regs = P["regions"]; OUT = S2 + "/render"; os.makedirs(OUT + "/review", exist_ok=True)
prof = open(PROF).read()
for k, v in (("min_inpainting_radius", "1"), ("max_inpainting_radius", "2"), ("inpainting_radius_multiplier", "0.01"), ("inpainting_isolation_radius", "1"), ("inpainting_fade_radius", "1")):
    prof = re.sub(rf"^{k}\s*=\s*[0-9.]+", f"{k} = {v}", prof, flags=re.M)
open(OUT + "/prof_minimal.toml", "w").write(prof)
pages = sorted(set(i["page"] for i in items)); cand = {}
for p in pages:
    orig = cv2.imread(f"{S2}/in/{p}.jpg"); H, W = orig.shape[:2]
    v0 = cv2.imread(f"{B0}/{p}_clean.jpg"); v1 = cv2.imread(f"{B1}/{p}_clean.jpg")
    if v0.shape != orig.shape: v0 = cv2.resize(v0, (W, H))
    if v1.shape != orig.shape: v1 = cv2.resize(v1, (W, H))
    failed = [r for r in regs[p] if r["failed"]]; v4c, v4a = v0.copy(), v0.copy()
    if failed:
        raw = cv2.imread(glob.glob(f"{CACHE}/*_{p}_raw_mask.png")[0], cv2.IMREAD_UNCHANGED)
        if raw.ndim == 3: raw = raw[:, :, -1] if raw.shape[2] == 4 else raw[:, :, 0]
        if raw.shape != (H, W): raw = cv2.resize(raw, (W, H), interpolation=cv2.INTER_NEAREST)
        region = np.zeros((H, W), bool)
        for r in failed: x0, y0, x1, y1 = r["rect"]; region[max(0, y0):y1, max(0, x0):x1] = True
        T = cv2.dilate(((raw > 0) & region).astype(np.uint8), np.ones((3, 3), np.uint8))
        cv2.imwrite(f"{OUT}/tmp_orig.png", orig); rgba = np.zeros((H, W, 4), np.uint8); rgba[..., 3] = T * 255; cv2.imwrite(f"{OUT}/tmp_mask.png", rgba)
        r_ = subprocess.run([BIN, "inpaint", f"{OUT}/tmp_orig.png", "--mask", f"{OUT}/tmp_mask.png", "--output", f"{OUT}/tmp_v4.png", "--profile-path", OUT + "/prof_minimal.toml", "-q"], capture_output=True, text=True)
        if r_.returncode != 0: raise SystemExit(r_.stderr[-600:])
        v4 = cv2.imread(f"{OUT}/tmp_v4.png")
        for r in failed:
            x0, y0, x1, y1 = r["rect"]; a, b, c_, d = max(0, x0 - 8), max(0, y0 - 8), min(W, x1 + 8), min(H, y1 + 8)
            v4c[b:d, a:c_] = v4[b:d, a:c_]
            if r["adjacent"]: v4a[b:d, a:c_] = v4[b:d, a:c_]
    cand[p] = (orig, {"B0": v0, "B1": v1, "V4c": v4c, "V4a": v4a}); print("rendered", p, flush=True)
mapping = {}; order = []
for it in items:
    p = it["page"]; orig, outs = cand[p]; x0, y0, x1, y1 = it["box"]; mg = 12; H, W = orig.shape[:2]; box = (max(0, x0 - mg), max(0, y0 - mg), min(W, x1 + mg), min(H, y1 + mg))
    names = ["B0", "B1", "V4c", "V4a"]; rnd = random.Random(f"20261208-{it['id']}"); rnd.shuffle(names); letters = "ABCD"; mapping[it["id"]] = {letters[k]: names[k] for k in range(4)}
    panels = [("ORIGINAL", orig)] + [(letters[k], outs[names[k]]) for k in range(4)]; crops = []
    for lab, im in panels:
        c = Image.fromarray(cv2.cvtColor(im[box[1]:box[3], box[0]:box[2]], cv2.COLOR_BGR2RGB)); s = max(1, min(4, 300 / max(c.width, c.height))); c = c.resize((int(c.width * s), int(c.height * s)), Image.BICUBIC)
        pn = Image.new("RGB", (c.width, c.height + 18), (235, 235, 235)); ImageDraw.Draw(pn).text((4, 2), lab, fill=(200, 0, 0)); pn.paste(c, (0, 18)); crops.append(pn)
    w = max(c.width for c in crops); h = max(c.height for c in crops)
    sheet = Image.new("RGB", (3 * w + 20, 2 * h + 10 + 20), (255, 255, 255)); ImageDraw.Draw(sheet).text((4, 3), it["id"], fill=(0, 0, 200))
    for k, c in enumerate(crops): sheet.paste(c, ((k % 3) * (w + 10), 20 + (k // 3) * (h + 10)))
    sheet.save(f"{OUT}/review/{it['id']}.png"); order.append(it["id"])
json.dump(mapping, open(f"{OUT}/mapping_hidden.json", "w"), indent=1); random.Random(20261208).shuffle(order); json.dump(order, open(f"{OUT}/review/item_ids.json", "w")); print(len(order), "review images")
