# Detector recall study, step 3: metrics M1-M4 from candidates.json + two labellers' files, exactly as defined in log section 13.
# usage: analyze_study.py <candidates.json> <labelsA.json> <labelsB.json> <out.json>
import sys, json, collections
cand, LA, LB, OUT = sys.argv[1:5]
S = json.load(open(cand)); A = json.load(open(LA)); B = json.load(open(LB))
rows = []
for page, v in S.items():
    for c in v["candidates"]:
        if c["covered"]: continue
        cid = f"{page}__{c['k']:03d}"; a, b = A[cid], B[cid]
        cons = a if a == b else "disputed"
        rows.append({"id": cid, "page": page, "stratum": v["stratum"], "group": "ENES" if v["stratum"] in ("digital", "printed", "handlettered") else v["stratum"],
                     "pass": c["filter_pass"], "conf": c["conf"], "alnum": c["alnum"], "inside": c["inside_frac"], "label": cons, "a": a, "b": b,
                     "disputed_text": (a != b) and ("text" in (a, b))})
covered = collections.Counter(); pages = collections.Counter()
for page, v in S.items():
    g = "ENES" if v["stratum"] in ("digital", "printed", "handlettered") else v["stratum"]
    covered[g] += v["n_covered"]; covered[v["stratum"]] += v["n_covered"]; pages[g] += 1
def stats(sel_group, sel_rows, C, n_pages, tau=0.8):
    T = sum(r["label"] == "text" for r in sel_rows); Dt = sum(r["disputed_text"] for r in sel_rows)
    m1_low = T / (C + T); m1_high = (T + Dt) / (C + T + Dt)            # low = disputed not text; high = disputed counted as text
    P = [r for r in sel_rows if r["conf"] >= tau and r["alnum"] >= 3]
    Tp = sum(r["label"] == "text" for r in P); Dp = sum(r["disputed_text"] for r in P); notp = sum(r["label"] == "not_text" for r in P)
    disp_all_p = sum(r["label"] == "disputed" for r in P)
    non_disp = len(P) - disp_all_p
    return {"pages": n_pages, "covered_lines": C, "new_candidates": len(sel_rows), "text_consensus": T, "text_disputed": Dt,
            "M1_miss_rate_pct": [round(100 * m1_low, 2), round(100 * m1_high, 2)],
            "filter_pass": len(P), "pass_text": Tp, "pass_disputed_text": Dp,
            "M2_precision_pct": {"point_disputed_excluded": round(100 * Tp / non_disp, 1) if non_disp else None, "range": [round(100 * Tp / len(P), 1) if P else None, round(100 * (Tp + Dp) / len(P), 1) if P else None]},
            "M3_recall_pct": {"range": [round(100 * Tp / (T + Dt), 1) if T + Dt else None, round(100 * (Tp + Dp) / (T + Dp), 1) if T + Dp else None]},
            "M4_pass_not_text_per_page": round(notp / n_pages, 2), "M4_pass_not_text_or_disputed_per_page": round((notp + disp_all_p) / n_pages, 2)}
res = {}
for g in ("ENES", "tiny", "vietnamese"):
    res[g] = stats(g, [r for r in rows if r["group"] == g], covered[g], pages[g])
for st in ("digital", "printed", "handlettered"):
    res["ENES/" + st] = stats(st, [r for r in rows if r["stratum"] == st], covered[st], sum(1 for p, v in S.items() if v["stratum"] == st))
# descriptive cutoffs on EN/ES
res["ENES_cutoffs"] = {str(t): stats("ENES", [r for r in rows if r["group"] == "ENES"], covered["ENES"], pages["ENES"], tau=t) for t in (0.6, 0.8, 0.9)}
res["ENES_cutoffs"] = {t: {k: v[k] for k in ("filter_pass", "pass_text", "M2_precision_pct", "M3_recall_pct", "M4_pass_not_text_per_page")} for t, v in res["ENES_cutoffs"].items()}
lab = collections.Counter(r["label"] for r in rows); agree = sum(r["a"] == r["b"] for r in rows)
res["labels"] = {"all_new_candidates": len(rows), "consensus_counts": dict(lab), "labeller_agreement_pct": round(100 * agree / len(rows), 1)}
txt = [r for r in rows if r["label"] == "text"]; res["text_candidates_partially_inside_detector_box_pct"] = round(100 * sum(r["inside"] > 0 for r in txt) / max(len(txt), 1), 1)
json.dump(res, open(OUT, "w"), indent=1)
print(json.dumps(res, indent=1))
