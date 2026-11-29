# Damage re-grading, step 3: median-of-three grades, weighted shares, pixel-metric corroboration. usage: analyze_damage.py <meta_hidden> <labelsA> <labelsB> <gradesC> <pixel.json> <out.json>
import sys, json, collections
META, LA, LB, GC, PX, OUT = sys.argv[1:7]
M = json.load(open(META)); A = json.load(open(LA)); B = json.load(open(LB)); Cg = json.load(open(GC)); P = json.load(open(PX))
ORD = {"none": 0, "minor": 1, "major": 2}; INV = {v: k for k, v in ORD.items()}
ids = [i for i, m in M.items() if m["group"] == "ENES" and A[i]["label"] == B[i]["label"] == "story_text_cleaned"]
w = lambda i: M[i]["weight"]; tot = sum(w(i) for i in ids)
final = {i: INV[sorted([ORD[A[i]["damage"]], ORD[B[i]["damage"]], ORD[Cg[i]["damage"]]])[1]] for i in ids}
share = lambda g: round(100 * sum(w(i) for i in ids if final[i] == g) / tot, 1)
def spearman(x, y):
    def rank(v):
        order = sorted(range(len(v)), key=lambda k: v[k]); r = [0.0] * len(v); k = 0
        while k < len(order):
            j = k
            while j + 1 < len(order) and v[order[j + 1]] == v[order[k]]: j += 1
            for t in range(k, j + 1): r[order[t]] = (k + j) / 2
            k = j + 1
        return r
    rx, ry = rank(x), rank(y); n = len(x); mx, my = sum(rx) / n, sum(ry) / n
    num = sum((a - mx) * (b - my) for a, b in zip(rx, ry)); den = (sum((a - mx) ** 2 for a in rx) * sum((b - my) ** 2 for b in ry)) ** 0.5
    return round(num / den, 3) if den else None
pi = [i for i in ids if P[i]["CC"] is not None]
rho = spearman([P[i]["CC"] for i in pi], [ORD[final[i]] for i in pi])
med = {g: round(sorted([P[i]["CC"] for i in pi if final[i] == g])[len([1 for i in pi if final[i] == g]) // 2], 3) if any(final[i] == g for i in pi) else None for g in ORD}
reader_counts = {r: dict(collections.Counter(d[i]["damage"] for i in ids)) for r, d in (("A", A), ("B", B), ("C", Cg))}
agree3 = sum(1 for i in ids if A[i]["damage"] == B[i]["damage"] == Cg[i]["damage"]); agreeC = {"C_equals_A": sum(Cg[i]["damage"] == A[i]["damage"] for i in ids), "C_equals_B": sum(Cg[i]["damage"] == B[i]["damage"] for i in ids), "A_equals_B": sum(A[i]["damage"] == B[i]["damage"] for i in ids)}
by_stratum = {}
for st in ("digital", "printed", "handlettered"):
    s_ids = [i for i in ids if M[i]["stratum"] == st]; t = sum(w(i) for i in s_ids) or 1
    by_stratum[st] = {g: round(100 * sum(w(i) for i in s_ids if final[i] == g) / t, 1) for g in ORD}
res = {"items": len(ids), "weighted_lines": round(tot, 1), "final_shares_pct": {g: share(g) for g in ORD}, "by_stratum_pct": by_stratum, "reader_counts": reader_counts, "agreement_counts": agreeC, "all_three_agree": agree3,
       "pixel_metric": {"spearman_rho_with_final_grade": rho, "median_CC_per_final_grade": med, "items_with_ring": len(pi)}}
json.dump(res, open(OUT, "w"), indent=1); print(json.dumps(res, indent=1))
