# Section 33 (amends 32): same, with the detector's soft-mask coverage formula. usage: split_rescued.py <scratchpad> <split_frozen.json> <dump_binary> <profile.toml> <out_json>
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
def segments(proj, gap):
    idx = np.nonzero(proj)[0]; segs = []
    for i in idx:
        if segs and i - segs[-1][1] < gap: segs[-1][1] = i + 1
        else: segs.append([i, i + 1])
    return segs
def soft(s): return float(s.astype(np.float64).sum() / (255.0 * s.size)) if s.size else 0.0
def classify(s, T):
    pres = s >= T
    if pres.sum() == 0: return "E", []
    horiz = s.shape[1] >= s.shape[0]; proj = pres.any(axis=0) if horiz else pres.any(axis=1); covs = []
    for a, bb in segments(proj, sp["gap_px"]):
        sub = s[:, a:bb] if horiz else s[a:bb, :]; pp = pres[:, a:bb] if horiz else pres[a:bb, :]
        if pp.sum() >= sp["min_cluster_present_px"]: covs.append(round(soft(sub), 3))
    thr = sp["coverage_threshold"]
    if len(covs) >= 2 and all(c >= thr for c in covs): return "M", covs
    if len(covs) >= 2 and any(c >= thr for c in covs): return "P", covs
    ys, xs = np.nonzero(pres); tight = soft(s[ys.min():ys.max() + 1, xs.min():xs.max() + 1])
    return ("L" if tight >= thr else "S"), covs + [round(tight, 3)]
out = {"N_total": len(res), "by_threshold": {}, "blocks": []}
prim = sp["presence_threshold_primary"]
for T in [prim] + sp["presence_threshold_sensitivity"]:
    cnt = {k: 0 for k in "XEMPLS"}; per = {}
    for r in res:
        m = np.array(Image.open(f"{X}/fx/{r['page']}_detector_mask.png").convert("L")); x1, y1, x2, y2 = r["rect"]; s = m[y1:y2, x1:x2]
        ok = abs(soft(s) - r["coverage"]) <= 0.002
        c, covs = ("X", []) if not ok else classify(s, T)
        cnt[c] += 1; per.setdefault(r["group"], {k: 0 for k in "XEMPLS"})[c] += 1
        if T == prim: out["blocks"].append({**r, "recomputed_coverage": round(soft(s), 4), "category": c, "cluster_coverages": covs})
    out["by_threshold"][str(T)] = {"counts": cnt, "per_group": per}
def verdict(c):
    n = sum(c.values()) - c["X"]
    return "shape_problem" if (c["M"] + c["L"]) * 2 >= n else ("genuinely_sparse" if c["S"] * 2 >= n else "mixed")
out["verdicts"] = {k: verdict(v["counts"]) for k, v in out["by_threshold"].items()}
json.dump(out, open(OUT, "w"), indent=1); print(out["N_total"], json.dumps({k: v["counts"] for k, v in out["by_threshold"].items()}), out["verdicts"])
