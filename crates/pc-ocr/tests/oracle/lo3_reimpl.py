# Independent re-implementation of the two u8 resizers and the two input tensors of
# crates/pc-ocr/tests/lo3_latin_preprocess.rs, written from the documented algorithms and NOT
# calling OpenCV or Pillow (imported by lo3_check.py, which is the second derivation of every
# literal; lo3_cases.py is the first and calls cv2/PIL directly).
# Pinned: Python 3.13.18, numpy 2.5.5 (no OpenCV, no Pillow in this module).
#
# Sources of the algorithms (OpenCV 5.1.0 modules/imgproc/src/resize.cpp and
# hal/ipp/src/resize_ipp.cpp; Pillow 13.0.0 src/libImaging/Resample.c), read and then confirmed
# by lo3_check.py --sweep against the real libraries. The reading was wrong twice before the sweep
# caught it (vertical clamping, pass order), so the sweep, not the reading, is the evidence:
#  * OpenCV INTER_LINEAR on CV_8U (generic path; the IPP HAL declines 8U linear when
#    IPP_CALLS_ENFORCED is off): per-axis offset f = float((d + 0.5) * (src/dst) - 0.5),
#    s = floor(f), f -= s. HORIZONTAL axis: clamped at both borders (f = 0, s = 0 or src-1).
#    VERTICAL axis: f is NOT clamped; only the two row indices s, s+1 are clipped into the image.
#    Coefficients saturate_cast<short>((1-f)*2048), saturate_cast<short>(f*2048) (round half to
#    even); horizontal pass in int, D = S[s]*a0 + S[s+1]*a1; vertical pass
#    VResizeLinear<uchar,int,short,FixedPtCast<int,uchar,22>> specialisation:
#    out = sat_u8((((b0 * (D0 >> 4)) >> 16) + ((b1 * (D1 >> 4)) >> 16) + 2) >> 2).
#    Same size: a copy. Exactly 2x down on both axes: the INTER_AREA fast path, equal by
#    construction to the formula above.
#  * Pillow BICUBIC: bicubic_filter with a = -0.5, support 2 * max(1, scale), precompute_coeffs
#    (center = (x + 0.5) * scale; xmin = int(center - support + 0.5) clamped to 0;
#    xmax = int(center + support + 0.5) clamped to the size; weights
#    filter((i + xmin - center + 0.5) / filterscale), normalised by their sum),
#    normalize_coeffs_8bpc (PRECISION_BITS = 22, round half away from zero), each pass
#    ss = 2^21 + sum(p * k), out = clip(ss >> 22, 0, 255). A pass is skipped when its axis keeps
#    its size. Pass ORDER (new in Pillow 13.0.0, absent through 12.3.0): vertical first when
#    (in_h - h) > 0 and (in_h - h) > 2 * (in_w - w), otherwise horizontal first.
import math
import struct
import numpy as np

F32 = np.float32


def pattern(w, h):
    """value = (7x + 13y + 29c) mod 256, H x W x 3 uint8 (the same formula as the Rust test)."""
    y, x, c = np.mgrid[0:h, 0:w, 0:3]
    return ((7 * x + 13 * y + 29 * c) % 256).astype(np.uint8)


# ----------------------------------------------------------------------------- OpenCV linear
def _cv_axis(src, dst, clamp_coeffs):
    """Per destination index: the two source indices (clamped into the image) and the two
    coefficients. OpenCV clamps the COEFFICIENTS (f = 0) only on the horizontal axis; on the
    vertical axis it keeps the unclamped fraction and only clamps the two ROW indices
    (resizeGeneric_Invoker: clip(sy0 + k, 0, height)), so a border row can be weighted
    (1 - f, f) against itself."""
    scale = 1.0 / (dst / src)              # OpenCV: scale_x = 1. / inv_scale_x, double
    offs, coefs = [], []
    for d in range(dst):
        f = float(F32((d + 0.5) * scale - 0.5))   # (float)((dx+0.5)*scale_x - 0.5)
        s = math.floor(f)
        f = float(F32(f - s))
        if clamp_coeffs:
            if s < 0:
                f, s = 0.0, 0
            if s >= src - 1:
                f, s = 0.0, src - 1
        c0 = float(F32(1.0 - f)) * 2048.0           # cbuf[0] = 1.f - fx (float)
        c1 = f * 2048.0
        a0, a1 = round(float(F32(c0))), round(float(F32(c1)))   # cvRound: half to even
        clampi = lambda i: min(max(i, 0), src - 1)
        offs.append((clampi(s), clampi(s + 1)))
        coefs.append((a0, a1))
    return offs, coefs


