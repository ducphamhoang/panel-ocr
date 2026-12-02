# PRODUCER of the tiny ONNX models in crates/pc-ocr/tests/data/lo4b/ (Latin OCR task LO-4b,
# spec 16.57 item 3). They stand in for the two real models so that construction checks, per-box
# run failures and the session wrappers' tensor layout are tested in CI without model files.
#
# Toy detector (`det_ok.onnx`): input `x` [N,3,H,W] f32 -> ReduceMean over channels -> times -3
# -> Sigmoid -> output `fetch_name_0` [N,1,H,W]. A dark pixel of the normalised detector input
# maps to a high "probability", white to about 0.
# Toy recogniser (`rec_ok.onnx`): input `x` [N,3,48,W] f32 -> ReduceMean over the height ->
# Transpose to [N,W,3] -> MatMul [3,838] -> Add [838] -> output `fetch_name_0` [N,T,838], one time
# step per input column. Its scores are those of a nearest-prototype classifier on the column's
# mean BGR value (score_c = 2 m.p_c - |p_c|^2): white -> class 0 (blank), black -> 'L', red ->
# 'a', green -> 't', blue -> 'i'; every other class has bias -100 and never wins.
#
# The variants each change ONE thing (listed in MODELS below; `det_size64_only.onnx` and
# `rec_width16_only.onnx` declare a fixed input size, so onnxruntime refuses any other size at RUN
# time, after construction succeeded). Every written file is loaded with
# onnxruntime here and its input/output names and declared shapes are ASSERTED, and the producer
# prints the sha256 of each file (the Rust tests pin those digests, so a test can only run against
# the bytes this script wrote and checked).
#
# Pinned: Python 3.13.18, numpy 2.5.5, onnxruntime 1.32.0.
# Run: python -I -B lo4b_toy_models.py <out dir>
import hashlib
import importlib.util
import os
import sys

import numpy as np
import onnxruntime as ort

assert sys.version_info[:3] == (3, 13, 18), sys.version
assert np.__version__ == "2.5.5", np.__version__
assert ort.__version__ == "1.32.0", ort.__version__

_here = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location("w", os.path.join(_here, "lo4b_onnx_writer.py"))
w = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(w)

OUT = sys.argv[1]
N_CLASSES = 838

# class indices in ["<blank>"] + ppocrv5_latin_dict.txt + [" "] (asserted below against the dict)
CLASS = {"blank": 0, "L": 22, "a": 37, "t": 56, "i": 45}
# prototypes, mean BGR of a recogniser-input column in [-1, 1]
PROTO = {
    "blank": (0.85, 0.85, 0.85),
    "L": (0.0, 0.0, 0.0),
    "a": (0.0, -0.05, 0.65),   # red   (B, G, R)
    "t": (0.0, 0.65, 0.0),     # green
    "i": (0.65, -0.05, 0.0),   # blue
}

ch = open(os.path.join(_here, "..", "..", "assets", "ppocrv5_latin_dict.txt"), encoding="utf8").read().split("\n")
ch = ch[:-1] if ch[-1] == "" else ch
CHARSET = ["<blank>"] + ch + [" "]
assert len(CHARSET) == N_CLASSES
for name, i in CLASS.items():
    assert CHARSET[i] == ("<blank>" if name == "blank" else name), (name, i, CHARSET[i])


def rec_weights(n_classes, inf_class=None):
    wt = np.zeros((3, n_classes), np.float32)
    b = np.full((n_classes,), -100.0, np.float32)
    for name, p in PROTO.items():
        c = CLASS[name]
        p = np.array(p, np.float32)
        wt[:, c] = 2.0 * p
        b[c] = -float(p @ p)
    if inf_class is not None:
        b[inf_class] = np.inf
    return wt, b


