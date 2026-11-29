# End-to-end cleaning study, step 4: E1-E4 from the review labels, weighted back to the population (see log section 15).
# usage: analyze_e2e.py <meta_hidden.json> <labelsA.json> <labelsB.json> <out.json>
import sys, json, collections
META, LA, LB, OUT = sys.argv[1:5]
M = json.load(open(META)); A = json.load(open(LA)); B = json.load(open(LB))
R, C, SFX, NT, UN = "story_text_remaining", "story_text_cleaned", "sfx_or_title", "not_text", "unclear"
def cons(i):
    a, b = A[i]["label"], B[i]["label"]
    return a if a == b else "disputed"
def dmg(i):
    a, b = A[i].get("damage"), B[i].get("damage")
    return a if a == b else "disputed"
res = {}
for g in ("ENES", "tiny", "vietnamese"):
    ids = [i for i, m in M.items() if m["group"] == g]
    w = lambda i: M[i]["weight"]
    sum_ = lambda pred: sum(w(i) for i in ids if pred(i))
    Rc = sum_(lambda i: cons(i) == R); Cc = sum_(lambda i: cons(i) == C)
    Dr = sum_(lambda i: cons(i) == "disputed" and R in (A[i]["label"], B[i]["label"]))            # disputed with a 'remaining' vote
    Dc = sum_(lambda i: cons(i) == "disputed" and C in (A[i]["label"], B[i]["label"]) and R not in (A[i]["label"], B[i]["label"]))
    Drc = sum_(lambda i: cons(i) == "disputed" and R in (A[i]["label"], B[i]["label"]) and C in (A[i]["label"], B[i]["label"]))
    # low end: any dispute that has a 'cleaned' vote counts as cleaned; high end: any dispute that has a 'remaining' vote counts as remaining
    lowR = Rc; lowC = Cc + Dc + Drc; highR = Rc + Dr; highC = Cc + Dc
    e1 = [round(100 * lowR / (lowR + lowC), 2) if lowR + lowC else None, round(100 * highR / (highR + highC), 2) if highR + highC else None]
    story_lines = Rc + Cc
    # damage among consensus-cleaned items
    cleaned = [i for i in ids if cons(i) == C]
    major = sum(w(i) for i in cleaned if dmg(i) == "major"); minor = sum(w(i) for i in cleaned if dmg(i) == "minor"); disp = sum(w(i) for i in cleaned if dmg(i) == "disputed")
    dmg_major_high = sum(w(i) for i in cleaned if "major" in (A[i].get("damage"), B[i].get("damage")))
    dmg_minor_or_major_high = sum(w(i) for i in cleaned if (A[i].get("damage") in ("minor", "major")) or (B[i].get("damage") in ("minor", "major")))
    dmg_minor_or_major_low = sum(w(i) for i in cleaned if A[i].get("damage") in ("minor", "major") and B[i].get("damage") in ("minor", "major"))
    nC = sum(w(i) for i in cleaned) or 1
    # causes among consensus remaining items
    rem = [i for i in ids if cons(i) == R]; causes = collections.Counter()
    for i in rem: causes[M[i]["cause"] or "unflagged"] += w(i)
    tot_rem = sum(causes.values()) or 1
    pages = sorted(set(M[i]["page"] for i in rem))
    flagged = [i for i in ids if M[i]["flag"]]; unfl = [i for i in ids if not M[i]["flag"]]
    fl_counts = collections.Counter(cons(i) for i in flagged); un_counts = collections.Counter(cons(i) for i in unfl)
    res[g] = {"items_labelled": len(ids), "weighted_story_lines": round(story_lines, 1),
              "E1_residual_rate_pct_range": e1, "weighted_remaining_consensus": round(Rc, 1), "weighted_cleaned_consensus": round(Cc, 1), "weighted_disputed_with_remaining_vote": round(Dr + Drc, 1),
              "E2_damage_among_cleaned_pct": {"major_range": [round(100 * major / nC, 1), round(100 * dmg_major_high / nC, 1)], "minor_or_major_range": [round(100 * dmg_minor_or_major_low / nC, 1), round(100 * dmg_minor_or_major_high / nC, 1)], "damage_disputed_pct": round(100 * disp / nC, 1)},
              "E3_cause_shares_among_remaining_pct": {k: round(100 * v / tot_rem, 1) for k, v in sorted(causes.items())}, "E3_remaining_items_unweighted": len(rem),
              "E4_pages_with_remaining_story_line": len(pages), "E4_pages": pages,
              "flag_check": {"flagged_labels": dict(fl_counts), "unflagged_labels": dict(un_counts)}}
agree = sum(A[i]["label"] == B[i]["label"] for i in M); res["labeller_agreement_pct"] = round(100 * agree / len(M), 1)
json.dump(res, open(OUT, "w"), indent=1); print(json.dumps(res, indent=1))
