# Adaptive fill study, step 3: thresholds, leave-one-source-out cross-validation, gate G-A. Frozen: adaptive_frozen_v01.json
# usage: evaluate.py <table.json> <out.json> [comma-separated feature names]   table: [{"id","source","content":"aged"|"manga","S_B0","S_B1", features...}]
import sys, json, itertools, collections
T = json.load(open(sys.argv[1])); FE = sys.argv[3].split(",") if len(sys.argv) > 3 else ["F1_ink_fraction", "F2_edge_density", "F3_tonal_range", "F4_periodicity", "F5_region_std"]
T = [t for t in T if all(t.get(f) is not None for f in FE) or True]
srcs = sorted(set(t["source"] for t in T))
def choice_S(items, f, thr, direction):          # direction +1: pick B1 when feature >= thr ; -1: pick B1 when feature < thr
    tot = []
    for t in items:
        v = t.get(f)
        if v is None: tot.append(t["S_B0"]); continue
        pickB1 = (v >= thr) if direction > 0 else (v < thr); tot.append(t["S_B1"] if pickB1 else t["S_B0"])
    return sum(tot) / len(tot) if tot else None
def source_avg(items, f, thr, d):
    by = collections.defaultdict(list)
    for t in items: by[t["source"]].append(t)
    return sum(choice_S(v, f, thr, d) for v in by.values()) / len(by)
def fit(items, f):
    vals = sorted(set(t[f] for t in items if t.get(f) is not None)); cands = [vals[0] - 1e-9] + [(a + b) / 2 for a, b in zip(vals, vals[1:])] + [vals[-1] + 1e-9]
    best = None
    for d in (1, -1):
        for thr in cands:
            s = source_avg(items, f, thr, d)
            if best is None or s < best[0] - 1e-12: best = (s, thr, d)
    return best[1], best[2]
def mean(x): return sum(x) / len(x) if x else None
res = {"sources": srcs, "n_items": len(T), "reference": {}, "features": {}}
for ct in ("aged", "manga"):
    it = [t for t in T if t["content"] == ct]
    res["reference"][ct] = {"items": len(it), "always_B0": round(mean([t["S_B0"] for t in it]), 3), "always_B1": round(mean([t["S_B1"] for t in it]), 3), "oracle": round(mean([min(t["S_B0"], t["S_B1"]) for t in it]), 3)}
for f in FE:
    cv = []
    for held in srcs:
        tr = [t for t in T if t["source"] != held]; te = [t for t in T if t["source"] == held]
        thr, d = fit(tr, f)
        for t in te:
            v = t.get(f); pickB1 = False if v is None else ((v >= thr) if d > 0 else (v < thr)); cv.append({"content": t["content"], "S": t["S_B1"] if pickB1 else t["S_B0"], "source": held})
    per = {ct: round(mean([c["S"] for c in cv if c["content"] == ct]), 3) for ct in ("aged", "manga")}
    # source-balanced pooled score (each source equal)
    bs = collections.defaultdict(list)
    for c in cv: bs[c["source"]].append(c["S"])
    pooled = round(mean([mean(v) for v in bs.values()]), 3)
    thr_all, d_all = fit(T, f)
    pos = [t[f] for t in T if t["S_B1"] < t["S_B0"] and t.get(f) is not None]; neg = [t[f] for t in T if t["S_B1"] > t["S_B0"] and t.get(f) is not None]
    auc = None
    if pos and neg:
        c = sum(1.0 if p > n else 0.5 if p == n else 0.0 for p in pos for n in neg) / (len(pos) * len(neg)); auc = round(max(c, 1 - c), 3)
    res["features"][f] = {"cv_S_by_content": per, "cv_S_source_balanced": pooled, "AUC_B1_better_vs_worse": auc, "n_better": len(pos), "n_worse": len(neg), "threshold_all_data": round(thr_all, 4), "direction_all_data(+1: B1 if >=thr)": d_all}
best = min(FE, key=lambda f: res["features"][f]["cv_S_source_balanced"]); res["best_feature"] = best
aged_ok = res["features"][best]["cv_S_by_content"]["aged"] <= res["reference"]["aged"]["always_B1"] + 0.05
manga_ok = res["features"][best]["cv_S_by_content"]["manga"] <= res["reference"]["manga"]["always_B0"] + 0.05
res["gate_G_A"] = {"aged_within_0.05_of_always_B1": bool(aged_ok), "manga_within_0.05_of_always_B0": bool(manga_ok), "feasible": bool(aged_ok and manga_ok)}
json.dump(res, open(sys.argv[2], "w"), indent=1); print(json.dumps(res, indent=1))
