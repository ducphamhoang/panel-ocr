# Section 32: re-measure the rescued blocks by splitting them. usage: split_rescued.py <scratchpad> <split_frozen.json> <dump_binary> <profile.toml> <out_json>
import sys, json, os, subprocess
import numpy as np
from PIL import Image
SC, FZ, BIN, PROF, OUT = sys.argv[1:6]; G = SC + "/gate"; fz = json.load(open(FZ)); g = json.load(open(os.path.dirname(os.path.abspath(__file__)) + "/gate_frozen_v01.json"))
sp = fz["split"]; res = []
for p, grp in sorted(g["pages"].items()):
    b0 = {tuple(b["rect"].values()) for b in json.load(open(f"{G}/raw_g0/{p}#raw.json"))["blocks"]}
    for b in json.load(open(f"{G}/raw_g1/{p}#raw.json"))["blocks"]:
        r = tuple(b["rect"].values())
        if r not in b0: res.append({"page": p, "group": grp, "rect": list(r), "confidence": round(b["confidence"], 3), "coverage": round(b["mask_coverage"], 4)})
pages = sorted({r["page"] for r in res}); X = SC + "/split_masks"; os.makedirs(X + "/in", exist_ok=True); os.makedirs(X + "/fx", exist_ok=True)
for p in pages:
    if os.path.exists(f"{X}/fx/{p}_detector_mask.png"): continue
    d = f"{X}/in_{p}"; os.makedirs(d, exist_ok=True); subprocess.run(["cp", f"{G}/in/{p}.jpg", d + "/"], check=True)
    subprocess.run("rm -rf /root/.cache/panel-ocr/images", shell=True)
    subprocess.run([BIN, "clean", d, "--profile-path", PROF, "--output-dir", f"{X}/out", "--skip-inpaint", "--skip-denoise", "--hide-analytics"], env={**os.environ, "PC_DUMP_DIR": X + "/fx"}, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
def segments(proj, gap, minpx_arr):
    idx = np.nonzero(proj)[0]; segs = []
    for i in idx:
        if segs and i - segs[-1][1] < gap: segs[-1][1] = i + 1
        else: segs.append([i, i + 1])
    return segs
def classify(s, gap):
    if s.sum() == 0: return "E", []
    horiz = s.shape[1] >= s.shape[0]; proj = s.any(axis=0) if horiz else s.any(axis=1); covs = []
    for a, bb in segments(proj, gap, None):
        sub = s[:, a:bb] if horiz else s[a:bb, :]
        if sub.sum() >= sp["min_cluster_mask_px"]: covs.append(round(float(sub.mean()), 3))
    thr = sp["coverage_threshold"]
    if len(covs) >= 2 and all(c >= thr for c in covs): return "M", covs
    if len(covs) >= 2 and any(c >= thr for c in covs): return "P", covs
    ys, xs = np.nonzero(s); tight = float(s[ys.min():ys.max() + 1, xs.min():xs.max() + 1].mean())
    return ("L" if tight >= thr else "S"), covs + [round(tight, 3)]
out = {"N": len(res), "by_gap": {}, "blocks": []}
for gap in [sp["primary_gap_px"]] + sp["sensitivity_gap_px"]:
    cnt = {k: 0 for k in "EMPLS"}; per = {}
    for r in res:
        m = np.array(Image.open(f"{X}/fx/{r['page']}_detector_mask.png").convert("L")) > 127; x1, y1, x2, y2 = r["rect"]; c, covs = classify(m[y1:y2, x1:x2], gap)
        cnt[c] += 1; per.setdefault(r["group"], {k: 0 for k in "EMPLS"})[c] += 1
        if gap == sp["primary_gap_px"]: out["blocks"].append({**r, "category": c, "cluster_coverages": covs})
    out["by_gap"][str(gap)] = {"counts": cnt, "per_group": per}
n = out["N"]; c = out["by_gap"][str(sp["primary_gap_px"])]["counts"]
out["verdict_primary"] = "shape_problem" if (c["M"] + c["L"]) * 2 >= n else ("genuinely_sparse" if c["S"] * 2 >= n else "mixed")
json.dump(out, open(OUT, "w"), indent=1); print(n, json.dumps({k: v["counts"] for k, v in out["by_gap"].items()}), out["verdict_primary"])
