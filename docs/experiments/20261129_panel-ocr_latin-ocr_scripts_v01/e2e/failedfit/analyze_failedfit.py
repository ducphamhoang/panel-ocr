# Failed-fit screening, step 3: scores S, major share, text-remaining rate, sign test, rules L1-L3 (log section 21).
# usage: analyze_failedfit.py <meta_hidden> <mapping_hidden> <gradesA> <gradesB> <out.json>
import sys, json, random, collections
META, MAP, GA, GB, OUT = sys.argv[1:6]
M = json.load(open(META)); MP = json.load(open(MAP)); G = {"A": json.load(open(GA)), "B": json.load(open(GB))}
ids = sorted(MP); ORD = {"none": 0, "minor": 1, "major": 2}; V = ["V0", "V1", "V2", "V3", "V4"]
w = {i: M[i]["weight"] for i in ids}; W = sum(w.values())
def val(i, rdr, v, key):
    letter = [l for l, n in MP[i].items() if n == v][0]; return G[rdr][i][letter][key]
score = {(i, v): sum(ORD[val(i, r, v, "damage")] for r in G) / 2 for i in ids for v in V}
res = {"items": len(ids), "weighted_lines": round(W, 1), "variants": {}}
for v in V:
    S = sum(w[i] * score[(i, v)] for i in ids) / W
    major = sum(w[i] * sum(val(i, r, v, "damage") == "major" for r in G) / 2 for i in ids) / W
    minor = sum(w[i] * sum(val(i, r, v, "damage") == "minor" for r in G) / 2 for i in ids) / W
    txt = sum(w[i] * sum(val(i, r, v, "text_remaining") == "yes" for r in G) / 2 for i in ids) / W
    res["variants"][v] = {"S": round(S, 3), "major_pct": round(100 * major, 1), "minor_pct": round(100 * minor, 1), "text_remaining_pct": round(100 * txt, 1)}
rnd = random.Random(11)
for v in V[1:]:
    b = res["variants"]["V0"]; x = res["variants"][v]
    better = sum(score[(i, v)] < score[(i, "V0")] for i in ids); worse = sum(score[(i, v)] > score[(i, "V0")] for i in ids); ties = len(ids) - better - worse
    frac = better / (better + worse) if better + worse else None
    d = []
    for _ in range(3000):
        s = [rnd.choice(ids) for _ in ids]; t = sum(w[i] for i in s); d.append(sum(w[i] * (score[(i, "V0")] - score[(i, v)]) for i in s) / t)
    d.sort()
    x.update({"S_improvement_vs_V0": round(b["S"] - x["S"], 3), "S_improvement_ci95": [round(d[75], 3), round(d[2925], 3)], "major_pts_lower": round(b["major_pct"] - x["major_pct"], 1), "text_remaining_pts_higher": round(x["text_remaining_pct"] - b["text_remaining_pct"], 1),
              "items_better": better, "items_worse": worse, "items_tied": ties, "better_share_of_nontied_pct": None if frac is None else round(100 * frac, 1)})
    x["L1"] = (b["S"] - x["S"]) >= 0.20; x["L2"] = (b["major_pct"] - x["major_pct"]) >= 4.0; x["L3"] = (x["text_remaining_pct"] - b["text_remaining_pct"]) <= 3.0; x["sign_test"] = bool(frac is not None and frac >= 0.60)
    x["BEATS_BASELINE"] = bool(x["L1"] and x["L2"] and x["L3"] and x["sign_test"])
res["stage2_needed"] = [v for v in V[1:] if res["variants"][v]["BEATS_BASELINE"]]
by = collections.defaultdict(list)
for i in ids: by[M[i]["stratum"]].append(i)
res["S_by_stratum"] = {st: {v: round(sum(w[i] * score[(i, v)] for i in s) / sum(w[i] for i in s), 3) for v in V} | {"items": len(s)} for st, s in by.items()}
agree = sum(val(i, "A", v, "damage") == val(i, "B", v, "damage") for i in ids for v in V); res["reader_damage_agreement_pct"] = round(100 * agree / (len(ids) * 5), 1)
json.dump(res, open(OUT, "w"), indent=1); print(json.dumps(res, indent=1))