def cv2_linear_u8(img, w, h, coef_scale=2048):
    assert coef_scale == 2048
    sh, sw = img.shape[:2]
    if (sw, sh) == (w, h):
        return img.copy()
    xo, xc = _cv_axis(sw, w, True)
    yo, yc = _cv_axis(sh, h, False)
    src = img.astype(np.int64)
    # horizontal pass on every source row
    hor = np.zeros((sh, w, 3), np.int64)
    for d, ((s0, s1), (a0, a1)) in enumerate(zip(xo, xc)):
        hor[:, d] = src[:, s0] * a0 + src[:, s1] * a1
    out = np.zeros((h, w, 3), np.int64)
    for d, ((r0, r1), (b0, b1)) in enumerate(zip(yo, yc)):
        v = ((b0 * (hor[r0] >> 4)) >> 16) + ((b1 * (hor[r1] >> 4)) >> 16)
        out[d] = (v + 2) >> 2
    return np.clip(out, 0, 255).astype(np.uint8)


# ----------------------------------------------------------------------------- Pillow bicubic
def _bicubic(x, a=-0.5):
    x = abs(x)
    if x < 1.0:
        return ((a + 2.0) * x - (a + 3.0)) * x * x + 1
    if x < 2.0:
        return (((x - 5) * x + 8) * x - 4) * a
    return 0.0


def _pil_coeffs(insize, outsize, a=-0.5):
    scale = insize / outsize
    filterscale = max(scale, 1.0)
    support = 2.0 * filterscale
    out = []
    for xx in range(outsize):
        center = (xx + 0.5) * scale
        ss = 1.0 / filterscale
        xmin = int(center - support + 0.5)
        if xmin < 0:
            xmin = 0
        xmax = int(center + support + 0.5)
        if xmax > insize:
            xmax = insize
        xmax -= xmin
        ws = [_bicubic((x + xmin - center + 0.5) * ss, a) for x in range(xmax)]
        ww = sum(ws)  # sequential double sum, the C loop's order
        if ww != 0.0:
            ws = [w / ww for w in ws]
        ks = [int(-0.5 + w * (1 << 22)) if w < 0 else int(0.5 + w * (1 << 22)) for w in ws]
        out.append((xmin, ks))
    return out


def _pil_pass(src, outsize, axis, a=-0.5, clip=True):
    """One pass along `axis` (1 = horizontal, 0 = vertical) of an int64 H x W x 3 array."""
    insize = src.shape[axis]
    co = _pil_coeffs(insize, outsize, a)
    shape = list(src.shape)
    shape[axis] = outsize
    out = np.zeros(shape, np.int64)
    for o, (xmin, ks) in enumerate(co):
        ss = np.full(src.take(0, axis=axis).shape, 1 << 21, np.int64)
        for i, k in enumerate(ks):
            ss = ss + src.take(xmin + i, axis=axis) * k
        v = ss >> 22
        if axis == 1:
            out[:, o] = v
        else:
            out[o] = v
    return np.clip(out, 0, 255) if clip else out


def horizontal_first(sw, sh, w, h):
    """Resample.c ImagingResampleInner: the vertical pass runs first when the height shrinks
    by more than twice the amount the width does (integer differences, the width's may be < 0)."""
    return not ((sh - h) > 0 and (sh - h) > (sw - w) * 2)


