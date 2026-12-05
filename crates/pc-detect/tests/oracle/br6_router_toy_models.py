# PRODUCER of the tiny ONNX models in crates/pc-detect/tests/data/br6/ (balloon router task T3 /
# BR-6 / RT-4, spec §16.59 pending ratification). They stand in for the real 168 MB router model so
# that the session wrapper `pc_detect::router_onnx` -- its input binding, its output decoding and
# its construction refusals -- is tested in CI without the model file (maintainer ruling: §16.58's
# B1 permission extended to the router's hand-written toy graphs, ratification item for §16.59).
#
# Protobuf by hand with the primitives of crates/pc-ocr/tests/oracle/lo4b_onnx_writer.py (no `onnx`
# package, no trained weights). Every model has the real model's I/O names and kinds:
#   inputs  `images` f32 [N,3,H,W] (H, W symbolic, as in the real model), `orig_target_sizes` i64 [N,2]
#   outputs `labels` i64 [N,2], `boxes` f32 [N,2,4], `scores` f32 [N,2]
#
# `router_ok.onnx` (the BR-6 draft's graph):
#   labels = [[2, 1]]
#   boxes  = both queries [0, 0, sizes[0], sizes[1]]           (Cast + Concat + Reshape)
#   scores = [[ReduceMean(images over every axis, in f64), 0.9]]
# `router_channels.onnx` (RT-4's graph):
#   labels = [[1, 0]]
#   boxes  = [[0.125, 0.25, 0.5, 0.75], [0.5, 0.5, 1.0, 1.0]] * [s0, s1, s0, s1]   (binary-exact fractions)
#   scores = [[mean(images[:, 0]), mean(images[:, 2])]]
# Variants of router_ok.onnx, each changing ONE thing:
#   router_bad_input_name.onnx       `images` -> `pixel_values`
#   router_bad_size_input_name.onnx  `orig_target_sizes` -> `target_sizes`
#   router_bad_output_name.onnx      `labels` -> `classes`
#   router_fixed_size.onnx           `images` declared [1,3,64,64]: onnxruntime refuses any other
#                                    size at RUN time, after construction succeeded
#
# Every written file is loaded here with onnxruntime, its I/O names/kinds ASSERTED, and the ok
# graphs RUN on the inputs the Rust tests use with the expected outputs ASSERTED (independent of the
# Rust code under test, cookbook rule 7). The sha256 printed per file is pinned in the Rust tests,
# so a test can only run against the bytes this script wrote and checked.
#
# Pinned: Python 3.13.18, numpy 2.5.5, onnxruntime 1.32.0.
# Run: python -I -B br6_router_toy_models.py <out dir>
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
_writer = os.path.join(_here, "..", "..", "..", "pc-ocr", "tests", "oracle", "lo4b_onnx_writer.py")
_spec = importlib.util.spec_from_file_location("w", _writer)
w = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(w)

OUT = sys.argv[1]
FLOAT, INT64 = w.FLOAT, w.INT64
DOUBLE = 11  # TensorProto.DOUBLE


def model(graph_name, nodes, inputs, outputs, initializers, opset=13, ir_version=7):
    """lo4b_onnx_writer.model with this producer's own name in `producer_name`."""
    g = b"".join(w.f_bytes(1, n) for n in nodes)
    g += w.f_bytes(2, graph_name)
    g += b"".join(w.f_bytes(5, t) for t in initializers)
    g += b"".join(w.f_bytes(11, v) for v in inputs)
    g += b"".join(w.f_bytes(12, v) for v in outputs)
    opset_msg = w.f_bytes(1, "") + w.f_varint(2, opset)
    return (w.f_varint(1, ir_version) + w.f_bytes(2, "panel-ocr br6_router_toy_models.py")
            + w.f_bytes(7, g) + w.f_bytes(8, opset_msg))


