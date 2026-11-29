# Adaptive fill study, step 2b: join items, features and the B0/B1 grades into the table used by evaluate.py.
# usage: build_table.py <scratchpad> <items.json> <features.json> <out_table.json>
import sys, json
SC, ITEMS, FEAT, OUT = sys.argv[1:5]
items = json.load(open(ITEMS)); feats = json.load(open(FEAT)); ORD = {"none": 0, "minor": 1, "major": 2}
def load(dirp, ga, gb, mp):
    return json.load(open(ga)), json.load(open(gb)), json.load(open(mp))
sets = {"stage2": load("", f"{SC}/stage2/gradesA.json", f"{SC}/stage2/gradesB.json", f"{SC}/stage2/render/mapping_hidden.json"),
        "manga": load("", f"{SC}/manga/gradesA.json", f"{SC}/manga/gradesB.json", f"{SC}/manga/render/mapping_hidden.json"),
        "manga2": load("", f"{SC}/manga2/gradesA.json", f"{SC}/manga2/gradesB.json", f"{SC}/manga2/render/mapping_hidden.json")}
def S(setname, iid, cand):
    A, B, MP = sets[setname]
    if iid not in MP or A[iid]["applicable"] != "yes" or B[iid]["applicable"] != "yes": return None
    l = [k for k, n in MP[iid].items() if n == cand][0]
    return (ORD[A[iid][l]["damage"]] + ORD[B[iid][l]["damage"]]) / 2
table = []
for it in items:
    iid = it["id"]; sn = "stage2" if it["set"] == "stage2" else ("manga" if iid in sets["manga"][2] else "manga2")
    s0, s1 = S(sn, iid, "B0"), S(sn, iid, "B1")
    if s0 is None or s1 is None or not feats.get(iid, {}).get("ok"): continue
    f = feats[iid]; table.append({"id": iid, "content": it["content"], "source": it["source"], "S_B0": s0, "S_B1": s1, "F1_ink_fraction": f["F1_ink_fraction"], "F2_edge_density": f["F2_edge_density"], "F3_tonal_range": f["F3_tonal_range"], "F4_periodicity": f["F4_periodicity"], "F5_region_std": it["region_std"]})
json.dump(table, open(OUT, "w"), indent=1); print(len(table), "items:", sum(1 for t in table if t["content"] == "aged"), "aged,", sum(1 for t in table if t["content"] == "manga"), "manga;", len(set(t["source"] for t in table)), "sources")
