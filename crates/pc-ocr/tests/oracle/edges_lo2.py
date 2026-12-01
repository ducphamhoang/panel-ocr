# Producer of the literals in crates/pc-ocr/tests/lo2_latin_map_edges.rs (spec 16.57 items 1, 6).
#
# Pinned environment: Python 3.13.18, opencv-python-headless 5.1.0.95 (cv2 5.1.0), numpy 2.5.5.
# Run: python -I edges_lo2.py  (from this directory; it imports ref.py next to it).
#
# Regions that touch the map's left or right edge. OpenCV's findContours treats everything
# outside the image as background; imageproc 0.25.1's find_contours only starts a border at a
# pixel whose IN-IMAGE left or right neighbour is background, so without a background frame
# a region is missed entirely only when every row it occupies is foreground across the whole
# width (a region with a full-width part and an interior hole loses its outer border). Each case prints the RETR_LIST contour table
# and the O1-ordered kept boxes of the reference (ref.axis_boxes) for a 96x64 map that is the
# padded crop (padded 96x64, crop 64x32), the same geometry as lo2_latin_lines.rs.
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import numpy as np, ref


def case(name, pm):
    rows = ref.contour_table(pm)
    boxes = ref.o1(ref.axis_boxes(pm, 96, 64, 64, 32))
    print(name, [(r["kind"], r["area"], r["rect"], r["fate"]) for r in rows], boxes)
    return rows, boxes


pm = np.zeros((64, 96), np.float32); pm[20:28, :] = 0.9
rows, boxes = case("full-width band", pm)
assert boxes == [(0, 0, 64, 17)]

pm = np.zeros((64, 96), np.float32); pm[10:40, :] = 0.9; pm[15:35, 30:60] = 0.0
rows, boxes = case("full-width ring", pm)
assert sorted(r["fate"] for r in rows) == ["kept", "score"]   # the outer kept, its hole dropped
assert boxes == [(0, 0, 64, 32)]

pm = np.full((64, 96), 0.9, np.float32)
rows, boxes = case("all on", pm)
assert boxes == [(0, 0, 64, 32)]

pm = np.zeros((64, 96), np.float32); pm[20:28, 0:50] = 0.9
rows, boxes = case("left-edge block", pm)
assert boxes == [(0, 0, 39, 17)]

pm = np.zeros((64, 96), np.float32); pm[20:28, 40:96] = 0.9
rows, boxes = case("right-edge block", pm)
assert boxes == [(18, 0, 64, 17)]
