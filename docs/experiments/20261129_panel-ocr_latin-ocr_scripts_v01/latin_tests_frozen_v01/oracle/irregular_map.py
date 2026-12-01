# Producer of the procedurally generated irregular probability map in
# crates/pc-ocr/tests/lo2_latin_lines.rs (`an_irregular_map_yields_the_reference_line_boxes`),
# spec 16.57 item 5: "one procedurally generated irregular map in CI whose producer asserts it
# contains a hole contour, a contour dropped by area, one dropped by score and several kept boxes".
#
# Pinned environment: Python 3.13.18, opencv-python-headless 5.1.0.95 (cv2 5.1.0), numpy 2.5.5.
# Run: python -I irregular_map.py   (prints the Rust literal; exits non-zero if an assertion fails)
#
# The map is a pure integer formula; `level()` below and `irregular_level()` in the Rust test are
# the same rules in the same order and MUST be kept identical by hand (no file is shared). The
# value of a pixel is LEVELS[level(x, y)], an f32 literal table identical on both sides.
import importlib.util, os, numpy as np, cv2
spec = importlib.util.spec_from_file_location("ref", os.path.join(os.path.dirname(os.path.abspath(__file__)), "ref.py"))
ref = importlib.util.module_from_spec(spec); spec.loader.exec_module(ref)

LEVELS = [np.float32(v) for v in ("0.0", "0.1", "0.25", "0.31", "0.45", "0.55", "0.65", "0.75", "0.85", "0.95")]
MAP_W, MAP_H = 256, 160          # det_input_size of the padded 128x80 crop (crop 96x48)
PAD_W, PAD_H, CROP_W, CROP_H = 128, 80, 96, 48
BARS = [(30, 20, 120, 4), (52, 30, 200, 5), (78, 140, 236, 4), (100, 16, 90, 3)]  # (yc, x0, x1, half height)


def level(x, y):
    # 1. four wobbly text-like bars, values 0.65..0.95
    for i, (yc, x0, x1, hh) in enumerate(BARS):
        wob = (x * 7 + i * 3) % 5 - 2
        if x0 <= x < x1 and abs(y - yc - wob) <= hh:
            return 6 + (x * 13 + y * 7 + i) % 4
    # 2. a hollow frame (3 px border, 0.95) with a nested line (0.85) inside its hole
    if 120 <= x < 200 and 96 <= y < 150:
        if x < 123 or x >= 197 or y < 99 or y >= 147:
            return 9
        if 140 <= x < 180 and 119 <= y < 126:
            return 8
    # 3. an "o": 16x16 block of 0.95 with a 3x3 hole of 0.25 (the hole contour itself is kept)
    if 210 <= x < 226 and 100 <= y < 116:
        if 216 <= x < 219 and 106 <= y < 109:
            return 2
        return 9
    # 4. a low-confidence blob, checkerboard of 0.45 / 0.55 (dropped by score)
    if 20 <= x < 60 and 120 <= y < 140:
        return 4 + (x + y) % 2
    # 5. a 4x3 block of 0.95 (polygon area 6, dropped by area)
    if 100 <= x < 104 and 130 <= y < 133:
        return 9
    # 6. isolated speckles of 0.75 (area 0, dropped by area)
    if (x * 31 + y * 17) % 97 == 0:
        return 7
    # 7. sub-threshold background texture (never foreground, but it enters filled-contour means)
    if (x * x + 3 * y * y + x * y) % 13 == 0:
        return 2
    if (x + 2 * y) % 7 == 0:
        return 1
    return 0


lv = np.array([[level(x, y) for x in range(MAP_W)] for y in range(MAP_H)], np.int64)
pm = np.array(LEVELS, np.float32)[lv]
assert pm.dtype == np.float32 and pm.shape == (MAP_H, MAP_W)
assert ref.det_size(PAD_H, PAD_W) == (MAP_W, MAP_H)

rows = ref.contour_table(pm)
boxes = ref.o1(ref.axis_boxes(pm, PAD_W, PAD_H, CROP_W, CROP_H))
fate = lambda f: [r for r in rows if r["fate"] == f]
holes = [r for r in rows if r["kind"] == "hole"]
print(f"contours {len(rows)}: holes {len(holes)} (kept {sum(r['fate'] == 'kept' for r in holes)}), "
      f"dropped by area {len(fate('area'))}, dropped by score {len(fate('score'))}, kept {len(fate('kept'))}")
for r in rows:
    if r["fate"] != "area":
        print("   ", r)

# ---- the properties spec 16.57 item 5 requires, asserted before the literal is emitted
assert len(holes) >= 1, "needs a hole contour"
assert len(fate("area")) >= 1, "needs a contour dropped by area"
assert len(fate("score")) >= 1, "needs a contour dropped by score"
assert len(boxes) >= 4, "needs several kept boxes"
# ---- extra properties this map is built to have (each one is what a mutation would break)
assert any(r["fate"] == "kept" for r in holes), "a hole contour is itself kept (RETR_LIST lists holes)"
assert any(r["fate"] == "score" and r["kind"] == "outer" and r["rect"][2] >= 80 for r in rows), "the hollow frame is dropped by score"
# the nested line inside the frame's hole is kept (RETR_EXTERNAL semantics would lose it)
assert any(r["fate"] == "kept" and r["rect"][0] >= 123 and r["rect"][1] >= 99 and r["rect"][0] + r["rect"][2] <= 197 for r in rows)
# no scored contour sits within 1e-3 of the threshold, so the f32/f64 mean question is not tested here
assert all(abs(r["s64cast"] - 0.6) > 1e-3 for r in rows if "s64cast" in r)
assert all((r["s32pairwise"] < 0.6) == (r["fate"] == "score") for r in rows if "s64cast" in r)
# a mean over the component's own pixels (not the filled contour) changes at least one decision
binm = (pm > np.float32(0.3)).astype("uint8")
_, lab = cv2.connectedComponents(binm, connectivity=8)
cs, _ = cv2.findContours(binm, cv2.RETR_LIST, cv2.CHAIN_APPROX_SIMPLE)
flips = 0
for c in cs:
    if cv2.contourArea(c) < 8:
        continue
    x, y, bw, bh = cv2.boundingRect(c)
    filled = cv2.drawContours(np.zeros((bh, bw), "uint8"), [c - [x, y]], -1, 1, -1) > 0
    s = np.float32(pm[y:y+bh, x:x+bw][filled].astype(np.float64).mean())
    own = lab[y:y+bh, x:x+bw] == lab[c[0][0][1], c[0][0][0]]
    s_own = np.float32(pm[y:y+bh, x:x+bw][own].astype(np.float64).mean())
    flips += (s < np.float32(0.6)) != (s_own < np.float32(0.6))
print("decisions changed by an own-pixels mean:", flips)
assert flips >= 1
# no two kept boxes are equal on the whole O1 key (so the literal is also the unique sorted order)
assert len({ref.o1_key(b) for b in boxes}) == len(boxes)

print("O1 boxes:", boxes)
print("RUST: " + ", ".join(f"b({b[0]}, {b[1]}, {b[2]}, {b[3]})" for b in boxes))
print("sum of all map values (f64):", float(pm.astype(np.float64).sum()), "foreground pixels:", int(binm.sum()))
import hashlib
print("sha256 of the map as little-endian f32, row-major:", hashlib.sha256(pm.astype("<f4").tobytes()).hexdigest())
