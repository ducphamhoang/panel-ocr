# Gate measurement, step 4: P1-P4 and the decision of log section 30. usage: analyze.py <meta_hidden> <labelsA> <labelsB> <gate_frozen.json> <out.json>
import sys, json, collections
META, LA, LB, FZ, OUT = sys.argv[1:6]
M = json.load(open(META)); A = json.load(open(LA)); B = json.load(open(LB)); fz = json.load(open(FZ)); pages = collections.Counter(fz["pages"].values())
def cons(i): a, b = A[i], B[i]; return a if a == b else "disputed"
def stats(grp):
    ids = [i for i in M if M[i]["group"] == grp]; w = lambda i: M[i]["weight"]; tot = sum(w(i) for i in ids)
    if not ids: return {"blocks": 0}
    t = sum(w(i) for i in ids if cons(i) == "text"); d_text = sum(w(i) for i in ids if cons(i) == "disputed" and "text" in (A[i], B[i]))
    nt = sum(w(i) for i in ids if cons(i) == "not_text"); d_not = sum(w(i) for i in ids if cons(i) == "disputed" and "not_text" in (A[i], B[i]))
    p1 = [round(100 * t / tot, 1), round(100 * (t + d_text) / tot, 1)]
    p2 = [round((nt) / pages[grp], 3), round((nt + d_not) / pages[grp], 3)]
    confs = {c: [M[i]["confidence"] for i in ids if cons(i) == c] for c in ("text", "not_text", "sfx_or_title", "unclear")}
    return {"blocks_reviewed": len(ids), "weighted_blocks": round(tot, 1), "per_page": round(tot / pages[grp], 3), "labels": dict(collections.Counter(cons(i) for i in ids)),
            "P1_precision_pct_[pess,opt]": p1, "P2_not_text_per_page_[pess_low,high]": p2, "median_conf": {c: (sorted(v)[len(v) // 2] if v else None) for c, v in confs.items()}}
res = {g: stats(g) for g in ("enes", "manga_jp", "vietnamese", "tiny")}
e, m = res["enes"], res["manga_jp"]
if e["blocks_reviewed"] == 0 or e["weighted_blocks"] < 20: dec = "D underpowered (fewer than 20 rescued EN/ES blocks)"
else:
    p1pess = e["P1_precision_pct_[pess,opt]"][0]; p2high = e["P2_not_text_per_page_[pess_low,high]"][1]; mp = m.get("P1_precision_pct_[pess,opt]", [100])[0] if m.get("blocks_reviewed", 0) >= 10 else 100
    if p1pess >= 85 and p2high <= 0.3 and mp >= 85: dec = "A always on"
    elif p1pess >= 60: dec = "B profile key, off by default"
    else: dec = "C do not pursue"
res["decision"] = dec; res["agreement_pct"] = round(100 * sum(A[i] == B[i] for i in M) / len(M), 1)
json.dump(res, open(OUT, "w"), indent=1); print(json.dumps(res, indent=1))
