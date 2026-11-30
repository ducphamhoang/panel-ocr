# Section 35: 2-D connected-cluster split of the rescued blocks. usage: split_rescued_v03.py <scratchpad> <split_frozen_v03.json> <out_json>
import sys, json, os
import numpy as np
from PIL import Image
SC, FZ, OUT = sys.argv[1:4]; G = SC + "/gate"; X = SC + "/split_masks"; fz = json.load(open(FZ)); me = fz["method"]
g = json.load(open(os.path.dirname(os.path.abspath(__file__)) + "/gate_frozen_v01.json")); v02 = {}
for b in json.load(open(os.path.dirname(os.path.abspath(__file__)) + "/split_results_v02.json"))["blocks"]: v02[(b["page"], tuple(b["rect"]))] = b["category"]
res = []
for p, grp in sorted(g["pages"].items()):
    b0 = {tuple(b["rect"].values()) for b in json.load(open(f"{G}/raw_g0/{p}#raw.json"))["blocks"]}
    for b in json.load(open(f"{G}/raw_g1/{p}#raw.json"))["blocks"]:
        r = tuple(b["rect"].values())
        if r not in b0: res.append({"page": p, "group": grp, "rect": list(r), "confidence": round(b["confidence"], 3), "coverage": round(b["mask_coverage"], 4)})
def soft(s): return float(s.astype(np.float64).sum() / (255.0 * s.size)) if s.size else 0.0
def dilate(pres, r):
    h, w = pres.shape; pad = np.pad(pres, r); o = np.zeros_like(pres)
    for dy in range(2 * r + 1):
        for dx in range(2 * r + 1): o |= pad[dy:dy + h, dx:dx + w]
    return o
def label8(img):
    h, w = img.shape; lab = np.zeros((h, w), dtype=np.int32); n = 0
    for y in range(h):
        for x in range(w):
            if img[y, x] and lab[y, x] == 0:
                n += 1; st = [(y, x)]; lab[y, x] = n
                while st:
                    cy, cx = st.pop()
                    for ny in range(max(cy - 1, 0), min(cy + 2, h)):
                        for nx in range(max(cx - 1, 0), min(cx + 2, w)):
                            if img[ny, nx] and lab[ny, nx] == 0: lab[ny, nx] = n; st.append((ny, nx))
    return lab, n
def clusters(s, T, r):
    pres = s >= T; lab, n = label8(dilate(pres, r)); out = []
    for k in range(1, n + 1):
        m = pres & (lab == k)
        if m.sum() >= me["min_cluster_present_px"]:
            ys, xs = np.nonzero(m); out.append((ys.min(), ys.max() + 1, xs.min(), xs.max() + 1))
    return pres, out
def classify(s, T, r, conv):
    pres, cl = clusters(s, T, r)
    if pres.sum() == 0: return "E", []
    covs = []
    for y0, y1, x0, x1 in cl:
        if conv == "padded": y0, x0, y1, x1 = max(y0 - 4, 0), max(x0 - 4, 0), min(y1 + 4, s.shape[0]), min(x1 + 4, s.shape[1])
        covs.append(round(soft(s[y0:y1, x0:x1]), 3))
    t = fz["coverage_threshold"] if "coverage_threshold" in fz else 0.1
    if len(covs) >= 2 and all(c >= t for c in covs): return "M", covs
    if len(covs) >= 2 and any(c >= t for c in covs): return "P", covs
    if len(covs) == 1 and covs[0] >= t: return "L", covs
    return "S", covs
runs = [("primary", me["presence_threshold_primary"], me["dilation_radius_px_primary"])]
for T in me["presence_threshold_sensitivity"]: runs.append((f"T{T}", T, me["dilation_radius_px_primary"]))
for r in me["dilation_radius_px_sensitivity"]: runs.append((f"r{r}", me["presence_threshold_primary"], r))
out = {"N_total": len(res), "runs": {}, "blocks": []}
for name, T, r in runs:
    for conv in ("tight", "padded"):
        cnt = {k: 0 for k in "XEMPLS"}; per = {}
        for b in res:
            m = np.array(Image.open(f"{X}/fx/{b['page']}_detector_mask.png").convert("L")); x1, y1, x2, y2 = b["rect"]; s = m[y1:y2, x1:x2]
            ok = abs(soft(s) - b["coverage"]) <= 0.002
            c, covs = ("X", []) if not ok else classify(s, T, r, conv)
            cnt[c] += 1; per.setdefault(b["group"], {k: 0 for k in "XEMPLS"})[c] += 1
            if name == "primary": out["blocks"].append({**b, "conv": conv, "v02_category": v02[(b["page"], tuple(b["rect"]))], "category": c, "cluster_coverages": covs})
        n = sum(cnt.values()) - cnt["X"]
        out["runs"][f"{name}/{conv}"] = {"counts": cnt, "per_group": per, "M_plus_L": cnt["M"] + cnt["L"], "verdict": "shape_problem" if (cnt["M"] + cnt["L"]) * 2 >= n else ("genuinely_sparse" if cnt["S"] * 2 >= n else "mixed")}
ch = {conv: sum(1 for b in out["blocks"] if b["conv"] == conv and b["category"] != b["v02_category"]) for conv in ("tight", "padded")}
out["changed_vs_v02"] = ch
json.dump(out, open(OUT, "w"), indent=1)
for k, v in out["runs"].items(): print(k, v["counts"], "M+L", v["M_plus_L"], v["verdict"])
print("changed vs v02", ch)
