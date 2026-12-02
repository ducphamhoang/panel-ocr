# The INPUTS of crates/pc-ocr/tests/lo4_latin_compose.rs (Latin OCR task LO-4a, spec 16.57),
# shared by the producer (lo4_cases.py: OpenCV/Pillow/numpy running the reference) and the
# independent checker (lo4_check.py: no OpenCV or Pillow for any literal). Only inputs live here;
# no expected value does.
# Pinned: Python 3.13.18, numpy 2.5.5.
import numpy as np


def pattern(w, h):
    """value = (x*x + 3*y*y + x*y + 7*x + 13*y + 29*c) mod 256, H x W x 3 uint8 -- the Rust test's
    `pattern(w, h)`. Quadratic on purpose: a linear pattern repeats under some translations (for
    (7x + 13y) mod 256, a shift by (13, -7)), so a line crop cut one pixel off could hash the same."""
    y, x, c = np.mgrid[0:h, 0:w, 0:3]
    return ((x * x + 3 * y * y + x * y + 7 * x + 13 * y + 29 * c) % 256).astype(np.uint8)


# The scripted detector paints value 0.9 on half-open rectangles (x0, y0, x1, y1) in MAP
# coordinates (columns x0..x1, rows y0..y1) of a zero map of the size it is asked for; the list
# order is the painting order and deliberately not the reading order.
MAP_VALUE = 0.9

# (label, (crop_w, crop_h), [rects])
CASES = [
    # one line in the middle, the base of the error tests
    ("one", (120, 24), [(100, 56, 220, 72)]),
    # three lines whose O1 order differs from both tracers' orders: a tall narrow line on the left
    # starting highest, a short one on the right with the highest CENTRE, a long one below
    ("three", (64, 48), [(30, 110, 170, 120), (30, 20, 50, 80), (100, 36, 160, 44)]),
    # one line through the top-left corner, one through the bottom-right corner (clamping)
    ("borders", (80, 40), [(120, 90, 215, 120), (24, 28, 86, 52)]),
    # a kept box that lies in the left detector padding (its line crop is under 6 px wide but
    # not under 6 px tall), and an ordinary line
    ("under6", (64, 32), [(60, 60, 150, 76), (0, 50, 20, 70)]),
    # a crop only 5 px tall: the one kept box has a line crop under 6 px tall
    ("short", (40, 5), [(20, 24, 100, 40)]),
    # two lines through the bottom edge whose far edges the DB step clamps to the crop size; their
    # clamped centres read left then right, their unclamped centres would read right then left
    ("clamped_centre", (80, 40), [(130, 96, 200, 104), (40, 90, 100, 124)]),
    # nothing detected
    ("empty", (120, 24), []),
    # a crop whose padded long side exceeds 960 / 2: the detector input is capped at 960
    ("capped", (1000, 100), []),
]

# Class sequences the scripted recogniser returns (one-hot rows), keyed by case and by the
# position, in O1 reading order, of the line it answers. Class indices are positions in
# ["<blank>"] + ppocrv5_latin_dict.txt + [" "]; the producer and the checker look the symbols up
# independently and assert them.
CLASS = {"blank": 0, "0": 1, "A": 11, "L": 22, "b": 38, "c": 39, "d": 40, "x": 60, "y": 61,
         "space": 837}
SCRIPTS = {
    "one": [["L", "x"]],
    # one distinct letter per line: the joined text shows which crop was read where
    "three_order": [["A"], ["b"], ["0"]],
    # leading/trailing spaces, a line of spaces only, an inner space, and a repeat split by a blank
    "three_join": [["space", "space", "A", "blank", "A", "space"],
                   ["space", "blank", "space"],
                   ["c", "space", "d", "space"]],
    "borders": [["x"], ["y"]],
    "under6": [["c"]],
    "clamped_centre": [["L"], ["0"]],
}