def det_model(in_name="x", out_name="fetch_name_0", tail=None, size=None):
    last = out_name if tail is None else "p"
    nodes = [
        w.node("ReduceMean", [in_name], ["m"], "mean_c", [w.attr_ints("axes", [1]), w.attr_int("keepdims", 1)]),
        w.node("Mul", ["m", "k"], ["s"], "scale"),
        w.node("Sigmoid", ["s"], [last], "sigmoid"),
    ]
    inits = [w.tensor_f32("k", [], [-3.0])]
    out_shape = ["N", 1, "H", "W"]
    if tail == "half":   # 2x2 average pool, stride 2: a map of a quarter of the asked size
        nodes.append(w.node("AveragePool", ["p"], [out_name], "pool",
                            [w.attr_ints("kernel_shape", [2, 2]), w.attr_ints("strides", [2, 2])]))
        out_shape = ["N", 1, "H2", "W2"]
    if tail == "inf":    # divide by zero: every map value is +inf
        nodes.append(w.node("Div", ["p", "zero"], [out_name], "div0"))
        inits.append(w.tensor_f32("zero", [], [0.0]))
    in_shape = ["N", 3, "H", "W"] if size is None else [1, 3, size, size]
    if size is not None:
        out_shape = [1, 1, size, size]
    return w.model("toy_det", nodes,
                   [w.value_info(in_name, in_shape)],
                   [w.value_info(out_name, out_shape)], inits)


def rec_model(in_name="x", out_name="fetch_name_0", n_classes=N_CLASSES, class_dim=None, width=None,
              inf_class=None):
    wt, b = rec_weights(n_classes, inf_class)
    sliced = class_dim is not None
    nodes = [
        w.node("ReduceMean", [in_name], ["m"], "mean_h", [w.attr_ints("axes", [2]), w.attr_int("keepdims", 0)]),
        w.node("Transpose", ["m"], ["mt"], "to_nwc", [w.attr_ints("perm", [0, 2, 1])]),
        w.node("MatMul", ["mt", "wt"], ["s"], "proto"),
        w.node("Add", ["s", "b"], ["sb" if sliced else out_name], "bias"),
    ]
    inits = [w.tensor_f32("wt", [3, n_classes], wt.flatten()), w.tensor_f32("b", [n_classes], b)]
    if sliced:
        # keep the first W classes (W = the input width): a class dimension that no shape inference
        # can resolve, so the session itself reports it as symbolic (onnxruntime infers 838 through
        # a plain MatMul whatever the graph output declares; measured while writing this producer)
        nodes += [
            w.node("Shape", [in_name], ["wdim"], "width", [w.attr_int("start", 3), w.attr_int("end", 4)]),
            w.node("Slice", ["sb", "zero1", "wdim", "two1"], [out_name], "first_w_classes"),
        ]
        inits += [w.tensor_i64("zero1", [1], [0]), w.tensor_i64("two1", [1], [2])]
    in_shape = ["N", 3, 48, "W" if width is None else width]
    if width is not None:
        in_shape[0] = 1
    out_dim = n_classes if class_dim is None else class_dim
    return w.model("toy_rec", nodes, [w.value_info(in_name, in_shape)],
                   [w.value_info(out_name, ["N", "T", out_dim])], inits, opset=15 if sliced else 13)


