# Reference for the LO-2 test literals (spec 16.57 items 1, 6, 7).
#
# Pinned environment: Python 3.13.18, opencv-python-headless 5.1.0.95 (cv2 5.1.0), numpy 2.5.5,
# Pillow 13.0.0 (Pillow is not used here).
#
# This is the axis-aligned branch of `detect()` in
# docs/experiments/20261129_panel-ocr_latin-ocr_scripts_v01/order/ocr_order.py (the measured
# oracle named by spec 16.57 item 1; `detect()` in ocr_heldout2.py is the same code), factored to
# take the probability map as input, with the four ratified differences of spec 16.57 item 7
# applied and nothing else changed:
#   (a) line crops never wrap (numpy negative end indices are NOT used);
#   (b) line texts are trimmed, empty ones dropped, joined with one U+0020 (join_lines below);
#   (c) O1 is a total order on (centre_y, x0, y0, x1, y1), centre_y = (y0+y1)/2 as a float;
#   (d) the filled-contour score is the float64 mean cast to float32, dropped when < float32(0.6).
# Every helper returns plain Python ints/floats; nothing here reads the Rust code.
import numpy as np, cv2

P = dict(scale=2.0, unclip=1.5, db_thresh=0.3, box_thresh=0.6)


def det_size(h, w):  # padded h, w -> (nw, nh); Python round() is ties-to-even
    sc = min(P["scale"], 960 / max(h, w))
    nh = max(32, int(round(h * sc / 32)) * 32); nw = max(32, int(round(w * sc / 32)) * 32)
    return nw, nh


def rec_width(w, h):
    return max(16, int(round(48 * w / h)))


def contour_table(pm):
    """Every RETR_LIST contour with its fate, so producers can assert what a map contains.
    Rows: dict(kind=outer|hole, area, rect, fate=area|score|kept, s64cast, s32pairwise, box)."""
    assert pm.dtype == np.float32
    nh, nw = pm.shape
    binm = (pm > np.float32(P["db_thresh"])).astype("uint8")   # f32 compare, strict
    cs, _ = cv2.findContours(binm, cv2.RETR_LIST, cv2.CHAIN_APPROX_SIMPLE)
    # outer/hole classification from RETR_CCOMP (holes are the contours with a parent)
    cc, hier = cv2.findContours(binm, cv2.RETR_CCOMP, cv2.CHAIN_APPROX_SIMPLE)
    holes = set()
    if hier is not None:
        for c, h in zip(cc, hier[0]):
            if h[3] >= 0:
                holes.add(c.tobytes())
    rows = []
    for c in cs:
        a = float(cv2.contourArea(c))
        x, y, bw, bh = cv2.boundingRect(c)
        row = dict(kind="hole" if c.tobytes() in holes else "outer", area=a, rect=(x, y, bw, bh))
        if a < 8:
            row["fate"] = "area"; rows.append(row); continue
        v = pm[y:y+bh, x:x+bw][cv2.drawContours(np.zeros((bh, bw), "uint8"), [c - [x, y]], -1, 1, -1) > 0]
        s64cast = np.float32(v.astype(np.float64).mean())
        s32 = v.mean()                                    # numpy float32 pairwise (the measured script)
        assert s32.dtype == np.float32
        row["s64cast"] = float(s64cast); row["s32pairwise"] = float(s32)
        row["fate"] = "score" if s64cast < np.float32(P["box_thresh"]) else "kept"
        rows.append(row)
    return rows


def axis_boxes(pm, w, h, W0, H0):
    """Kept line boxes in crop coordinates (tracer order; callers sort with o1)."""
    nh, nw = pm.shape; fx, fy = w / nw, h / nh
    out = []
    for r in contour_table(pm):
        if r["fate"] != "kept":
            continue
        x, y, bw, bh = r["rect"]
        d2 = (bw * bh) * P["unclip"] / (2 * (bw + bh))
        r["box"] = (int(max(0, (x - d2) * fx - 16)), int(max(0, (y - d2) * fy - 16)),
                    int(min(W0, (x + bw + d2) * fx - 16)), int(min(H0, (y + bh + d2) * fy - 16)))
        out.append(r["box"])
    return out


def o1_key(b):
    return ((b[1] + b[3]) / 2, b[0], b[1], b[2], b[3])


def o1(boxes):
    return sorted(boxes, key=o1_key)


def crop_rect(b, W, H):
    """(x, y, w, h) of the padded, clamped line crop, or None (spec 16.57 item 7(a): no wrap)."""
    x0 = max(0, b[0] - 4); y0 = max(0, b[1] - 4); x1 = min(W, b[2] + 4); y1 = min(H, b[3] + 4)
    w = x1 - x0; h = y1 - y0
    return (x0, y0, w, h) if w >= 6 and h >= 6 else None


def numpy_crop_rect(b, W, H):
    """What the measured script's numpy slice does (wraps on negative ends). Diagnostics only."""
    r = range(H)[slice(max(0, b[1] - 4), b[3] + 4)]; c = range(W)[slice(max(0, b[0] - 4), b[2] + 4)]
    return (c.start, r.start, len(c), len(r)) if len(r) >= 6 and len(c) >= 6 else None


def join_lines(texts):
    return " ".join(t.strip() for t in texts if t.strip())
