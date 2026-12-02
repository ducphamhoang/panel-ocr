# A minimal ONNX ModelProto writer, protobuf wire format by hand (no `onnx` package, no
# `protobuf` package), for the tiny models of the LO-4b tests (spec 16.57 item 3).
#
# Field numbers are those of onnx/onnx.proto (IR version 7 era; unchanged since):
#   ModelProto:  ir_version=1 (varint), opset_import=8, producer_name=2, graph=7
#   OperatorSetIdProto: domain=1, version=2
#   GraphProto:  node=1, name=2, initializer=5, input=11, output=12
#   NodeProto:   input=1, output=2, name=3, op_type=4, attribute=5
#   AttributeProto: name=1, f=2 (fixed32), i=3, ints=8 (packed), type=20
#                   (AttributeType FLOAT=1, INT=2, INTS=7)
#   TensorProto: dims=1, data_type=2 (FLOAT=1, INT64=7), name=8, raw_data=9 (little-endian)
#   ValueInfoProto: name=1, type=2;  TypeProto: tensor_type=1;
#   TypeProto.Tensor: elem_type=1, shape=2;  TensorShapeProto: dim=1;
#   TensorShapeProto.Dimension: dim_value=1, dim_param=2
# Nothing here is checked by this file itself: lo4b_toy_models.py loads every model it writes
# with onnxruntime and asserts the input/output names, declared shapes and outputs.
# Pinned: Python 3.13.18 (struct only).
import struct


def _varint(n):
    if n < 0:
        n += 1 << 64
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        if n:
            out.append(b | 0x80)
        else:
            out.append(b)
            return bytes(out)


def _key(field, wire):
    return _varint((field << 3) | wire)


def f_varint(field, n):
    return _key(field, 0) + _varint(n)


def f_bytes(field, b):
    if isinstance(b, str):
        b = b.encode("utf-8")
    return _key(field, 2) + _varint(len(b)) + b


def f_fixed32_float(field, x):
    return _key(field, 5) + struct.pack("<f", x)


def f_packed_varints(field, values):
    return f_bytes(field, b"".join(_varint(v) for v in values))


FLOAT = 1
INT64 = 7


def dim(d):
    """An int is a dim_value, a str a dim_param."""
    if isinstance(d, int):
        return f_bytes(1, f_varint(1, d))
    return f_bytes(1, f_bytes(2, d))


def value_info(name, shape, elem_type=FLOAT):
    shape_msg = b"".join(dim(d) for d in shape)
    tensor_type = f_varint(1, elem_type) + f_bytes(2, shape_msg)
    return f_bytes(1, name) + f_bytes(2, f_bytes(1, tensor_type))


def tensor_f32(name, dims, values):
    values = list(values)
    n = 1
    for d in dims:
        n *= d
    assert len(values) == n, (name, dims, len(values))
    raw = struct.pack("<%df" % n, *values)
    return b"".join(f_varint(1, d) for d in dims) + f_varint(2, FLOAT) + f_bytes(8, name) + f_bytes(9, raw)


def tensor_i64(name, dims, values):
    values = list(values)
    raw = struct.pack("<%dq" % len(values), *values)
    return b"".join(f_varint(1, d) for d in dims) + f_varint(2, INT64) + f_bytes(8, name) + f_bytes(9, raw)


def attr_ints(name, values):
    return f_bytes(1, name) + f_packed_varints(8, values) + f_varint(20, 7)


def attr_int(name, value):
    return f_bytes(1, name) + f_varint(3, value) + f_varint(20, 2)


def attr_float(name, value):
    return f_bytes(1, name) + f_fixed32_float(2, value) + f_varint(20, 1)


def node(op_type, inputs, outputs, name, attrs=()):
    msg = b"".join(f_bytes(1, i) for i in inputs)
    msg += b"".join(f_bytes(2, o) for o in outputs)
    msg += f_bytes(3, name) + f_bytes(4, op_type)
    msg += b"".join(f_bytes(5, a) for a in attrs)
    return msg


def model(graph_name, nodes, inputs, outputs, initializers=(), opset=13, ir_version=7):
    g = b"".join(f_bytes(1, n) for n in nodes)
    g += f_bytes(2, graph_name)
    g += b"".join(f_bytes(5, t) for t in initializers)
    g += b"".join(f_bytes(11, v) for v in inputs)
    g += b"".join(f_bytes(12, v) for v in outputs)
    opset_msg = f_bytes(1, "") + f_varint(2, opset)
    return (f_varint(1, ir_version) + f_bytes(2, "panel-ocr lo4b_toy_models.py")
            + f_bytes(7, g) + f_bytes(8, opset_msg))