def io(images="images", sizes="orig_target_sizes", labels="labels", image_shape=None):
    image_shape = image_shape or ["N", 3, "H", "W"]
    inputs = [w.value_info(images, image_shape, FLOAT), w.value_info(sizes, ["N", 2], INT64)]
    outputs = [
        w.value_info(labels, ["N", 2], INT64),
        w.value_info("boxes", ["N", 2, 4], FLOAT),
        w.value_info("scores", ["N", 2], FLOAT),
    ]
    return inputs, outputs


def ok_model(images="images", sizes="orig_target_sizes", labels="labels", image_shape=None):
    nodes = [
        w.node("Identity", ["labels_c"], [labels], "labels"),
        w.node("Cast", [sizes], ["sizes_f"], "cast", [w.attr_int("to", FLOAT)]),
        w.node("Concat", ["zero2", "sizes_f", "zero2", "sizes_f"], ["flat"], "xyxy2", [w.attr_int("axis", 1)]),
        w.node("Reshape", ["flat", "box_shape"], ["boxes"], "to_boxes"),
        # the mean is taken in f64 (Cast, ReduceMean, Cast back): onnxruntime 1.32.0's f32 ReduceMean
        # over the 1,228,800 values of a uniform 640x640 page returns 0.4006426, not 0.4 (measured
        # while writing this producer), which would eat the margin the Rust test's 1e-4 relies on
        w.node("Cast", [images], ["images_d"], "to_f64", [w.attr_int("to", DOUBLE)]),
        w.node("ReduceMean", ["images_d"], ["mean_d"], "mean_all", [w.attr_int("keepdims", 0)]),
        w.node("Cast", ["mean_d"], ["mean"], "to_f32", [w.attr_int("to", FLOAT)]),
        w.node("Reshape", ["mean", "one_one"], ["mean11"], "to_11"),
        w.node("Concat", ["mean11", "second_score"], ["scores"], "scores", [w.attr_int("axis", 1)]),
    ]
    inits = [
        w.tensor_i64("labels_c", [1, 2], [2, 1]),
        w.tensor_f32("zero2", [1, 2], [0.0, 0.0]),
        w.tensor_i64("box_shape", [3], [1, 2, 4]),
        w.tensor_i64("one_one", [2], [1, 1]),
        w.tensor_f32("second_score", [1, 1], [0.9]),
    ]
    inputs, outputs = io(images, sizes, labels, image_shape)
    return model("toy_router", nodes, inputs, outputs, inits)


FRACTIONS = [0.125, 0.25, 0.5, 0.75, 0.5, 0.5, 1.0, 1.0]


def channels_model():
    nodes = [
        w.node("Identity", ["labels_c"], ["labels"], "labels"),
        w.node("Cast", ["orig_target_sizes"], ["sizes_f"], "cast", [w.attr_int("to", FLOAT)]),
        w.node("Concat", ["sizes_f", "sizes_f"], ["whwh"], "whwh", [w.attr_int("axis", 1)]),
        w.node("Reshape", ["whwh", "whwh_shape"], ["whwh3"], "to_1x1x4"),
        w.node("Mul", ["fractions", "whwh3"], ["boxes"], "scale"),
        w.node("ReduceMean", ["images"], ["plane_means"], "mean_hw",
               [w.attr_ints("axes", [2, 3]), w.attr_int("keepdims", 0)]),
        w.node("Gather", ["plane_means", "planes_0_2"], ["scores"], "planes", [w.attr_int("axis", 1)]),
    ]
    inits = [
        w.tensor_i64("labels_c", [1, 2], [1, 0]),
        w.tensor_i64("whwh_shape", [3], [1, 1, 4]),
        w.tensor_f32("fractions", [1, 2, 4], FRACTIONS),
        w.tensor_i64("planes_0_2", [2], [0, 2]),
    ]
    inputs, outputs = io()
    return model("toy_router_channels", nodes, inputs, outputs, inits)


