# G7a: per-box wall time of the Latin OCR path (ocr_order.py O1), one CPU thread. usage: g7a_latin_speed.py <scratchpad> <repo> <out_json>
import sys, json, os, time, statistics
import numpy as np
from PIL import Image
SC, REPO, OUT = sys.argv[1:4]
D = REPO + "/docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01"
src = open(D + "/order/ocr_order.py").read(); cut = src.index("def norm(s):"); src = src[:cut]
a = 'O, H, REP, OUT = sys.argv[1:5]; G = O + "/g8"'; assert a in src; src = src.replace(a, 'O = SC + "/ocrlab"; G = O + "/g8"')
b = 'S = lambda p: ort.InferenceSession(p, providers=["CPUExecutionProvider"])'; assert b in src
src = src.replace(b, 'def S(p):\n    so = ort.SessionOptions(); so.intra_op_num_threads = 1; so.inter_op_num_threads = 1; so.execution_mode = ort.ExecutionMode.ORT_SEQUENTIAL\n    return ort.InferenceSession(p, sess_options=so, providers=["CPUExecutionProvider"])')
ns = {"sys": sys, "SC": SC, "__name__": "g7a"}; exec(compile(src, "ocr_order_trimmed", "exec"), ns)
run_variant = ns["run_variant"]
fz = json.load(open(REPO + "/docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/e2e/rescue_en3/rescue_en3_frozen_v01.json"))
pages = sorted(p["file"].replace(".jpg", "") for p in fz["pages"])
work = []; skipped = []
for p in pages:
    j = json.load(open(f"{SC}/rescue3/s1_raw_B/{p}#raw.json")); im = Image.open(f"{SC}/rescue3/in/{p}.jpg").convert("RGB")
    if j["scale"] != 1.0 or list(im.size) != list(j["image_size"]): skipped.append(p); continue
    rgb = np.asarray(im); H, W = rgb.shape[:2]
    for b in j["blocks"]:
        r = b["rect"]; x1, y1, x2, y2 = max(0, r["x1"] - 2), max(0, r["y1"] - 2), min(W, r["x2"] + 2 + 3), min(H, r["y2"] + 2)
        if x2 > x1 and y2 > y1: work.append((p, rgb[y1:y2, x1:x2].copy(), (x2 - x1) * (y2 - y1)))
for _, c, _ in work[:3]: run_variant(c, "O1")
rows = []
for p, c, area in work:
    t0 = time.perf_counter(); txt = run_variant(c, "O1"); dt = time.perf_counter() - t0; rows.append({"page": p, "area": int(area), "seconds": round(dt, 4), "empty": txt.strip() == ""})
ts = sorted(r["seconds"] for r in rows)
def q(f): return ts[min(len(ts) - 1, int(f * len(ts)))]
def cls(lo, hi): v = [r["seconds"] for r in rows if lo <= r["area"] < hi]; return {"n": len(v), "median": round(statistics.median(v), 4) if v else None}
import onnxruntime, cv2
res = {"pages": len(pages), "skipped_pages": skipped, "boxes": len(rows), "median": round(statistics.median(ts), 4), "mean": round(statistics.mean(ts), 4), "p90": q(0.90), "p95": q(0.95), "max": ts[-1],
       "by_area": {"<5000": cls(0, 5000), "5000-20000": cls(5000, 20000), ">20000": cls(20000, 10**12)}, "empty_text_boxes": sum(r["empty"] for r in rows),
       "env": {"onnxruntime": onnxruntime.__version__, "opencv": cv2.__version__, "numpy": np.__version__, "cores": os.cpu_count(), "cpu": [l.split(":")[1].strip() for l in open("/proc/cpuinfo") if l.startswith("model name")][0]},
       "gate_median_le_0.3": statistics.median(ts) <= 0.3, "rule": "go" if statistics.median(ts) <= 0.2 else ("go_with_early_in_rust_check" if statistics.median(ts) <= 0.3 else "stop_and_report")}
json.dump({"summary": res, "per_box": rows}, open(OUT, "w")); print(json.dumps(res, indent=1))