# file name -> (bytes, kind, input name, output name, declared output shape)
MODELS = {
    "det_ok.onnx": (det_model(), "x", "fetch_name_0", [-1, 1, -1, -1]),
    "det_bad_input_name.onnx": (det_model(in_name="images"), "images", "fetch_name_0", [-1, 1, -1, -1]),
    "det_bad_output_name.onnx": (det_model(out_name="maps"), "x", "maps", [-1, 1, -1, -1]),
    "det_half_map.onnx": (det_model(tail="half"), "x", "fetch_name_0", [-1, 1, -1, -1]),
    "det_inf_map.onnx": (det_model(tail="inf"), "x", "fetch_name_0", [-1, 1, -1, -1]),
    "det_size64_only.onnx": (det_model(size=64), "x", "fetch_name_0", [1, 1, 64, 64]),
    "rec_ok.onnx": (rec_model(), "x", "fetch_name_0", [-1, -1, 838]),
    "rec_bad_input_name.onnx": (rec_model(in_name="pixel_values"), "pixel_values", "fetch_name_0", [-1, -1, 838]),
    "rec_bad_output_name.onnx": (rec_model(out_name="logits"), "x", "logits", [-1, -1, 838]),
    "rec_837_classes.onnx": (rec_model(n_classes=837), "x", "fetch_name_0", [-1, -1, 837]),
    "rec_symbolic_classes.onnx": (rec_model(class_dim="C"), "x", "fetch_name_0", [-1, -1, -1]),
    "rec_width16_only.onnx": (rec_model(width=16), "x", "fetch_name_0", [1, 16, 838]),
    "rec_inf_scores.onnx": (rec_model(inf_class=5), "x", "fetch_name_0", [-1, -1, 838]),
}


def sha(b):
    return hashlib.sha256(b).hexdigest()


def main():
    os.makedirs(OUT, exist_ok=True)
    so = ort.SessionOptions()
    so.log_severity_level = 3
    for fname, (blob, in_name, out_name, out_shape) in MODELS.items():
        path = os.path.join(OUT, fname)
        with open(path, "wb") as f:
            f.write(blob)
        s = ort.InferenceSession(path, so, providers=["CPUExecutionProvider"])
        ins, outs = s.get_inputs(), s.get_outputs()
        assert [i.name for i in ins] == [in_name], (fname, [i.name for i in ins])
        assert [o.name for o in outs] == [out_name], (fname, [o.name for o in outs])
        assert ins[0].type == "tensor(float)" and outs[0].type == "tensor(float)", fname
        got = [d if isinstance(d, int) else -1 for d in outs[0].shape]
        assert got == out_shape, (fname, outs[0].shape)
        # each model RUNS in onnxruntime on an input of its own declared kind
        if fname == "det_size64_only.onnx":
            x = np.random.default_rng(1).uniform(-2, 2, (1, 3, 64, 64)).astype(np.float32)
            assert s.run(None, {in_name: x})[0].shape == (1, 1, 64, 64)
            try:
                s.run(None, {in_name: np.zeros((1, 3, 64, 96), np.float32)})
                raise AssertionError("64 x 96 must be refused")
            except AssertionError:
                raise
            except Exception as e:  # onnxruntime's invalid-argument error
                assert "dimension" in str(e).lower(), e
        elif fname.startswith("det"):
            x = np.random.default_rng(1).uniform(-2, 2, (1, 3, 64, 96)).astype(np.float32)
            y = s.run(None, {in_name: x})[0]
            want = (1, 1, 32, 48) if "half" in fname else (1, 1, 64, 96)
            assert y.shape == want, (fname, y.shape)
            assert np.isfinite(y).all() == ("inf" not in fname), fname
        else:
            width = 16
            x = np.random.default_rng(2).uniform(-1, 1, (1, 3, 48, width)).astype(np.float32)
            y = s.run(None, {in_name: x})[0]
            assert y.shape[:2] == (1, width), (fname, y.shape)
            assert np.isfinite(y).all() == ("inf" not in fname), fname
        if fname == "rec_width16_only.onnx":
            x = np.zeros((1, 3, 48, 17), np.float32)
            try:
                s.run(None, {in_name: x})
                raise AssertionError("width 17 must be refused")
            except AssertionError:
                raise
            except Exception as e:  # onnxruntime's invalid-argument error
                assert "dimension" in str(e).lower(), e
        print(f"{fname} bytes={len(blob)} sha256={sha(blob)} input={in_name} output={out_name} shape={out_shape}")
    # the nearest-prototype classifier, checked on the prototypes themselves
    wt, b = rec_weights(N_CLASSES)
    for name, p in PROTO.items():
        assert int(np.argmax(np.array(p, np.float32) @ wt + b)) == CLASS[name], name


if __name__ == "__main__":
    main()
