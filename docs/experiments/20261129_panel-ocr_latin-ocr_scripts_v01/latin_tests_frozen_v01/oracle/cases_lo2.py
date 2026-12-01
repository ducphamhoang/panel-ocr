# Producer of the hand-built-map literals in crates/pc-ocr/tests/lo2_latin_lines.rs.
# Pinned: Python 3.13.18, opencv-python-headless 5.1.0.95, numpy 2.5.5. Run: python -I cases_lo2.py
# (from this directory; -I is fine because ref.py is loaded by path below).
import importlib.util, os, numpy as np
spec = importlib.util.spec_from_file_location("ref", os.path.join(os.path.dirname(os.path.abspath(__file__)), "ref.py"))
ref = importlib.util.module_from_spec(spec); spec.loader.exec_module(ref)
F32 = np.float32


def z(w, h):
    return np.zeros((h, w), np.float32)


def show(name, pm, w, h, W0, H0):
    rows = ref.contour_table(pm)
    boxes = ref.o1(ref.axis_boxes(pm, w, h, W0, H0))
    print(f"{name}: O1 {boxes}")
    for r in rows:
        print("    ", {k: v for k, v in r.items()})
    return boxes


W, H = 96, 64
def m96(name, pm):
    return show(name, pm, W, H, W - 32, H - 32)

pm = z(W, H); pm[20:28, 30:50] = 0.9; m96("rect", pm)
pm = z(W, H); pm[20:28, 30:50] = 0.5; m96("lowscore", pm)
pm = z(W, H); pm[20:28, 30:50] = F32(0.3); m96("exact0.3", pm)
pm = z(W, H); pm[16:32, 26:54] = F32(0.3); pm[20:28, 30:50] = 0.9; m96("halo", pm)
pm = z(W, H); pm[20:23, 30:34] = 0.99; m96("3x4", pm)
pm = z(W, H); pm[20:24, 30:34] = 0.99; m96("4x4", pm)
pm = z(W, H); pm[20:23, 30:35] = 0.99; m96("3x5 (area exactly 8)", pm)
pm = z(W, H); pm[10:40, 20:60] = 0.9; pm[15:35, 25:55] = 0.0; m96("ring", pm)
pm = z(W, H); pm[10:40, 20:60] = 0.9; pm[24:26, 39:41] = 0.0; m96("pinhole", pm)
pm = z(W, H); pm[10:20, 10:20] = 0.9; pm[20:30, 20:30] = 0.9; m96("corner-touch", pm)
pm = z(W, H); pm[5:55, 5:90] = 0.9; pm[8:52, 8:87] = 0.0; pm[20:30, 30:60] = 0.95; m96("nested", pm)
pm = z(448, 64); pm[20:44, 40:400] = 0.8; show("scaled", pm, 232, 40, 200, 8)
pm = z(W, H); pm[0:4, 0:10] = 0.9; m96("far-edge-trunc", pm)
pm = z(W, H); pm[18:22, 60:80] = 0.9; pm[10:40, 20:30] = 0.9; m96("order", pm)
pm = z(W, H); pm[30:34, 60:80] = 0.9; pm[30:34, 20:40] = 0.9; m96("same-row", pm)

# hole contour that is itself kept: a 3x3 hole of 0.25 in a 0.9 block
pm = z(W, H); pm[10:40, 20:60] = 0.9; pm[24:27, 39:42] = F32(0.25); m96("kept-hole", pm)

# The score rule (spec 16.57 item 7(d)): float64 mean cast to float32, dropped when < float32(0.6).
# A solid rectangle of 0.6_f32 whose LAST pixel (raster order) is a few ulps lower.
def bits(u):
    return np.array([u], np.uint32).view(np.float32)[0]
for name, (y0, y1, x0, x1, low) in {"score-keep": (20, 28, 30, 38, 0x3F19997F),
                                    "score-drop": (20, 24, 30, 38, 0x3F199989)}.items():
    pm = z(W, H); pm[y0:y1, x0:x1] = bits(0x3F19999A); pm[y1 - 1, x1 - 1] = bits(low)
    v = pm[y0:y1, x0:x1].ravel()
    seq = np.cumsum(v, dtype=np.float32)[-1] / F32(v.size)
    exact = v.astype(np.float64).mean()
    print(name, "f64-cast", float(np.float32(exact)), "== 0.6f32:", np.float32(exact) == F32(0.6),
          "| f32 pairwise", float(v.mean()), "| f32 sequential", float(seq), "| f64 uncast", exact)
    boxes = m96(name, pm)
    if name == "score-keep":
        assert np.float32(exact) == F32(0.6) and boxes            # kept, exactly at the threshold
        assert v.mean() < F32(0.6) and seq < F32(0.6)              # f32 accumulations would drop it
        assert exact < 0.6 and exact < float(F32(0.6))             # an uncast f64 compare would drop it
    else:
        assert np.float32(exact) < F32(0.6) and not boxes          # dropped
        assert v.mean() >= F32(0.6) and seq >= F32(0.6)            # f32 accumulations would keep it

half = [(0, 0, 10, 31), (50, 0, 60, 30)]          # centres 15.5 and 15.0
print("o1 half", ref.o1(half), "| floor-division centre (g8 harness) would give",
      sorted(half, key=lambda b: ((b[1] + b[3]) // 2, b[0])))
assert ref.o1(half) != sorted(half, key=lambda b: ((b[1] + b[3]) // 2, b[0]))
ties = [(5, 10, 20, 20), (5, 12, 30, 18), (5, 10, 30, 20), (5, 12, 20, 18), (5, 10, 20, 20)]
print("o1 ties", ref.o1(ties), "centres", [ref.o1_key(b)[0] for b in ties])
for bx in [(10, 10, 50, 30), (0, 0, 3, 3), (0, 0, 1, 1), (98, 98, 100, 100), (0, 0, 40, -15), (0, 0, -11, 20)]:
    print("crop", bx, "ratified", ref.crop_rect(bx, 100, 100), "numpy-wrap", ref.numpy_crop_rect(bx, 100, 100))
for name, (w, h) in {"232x40": (232, 40), "64x64": (64, 64), "33x33": (33, 33), "5000x32": (5000, 32),
                     "1000x200": (1000, 200), "136x72": (136, 72)}.items():
    print("det_size", name, ref.det_size(h, w))
for (w, h) in [(27, 32), (81, 32), (5, 96), (100, 48), (300, 20)]:
    print("rec_width", (w, h), ref.rec_width(w, h))
t = ["  Hello ", "", "   ", "world", " ! "]
print("join", repr(ref.join_lines(t)), "| plain join", repr(" ".join(t)), "| trim, keep empty", repr(" ".join(x.strip() for x in t)))
print("join", repr(ref.join_lines(["a  b ", " c"])), repr(ref.join_lines([" ", "  ", ""])), repr(ref.join_lines([])))