def pil_bicubic_u8(img, w, h, a=-0.5, clip_between=True):
    sh, sw = img.shape[:2]
    cur = img.astype(np.int64)
    if horizontal_first(sw, sh, w, h):
        if w != sw:
            cur = _pil_pass(cur, w, 1, a, clip=clip_between)
        if h != sh:
            cur = _pil_pass(cur, h, 0, a)
    else:
        if h != sh:
            cur = _pil_pass(cur, h, 0, a, clip=clip_between)
        if w != sw:
            cur = _pil_pass(cur, w, 1, a)
    return np.clip(cur, 0, 255).astype(np.uint8)


def pil_unclipped_extremes(img, w, h):
    """(min, max) of the first pass's (accumulator >> 22) before its clip, then of the second
    pass's on the clipped first-pass output, in Pillow's pass order: shows that a case clips."""
    sh, sw = img.shape[:2]
    cur = img.astype(np.int64)
    axes = [(w, 1, sw), (h, 0, sh)] if horizontal_first(sw, sh, w, h) else [(h, 0, sh), (w, 1, sw)]
    ext = []
    for size, axis, insize in axes:
        if size != insize:
            cur = _pil_pass(cur, size, axis, clip=False)
        ext.append((int(cur.min()), int(cur.max())))
        cur = np.clip(cur, 0, 255)
    return tuple(ext)


# ----------------------------------------------------------------------------- f32 arithmetic
def f32(v):
    """Round a Python float (f64) to the nearest f32. For one +, -, *, / of two f32 values,
    doing it in f64 and rounding once to f32 equals the f32 operation (53 >= 2*24 + 2)."""
    return struct.unpack("<f", struct.pack("<f", v))[0]


MEAN = [f32(0.485), f32(0.456), f32(0.406)]
STD = [f32(0.229), f32(0.224), f32(0.225)]


def det_norm(px_rgb):
    """B, G, R values of ((x / 255) - MEAN[i]) / STD[i], i indexing the BGR order."""
    bgr = [px_rgb[2], px_rgb[1], px_rgb[0]]
    return [f32(f32(f32(float(v) / 255.0) - MEAN[i]) / STD[i]) for i, v in enumerate(bgr)]


def rec_norm(px_rgb):
    bgr = [px_rgb[2], px_rgb[1], px_rgb[0]]
    return [f32(f32(f32(float(v) / 255.0) - 0.5) / 0.5) for v in bgr]


def _f32_bytes_chw(img_u8, norm):
    h, w = img_u8.shape[:2]
    # 256-entry lookup per plane, values computed by `norm` one scalar at a time
    lut = np.zeros((3, 256), np.float32)
    for v in range(256):
        b, g, r = norm([0, 0, v])[0], norm([0, v, 0])[1], norm([v, 0, 0])[2]
        lut[0, v], lut[1, v], lut[2, v] = b, g, r
    planes = [lut[0][img_u8[:, :, 2]], lut[1][img_u8[:, :, 1]], lut[2][img_u8[:, :, 0]]]
    return np.ascontiguousarray(np.stack(planes)).astype("<f4")


def round_half_even(v):
    return round(v)  # Python 3 round is ties-to-even on floats


def det_size(pw, ph, scale=2.0, cap=960):
    sc = min(scale, cap / max(ph, pw))
    side = lambda v: max(32, int(round_half_even(v * sc / 32)) * 32)
    return side(pw), side(ph)


def det_tensor(rgb, pad=16, cap=960):
    padded = np.pad(rgb, ((pad, pad), (pad, pad), (0, 0)), constant_values=255)
    ph, pw = padded.shape[:2]
    nw, nh = det_size(pw, ph, cap=cap)
    return _f32_bytes_chw(cv2_linear_u8(padded, nw, nh), det_norm), nw, nh, pw, ph


def rec_width(w, h, height=48):
    return max(16, int(round_half_even(height * w / h)))


def rec_tensor(rgb, height=48):
    h, w = rgb.shape[:2]
    nw = rec_width(w, h, height)
    return _f32_bytes_chw(pil_bicubic_u8(rgb, nw, height), rec_norm), nw
