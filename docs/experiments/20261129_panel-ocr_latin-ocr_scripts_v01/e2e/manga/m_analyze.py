# Manga check, step 4: scores and rule M1. usage: m_analyze.py <prepared.json> <mapping_hidden> <gradesA> <gradesB> <out.json>
import sys, json
PREP, MAP, GA, GB, OUT = sys.argv[1:6]; P = json.load(open(PREP)); MP = json.load(open(MAP)); G = {"A": json.load(open(GA)), "B": json.load(open(GB))}
IT = {i["id"]: i for i in P["sample"]}; ORD = {"none": 0, "minor": 1, "major": 2}
ids = sorted(i for i in MP if all(G[r][i]["applicable"] == "yes" for r in G))
def g(i, r, c, key): l = [k for k, n in MP[i].items() if n == c][0]; return G[r][i][l][key]
def S(i, c): return sum(ORD[g(i, r, c, "damage")] for r in G) / 2
def sc(sel, c):
    t = sum(IT[i]["weight"] for i in sel)
    return {"S": sum(IT[i]["weight"] * S(i, c) for i in sel) / t, "major": 100 * sum(IT[i]["weight"] * sum(g(i, r, c, "damage") == "major" for r in G) / 2 for i in sel) / t, "text": 100 * sum(IT[i]["weight"] * sum(g(i, r, c, "text_remaining") == "yes" for r in G) / 2 for i in sel) / t}
def cmp(sel):
    if not sel: return None
    b, x = sc(sel, "B0"), sc(sel, "B1"); better = sum(S(i, "B1") < S(i, "B0") for i in sel); worse = sum(S(i, "B1") > S(i, "B0") for i in sel)
    d = {"items": len(sel), "S_B0": round(b["S"], 3), "S_B1": round(x["S"], 3), "S_B1_minus_B0": round(x["S"] - b["S"], 3), "major_B0": round(b["major"], 1), "major_B1": round(x["major"], 1), "text_B0": round(b["text"], 1), "text_B1": round(x["text"], 1), "B1_better": better, "B1_worse": worse, "tied": len(sel) - better - worse}
    d["M1_no_harm"] = bool((x["S"] - b["S"]) <= 0.10 and (x["major"] - b["major"]) <= 2.0 and (x["text"] - b["text"]) <= 3.0); return d
res = {"population": P["population"], "sampled": len(IT), "graded_applicable": len(ids), "overall": cmp(ids), "failed_regions": cmp([i for i in ids if IT[i]["failed"]]), "fitted_regions": cmp([i for i in ids if not IT[i]["failed"]]),
       "japanese": cmp([i for i in ids if IT[i]["series"] == "jp"]), "vietnamese": cmp([i for i in ids if IT[i]["series"] == "vi"])}
fr = res["failed_regions"]; ok = res["overall"]["M1_no_harm"] and (fr is None or fr["items"] < 10 or fr["M1_no_harm"])
res["decision"] = "M2: change the recommended profile radii to 1/2/0.01/1/1" if ok else "M3: keep the recommended profile; the aged-print profile stays a separate opt-in"
res["agreement_pct"] = round(100 * sum(g(i, "A", c, "damage") == g(i, "B", c, "damage") for i in ids for c in ("B0", "B1")) / (2 * len(ids)), 1)
json.dump(res, open(OUT, "w"), indent=1); print(json.dumps(res, indent=1))
