# The INPUTS of crates/pc-ocr/tests/lo3_latin_preprocess.rs, shared by the producer
# (lo3_cases.py, OpenCV/Pillow/numpy) and the independent checker (lo3_check.py, no OpenCV or
# Pillow for any literal). Only inputs live here; no expected value does.
# Pinned: Python 3.13.18, numpy 2.5.5.
import numpy as np


def pattern(w, h):
    """value = (7x + 13y + 29c) mod 256, H x W x 3 uint8 -- the Rust test's `pattern(w, h)`."""
    y, x, c = np.mgrid[0:h, 0:w, 0:3]
    return ((7 * x + 13 * y + 29 * c) % 256).astype(np.uint8)


# (label, (src_w, src_h), (dst_w, dst_h), [(x, y) spot pixels])
CV2_CASES = [
    ("cv_up", (9, 5), (23, 13), [(0, 0), (1, 0), (12, 6), (22, 12)]),
    ("cv_mixed", (41, 17), (32, 32), [(9, 0), (5, 16), (31, 31)]),
    ("cv_down", (41, 37), (17, 13), [(0, 0), (8, 6), (16, 12)]),
    ("cv_one_by_one", (1, 1), (5, 3), [(0, 0), (4, 2)]),
    ("cv_one_column", (1, 7), (4, 11), [(3, 0), (2, 10)]),
    ("cv_one_row", (7, 1), (15, 2), [(2, 0), (14, 1)]),
    ("cv_half", (20, 14), (10, 7), [(0, 0), (9, 6)]),
    ("cv_same", (13, 7), (13, 7), [(12, 6)]),
]

# Same layout, Pillow BICUBIC.
PIL_CASES = [
    ("pil_up", (10, 20), (24, 48), [(0, 0), (11, 20), (23, 47)]),
    ("pil_down", (300, 96), (150, 48), [(75, 24)]),
    ("pil_vertical_first", (7, 50), (16, 48), [(0, 0), (8, 24), (15, 47)]),
    ("pil_down_vertical_first", (100, 300), (16, 48), [(8, 24)]),
    ("pil_twice_boundary", (100, 200), (24, 48), [(12, 24)]),
    ("pil_between_once_and_twice", (90, 150), (29, 48), [(14, 24)]),
    ("pil_one_by_one", (1, 1), (16, 48), [(0, 0), (15, 47)]),
    ("pil_horizontal_only", (30, 48), (50, 48), [(25, 24)]),
    ("pil_vertical_only", (20, 30), (20, 48), [(10, 24)]),
    ("pil_same", (30, 48), (30, 48), [(29, 47)]),
]

# (label, (crop_w, crop_h), [(c, y, x) spot floats]); expected sizes are printed by the scripts.
DET_CASES = [
    ("det_tiny", (4, 2), [(0, 0, 0), (2, 32, 32)]),
    ("det_tie_even", (200, 8), [(0, 0, 0), (1, 32, 224)]),
    ("det_odd", (61, 23), [(0, 0, 0), (2, 48, 96)]),
    ("det_cap_tie_even", (608, 64), [(0, 0, 0), (0, 64, 480)]),
    ("det_cap_tie_up", (608, 128), [(0, 0, 0), (2, 128, 480)]),
    ("det_floor", (2000, 1), [(0, 0, 0), (1, 16, 480)]),
]

# (label, (crop_w, crop_h), [(c, y, x) spot floats])
REC_CASES = [
    ("rec_tie_even", (27, 32), [(0, 0, 0), (2, 47, 39)]),
    ("rec_down", (300, 96), [(0, 24, 75)]),
    ("rec_min_width", (7, 50), [(0, 0, 0), (2, 47, 15)]),
    ("rec_tie_even_above_min", (37, 96), [(1, 24, 9)]),
    ("rec_very_wide", (2000, 8), [(0, 24, 6000), (2, 47, 11999)]),
    ("rec_wide_down", (4000, 200), [(1, 24, 480)]),
    ("rec_down_vertical_first", (100, 300), [(0, 24, 8)]),
    ("rec_identity", (30, 48), [(2, 47, 29)]),
]

# Normalisation tables: the triple for index v is (v, (v + 85) % 256, (v + 170) % 256), R, G, B.
def norm_triples():
    return [(v, (v + 85) % 256, (v + 170) % 256) for v in range(256)]
