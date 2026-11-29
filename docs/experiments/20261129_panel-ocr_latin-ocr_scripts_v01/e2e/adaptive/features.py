# Adaptive fill study, step 2: background-patch features per fit-failed region. Frozen: adaptive_frozen_v01.json
# usage: features.py <items.json> <out.json>
# items.json: [{"id","page","image","cache_json_prefix","raw_mask_png","region_rect"}]
import sys, json
import numpy as np, cv2
items = json.load(open(sys.argv[1])); out = {}
for it in items:
    img = cv2.imread(it["image"], cv2.IMREAD_GRAYSCALE); H, W = img.shape
    raw = cv2.imread(it["raw_mask_png"], cv2.IMREAD_UNCHANGED)
    if raw.ndim == 3: raw = raw[:, :, -1] if raw.shape[2] == 4 else raw[:, :, 0]
    if raw.shape != (H, W): raw = cv2.resize(raw, (W, H), interpolation=cv2.INTER_NEAREST)
    x0, y0, x1, y1 = it["region_rect"]; x0, y0, x1, y1 = max(0, x0), max(0, y0), min(W, x1), min(H, y1)
    patch = img[y0:y1, x0:x1].astype(np.float32); text = cv2.dilate((raw[y0:y1, x0:x1] > 0).astype(np.uint8), np.ones((7, 7), np.uint8)) > 0; ok = ~text
    if ok.sum() < 50: out[it["id"]] = {"ok": False}; continue
    gx = cv2.Sobel(patch, cv2.CV_32F, 1, 0, ksize=3); gy = cv2.Sobel(patch, cv2.CV_32F, 0, 1, ksize=3); grad = np.sqrt(gx * gx + gy * gy)
    vals = patch[ok]; p5, p95 = np.percentile(vals, [5, 95])
    # periodicity: autocorrelation of the mean-removed patch, text pixels set to the mean (so they do not dominate)
    z = patch.copy(); z[~ok] = vals.mean(); z -= z.mean()
    f = np.fft.fft2(z, s=(2 * z.shape[0], 2 * z.shape[1])); ac = np.fft.ifft2(f * np.conj(f)).real; ac /= ac[0, 0] if ac[0, 0] else 1.0
    lagmax = 0.0
    for lag in range(3, 13):
        if lag < z.shape[1]: lagmax = max(lagmax, float(ac[0, lag]))
        if lag < z.shape[0]: lagmax = max(lagmax, float(ac[lag, 0]))
    out[it["id"]] = {"ok": True, "F1_ink_fraction": float((vals < 100).mean()), "F2_edge_density": float(grad[ok].mean()), "F3_tonal_range": float(p95 - p5), "F4_periodicity": lagmax, "F5_region_std": it.get("region_std")}
json.dump(out, open(sys.argv[2], "w"), indent=1); print(len(out), "items;", sum(1 for v in out.values() if not v["ok"]), "without enough background pixels")
