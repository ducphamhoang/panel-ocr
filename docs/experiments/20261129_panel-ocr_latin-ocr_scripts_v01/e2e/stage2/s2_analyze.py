# Stage 2, step 5: class-wise scores, rules R1-R4, decision matrix P/C/N. usage: s2_analyze.py <prepared.json> <mapping_hidden> <gradesA> <gradesB> <out.json>
import sys, json, random, collections
PREP, MAP, GA, GB, OUT = sys.argv[1:6]
P = json.load(open(PREP)); MP = json.load(open(MAP)); G = {"A": json.load(open(GA)), "B": json.load(open(GB))}
IT = {i["id"]: i for i in P["sample"]}; ORD = {"none": 0, "minor": 1, "major": 2}; C = ["B0", "B1", "V4c", "V4a"]
ids = sorted(i for i in MP if all(G[r][i]["applicable"] == "yes" for r in G))
def g(i, rdr, c, key):
    l = [k for k, n in MP[i].items() if n == c][0]; return G[rdr][i][l][key]
def S(i, c): return sum(ORD[g(i, r, c, "damage")] for r in G) / 2
def sel_scores(sel, c):
    t = sum(IT[i]["weight"] for i in sel)
    if not t: return None
    return {"S": sum(IT[i]["weight"] * S(i, c) for i in sel) / t, "major": 100 * sum(IT[i]["weight"] * sum(g(i, r, c, "damage") == "major" for r in G) / 2 for i in sel) / t,
            "text": 100 * sum(IT[i]["weight"] * sum(g(i, r, c, "text_remaining") == "yes" for r in G) / 2 for i in sel) / t}
def compare(sel, c):
    if not sel: return None
    b, x = sel_scores(sel, "B0"), sel_scores(sel, c); better = sum(S(i, c) < S(i, "B0") for i in sel); worse = sum(S(i, c) > S(i, "B0") for i in sel); frac = better / (better + worse) if better + worse else None
    d = {"S_B0": round(b["S"], 3), "S_cand": round(x["S"], 3), "S_improvement": round(b["S"] - x["S"], 3), "major_B0": round(b["major"], 1), "major_cand": round(x["major"], 1), "text_B0": round(b["text"], 1), "text_cand": round(x["text"], 1),
         "better": better, "worse": worse, "tied": len(sel) - better - worse, "better_share_nontied_pct": None if frac is None else round(100 * frac, 1), "items": len(sel)}
    d["beats_baseline"] = bool(d["S_improvement"] >= 0.20 and (b["major"] - x["major"]) >= 4.0 and (x["text"] - b["text"]) <= 3.0 and frac is not None and frac >= 0.60)
    d["no_harm_R1"] = bool((x["S"] - b["S"]) <= 0.10 and (x["major"] - b["major"]) <= 2.0 and (x["text"] - b["text"]) <= 3.0)
    return d
res = {"items_graded_applicable": len(ids), "items_sampled": len(IT), "population": P["population"], "classes": {}}
for cls in ("fit", "fa", "fi"):
    sel = [i for i in ids if IT[i]["class"] == cls]; res["classes"][cls] = {"items": len(sel), **{c: compare(sel, c) for c in ("B1", "V4c", "V4a")}}
mod = [i for i in ids if IT[i]["style"] == "modern"]; res["control_modern"] = {"items": len(mod), **{c: compare(mod, c) for c in ("B1", "V4c", "V4a")}}
R = res["classes"]; get = lambda cls, c, k: (R[cls][c] or {}).get(k)
R1 = get("fit", "B1", "no_harm_R1"); R2 = get("fa", "V4c", "beats_baseline"); R3 = get("fi", "V4c", "beats_baseline")
B1_fa = get("fa", "B1", "beats_baseline"); B1_fi = get("fi", "B1", "beats_baseline")
R4 = all((res["control_modern"][c] is None) or (res["control_modern"][c]["S_cand"] - res["control_modern"][c]["S_B0"] <= 0.10) for c in ("B1", "V4c", "V4a"))
dec = "P" if (R1 and B1_fa and B1_fi) else ("C" if R2 else "N")
res["rules"] = {"R1_B1_no_harm_on_fitted": R1, "R2_V4_beats_B0_on_fa": R2, "R3_V4c_beats_B0_on_fi": R3, "B1_beats_B0_on_fa": B1_fa, "B1_beats_B0_on_fi": B1_fi, "R4_control_no_harm": R4, "decision": dec,
                "decision_text": {"P": "profile-only change (global minimal radii) suffices", "C": "class-specific handling (V4 for failed regions; for isolated ones only if R3, else V4a); baseline for fitted regions", "N": "no change"}[dec], "fi_variant_if_C": "V4c" if R3 else "V4a"}
agree = sum(g(i, "A", c, "damage") == g(i, "B", c, "damage") for i in ids for c in C); res["reader_damage_agreement_pct"] = round(100 * agree / (len(ids) * 4), 1)
json.dump(res, open(OUT, "w"), indent=1); print(json.dumps(res, indent=1))