# file name -> (bytes, input names, output names)
NAMES_OK = (["images", "orig_target_sizes"], ["labels", "boxes", "scores"])
MODELS = {
    "router_ok.onnx": (ok_model(), *NAMES_OK),
    "router_channels.onnx": (channels_model(), *NAMES_OK),
    "router_bad_input_name.onnx": (ok_model(images="pixel_values"), ["pixel_values", "orig_target_sizes"],
                                   NAMES_OK[1]),
    "router_bad_size_input_name.onnx": (ok_model(sizes="target_sizes"), ["images", "target_sizes"], NAMES_OK[1]),
    "router_bad_output_name.onnx": (ok_model(labels="classes"), NAMES_OK[0], ["classes", "boxes", "scores"]),
    "router_fixed_size.onnx": (ok_model(image_shape=[1, 3, 64, 64]), *NAMES_OK),
}


def sha(b):
    return hashlib.sha256(b).hexdigest()


def planar(rgb, side=640):
    """A uniform page as the session wrapper must feed it: planar RGB, each value / 255, 640x640."""
    x = np.empty((1, 3, side, side), np.float32)
    for c in range(3):
        x[0, c] = np.float32(rgb[c]) / np.float32(255.0)
    return x


def main():
    os.makedirs(OUT, exist_ok=True)
    so = ort.SessionOptions()
    so.log_severity_level = 3
    for fname, (blob, in_names, out_names) in MODELS.items():
        path = os.path.join(OUT, fname)
        with open(path, "wb") as f:
            f.write(blob)
        s = ort.InferenceSession(path, so, providers=["CPUExecutionProvider"])
        ins, outs = s.get_inputs(), s.get_outputs()
        assert [i.name for i in ins] == in_names, (fname, [i.name for i in ins])
        assert [o.name for o in outs] == out_names, (fname, [o.name for o in outs])
        assert [i.type for i in ins] == ["tensor(float)", "tensor(int64)"], fname
        assert [o.type for o in outs] == ["tensor(int64)", "tensor(float)", "tensor(float)"], fname
        feed = lambda x, wh: {in_names[0]: x, in_names[1]: np.array([wh], np.int64)}
        if fname == "router_channels.onnx":
            # RT-4: a pure red 200x100 page -> labels [[1,0]], boxes fractions * [200,100,200,100],
            # scores [[1.0, 0.0]]
            labels, boxes, scores = s.run(None, feed(planar((255, 0, 0)), [200, 100]))
            assert labels.tolist() == [[1, 0]], labels
            assert boxes.tolist() == [[[25.0, 25.0, 100.0, 75.0], [100.0, 50.0, 200.0, 100.0]]], boxes
            assert scores.tolist() == [[1.0, 0.0]], scores
            print(f"  run: red 200x100 -> labels {labels.tolist()} boxes {boxes.tolist()} scores {scores.tolist()}")
        elif fname == "router_fixed_size.onnx":
            assert s.run(None, feed(planar((0, 0, 0), 64), [64, 64]))[0].tolist() == [[2, 1]]
            try:
                s.run(None, feed(planar((0, 0, 0)), [30, 20]))
                raise AssertionError("640 x 640 must be refused")
            except AssertionError:
                raise
            except Exception as e:  # onnxruntime's invalid-argument error
                assert "dimension" in str(e).lower(), e
                print(f"  run: 640x640 refused: {str(e).splitlines()[0][:160]}")
        else:
            # BR-6: a uniform (51,102,153) 30x20 page -> labels [[2,1]], both boxes [0,0,30,20],
            # scores [[0.4 (mean of 0.2, 0.4, 0.6), 0.9]]
            labels, boxes, scores = s.run(None, feed(planar((51, 102, 153)), [30, 20]))
            assert labels.tolist() == [[2, 1]], labels
            assert boxes.tolist() == [[[0.0, 0.0, 30.0, 20.0], [0.0, 0.0, 30.0, 20.0]]], boxes
            assert abs(float(scores[0, 0]) - 0.4) < 1e-4 and scores[0, 1] == np.float32(0.9), scores
            if fname == "router_ok.onnx":
                print(f"  run: (51,102,153) 30x20 -> labels {labels.tolist()} boxes {boxes.tolist()} "
                      f"scores {[repr(float(v)) for v in scores[0]]}")
        print(f"{fname} bytes={len(blob)} sha256={sha(blob)} inputs={in_names} outputs={out_names}")


if __name__ == "__main__":
    main()
