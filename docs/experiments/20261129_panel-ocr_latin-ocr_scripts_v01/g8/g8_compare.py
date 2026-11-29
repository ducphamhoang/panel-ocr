# G8: official PaddleOCR weights (HF PaddlePaddle/*, converted by us with paddle2onnx 2.1.0, opset 11) vs the community ONNX files (monkt/paddleocr-onnx).
import sys, json, hashlib, glob, os
pass
import numpy as np
import onnx, onnxruntime as ort
from onnx import numpy_helper
from PIL import Image
O = sys.argv[1]; G = O + "/g8"
def weights(path):
    m = onnx.load(path); ts = [numpy_helper.to_array(t) for t in m.graph.initializer]
    for n in m.graph.node:                      # community files keep weights as Constant nodes
        if n.op_type == "Constant":
            for a in n.attribute:
                if a.name == "value": ts.append(numpy_helper.to_array(a.t))
    return ts, m
def multiset_match(a, b):
    # compare weight tensors irrespective of names/order: group by (shape,dtype), compare sorted flat values' hash of exact bytes
    def keyed(ts): return sorted((t.shape, str(t.dtype), hashlib.sha256(np.ascontiguousarray(t).tobytes()).hexdigest()) for t in ts if t.size > 1)
    ka, kb = keyed(a), keyed(b); sa, sb = set(ka), set(kb)
    return len(ka), len(kb), len(sa & sb)
def close_count(a, b):
    # for tensors not byte-identical: how many have a counterpart (same shape) within 1e-6 max abs diff
    by = {}
    for t in b:
        if t.size > 1: by.setdefault((t.shape, str(t.dtype)), []).append(t)
    ok = 0; worst = 0.0; tot = 0
    for t in a:
        if t.size <= 1: continue
        tot += 1; cand = by.get((t.shape, str(t.dtype)), []); best = min((float(np.abs(t.astype("float64") - c.astype("float64")).max()) for c in cand), default=None)
        if best is not None:
            worst = max(worst, best); ok += best <= 1e-6
    return tot, ok, worst
res = {}
for name, off, comm in (("rec (latin PP-OCRv5 mobile)", f"{G}/off_rec/official_converted.onnx", f"{O}/dl_pp/rec.onnx"),
                        ("det (PP-OCRv3 mobile)", f"{G}/off_det3/official_converted.onnx", f"{O}/dl_det3/det.onnx")):
    wa, ma = weights(off); wb, mb = weights(comm)
    n1, n2, same = multiset_match(wa, wb); tot, close, worst = close_count(wa, wb)
    res[name] = {"official_file_sha256": hashlib.sha256(open(off, "rb").read()).hexdigest(), "community_file_sha256": hashlib.sha256(open(comm, "rb").read()).hexdigest(),
                 "weight_tensors_official": n1, "weight_tensors_community": n2, "byte_identical_tensors": same, "tensors_within_1e-6_of_a_counterpart": close, "of": tot, "worst_min_abs_diff": worst,
                 "nodes_official": len(ma.graph.node), "nodes_community": len(mb.graph.node)}
    print(name, json.dumps(res[name], indent=1))
json.dump(res, open(f"{G}/g8_weights.json", "w"), indent=1)
