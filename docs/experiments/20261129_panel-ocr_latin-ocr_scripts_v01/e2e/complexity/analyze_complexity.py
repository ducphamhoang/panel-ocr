# Complexity audit, step 3: class tables and rules K1-K5 of log section 19.
# usage: analyze_complexity.py <meta_hidden> <labelsA> <labelsB> <gradeC> <tagsA> <tagsB> <features.json> <out.json>
import sys, json, collections
META, LA, LB, GC, TA, TB, FEAT, OUT = sys.argv[1:9]
M = json.load(open(META)); A = json.load(open(LA)); B = json.load(open(LB)); Cg = json.load(open(GC)); TAg = json.load(open(TA)); TBg = json.load(open(TB)); F = json.load(open(FEAT))
ORD = {"none": 0, "minor": 1, "major": 2}; INV = {v: k for k, v in ORD.items()}
ids = [i for i, m in M.items() if m["group"] == "ENES" and A[i]["label"] == B[i]["label"] == "story_text_cleaned"]
final = {i: INV[sorted([ORD[A[i]["damage"]], ORD[B[i]["damage"]], ORD[Cg[i]["damage"]]])[1]] for i in ids}
w = {i: M[i]["weight"] for i in ids}
def tagc(dim, i):
    a, b = TAg[i][dim], TBg[i][dim]; return a if a == b else "disputed"
TAGS = {"background": ("plain", "textured", "art"), "container": ("regular", "irregular", "boxless"), "neighbours": ("single", "adjacent")}
classes = {}   # name -> set of ids
for dim, vals in TAGS.items():
    for v in vals: classes[f"{dim}={v}"] = {i for i in ids if tagc(dim, i) == v}
    classes[f"{dim}=disputed"] = {i for i in ids if tagc(dim, i) == "disputed"}
ok = lambda i: F.get(i, {}).get("has_box")
classes["auto:noisy (fit failed)"] = {i for i in ids if ok(i) and F[i]["failed"]}
classes["auto:adjacent (gap<=40px)"] = {i for i in ids if ok(i) and F[i]["F2_nearest_gap_px"] <= 40}
classes["auto:tall (aspect>=2)"] = {i for i in ids if ok(i) and F[i]["F4_aspect"] >= 2.0}
def stats(sel):
    t = sum(w[i] for i in sel)
    if not t: return {"items": 0}
    mm = sum(w[i] for i in sel if final[i] != "none"); mj = sum(w[i] for i in sel if final[i] == "major")
    return {"items": len(sel), "weighted_lines": round(t, 1), "minor_or_major_pct": round(100 * mm / t, 1), "major_pct": round(100 * mj / t, 1), "major_weight": round(mj, 1)}
allmaj = sum(w[i] for i in ids if final[i] == "major"); allt = sum(w.values())
table = {}; hard = []
for name, sel in classes.items():
    s = stats(sel); rest = set(ids) - sel; r = stats(rest)
    s["rest_minor_or_major_pct"] = r.get("minor_or_major_pct")
    s["K1_hard"] = bool(s["items"] >= 15 and s.get("minor_or_major_pct", 0) >= 20 and r.get("minor_or_major_pct", 0) > 0 and s["minor_or_major_pct"] >= 2 * r["minor_or_major_pct"] and not name.endswith("disputed"))
    s["share_of_major_pct"] = round(100 * s.get("major_weight", 0) / allmaj, 1) if allmaj else None; s["share_of_lines_pct"] = round(100 * s.get("weighted_lines", 0) / allt, 1)
    table[name] = s
    if s["K1_hard"]: hard.append(name)
def union_major_share(names):
    u = set().union(*[classes[n] for n in names]) if names else set(); mj = sum(w[i] for i in u if final[i] == "major")
    return round(100 * mj / allmaj, 1) if allmaj else None, round(100 * sum(w[i] for i in u) / allt, 1)
K2 = union_major_share(hard)
def auc(pos, neg):
    if not pos or not neg: return None
    c = 0.0
    for p in pos:
        for n in neg: c += 1.0 if p > n else 0.5 if p == n else 0.0
    return round(c / (len(pos) * len(neg)), 3)
def prox(dim, posvals, feat, sign=1):
    pos = [sign * F[i][feat] for i in ids if ok(i) and F[i].get(feat) is not None and tagc(dim, i) in posvals]; neg = [sign * F[i][feat] for i in ids if ok(i) and F[i].get(feat) is not None and tagc(dim, i) not in posvals + ("disputed",)]
    a = auc(pos, neg); return {"AUC": a, "AUC_directionfree": None if a is None else round(max(a, 1 - a), 3), "n_pos": len(pos), "n_neg": len(neg)}
K3 = {"F1_std vs background(textured|art)": prox("background", ("textured", "art"), "F1_std"), "F2_gap(neg) vs neighbours(adjacent)": prox("neighbours", ("adjacent",), "F2_nearest_gap_px", -1),
      "F3_mask_coverage vs container(irregular|boxless)": prox("container", ("irregular", "boxless"), "F3_mask_coverage"), "F4_aspect vs container(irregular|boxless)": prox("container", ("irregular", "boxless"), "F4_aspect")}
noisy = classes["auto:noisy (fit failed)"]
K5 = {"major_caught_pct": round(100 * sum(w[i] for i in noisy if final[i] == "major") / allmaj, 1) if allmaj else None, "lines_flagged_pct": round(100 * sum(w[i] for i in noisy) / allt, 1)}
res = {"items": len(ids), "weighted_lines": round(allt, 1), "overall": stats(set(ids)), "tag_agreement_pct": {d: round(100 * sum(TAg[i][d] == TBg[i][d] for i in ids) / len(ids), 1) for d in TAGS},
       "classes": table, "K1_hard_classes": hard, "K2_union_share_of_major_and_of_lines_pct": K2, "K3_proxies": K3, "K5_flag_noisy": K5}
json.dump(res, open(OUT, "w"), indent=1); print(json.dumps(res, indent=1))
