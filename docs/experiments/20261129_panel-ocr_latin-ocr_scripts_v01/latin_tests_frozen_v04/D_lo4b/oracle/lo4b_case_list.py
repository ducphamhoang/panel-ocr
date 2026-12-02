# The INPUTS of the toy end-to-end tests of crates/pc-ocr/tests/lo4b_latin_engine.rs (Latin OCR
# task LO-4b, spec 16.57), read by lo4b_toy_cases.py. Only inputs live here, plus the text each crop
# is DRAWN to produce (a design intention the producer asserts; the literal in the Rust test is
# the producer's printed output). The Rust test's `draw()` is a line-for-line copy of `draw()`.
# Pinned: Python 3.13.18, numpy 2.5.5.
import numpy as np

# sha256 of the toy models as printed by lo4b_toy_models.py (pinned again in the Rust test)
TOY_SHA256 = {
    "det_ok.onnx": "179010f34b4f39be3bed1decee8f90cf883e5ca7c72fb055eeca278f8274d74c",
    "rec_ok.onnx": "69f644241af0e3cb33b8429d3d9bb2ada7d3850df1d6863676be909f47a41f62",
}

# block colours (RGB): black reads 'L', red 'a', green 't', blue 'i' through the toy recogniser
COLOUR = {"K": (0, 0, 0), "R": (255, 0, 0), "G": (0, 255, 0), "B": (0, 0, 255)}
BLOCK_W, BLOCK_H, GAP, RULE_H = 10, 14, 4, 3


def draw(w, h, lines):
    """White w x h crop; each line (x, y, word) is one block of BLOCK_W x BLOCK_H per letter of
    `word` (a key of COLOUR), BLOCK_W + GAP apart, on a black rule RULE_H tall under the whole
    line (the rule joins the blocks into one detector component; the white gaps above it read
    as blanks)."""
    img = np.full((h, w, 3), 255, np.uint8)
    for x, y, word in lines:
        cx = x
        for c in word:
            img[y:y + BLOCK_H, cx:cx + BLOCK_W] = COLOUR[c]
            cx += BLOCK_W + GAP
        img[y + BLOCK_H:y + BLOCK_H + RULE_H, x:cx - GAP] = 0
    return img


# (label, (crop_w, crop_h), [(x, y, word)], text the crop is drawn to produce)
TOY_CASES = [
    ("one_line", (100, 34), [(12, 9, "KRGB")], "Lati"),
    ("two_lines", (120, 76), [(8, 8, "KRGGB"), (20, 46, "BKR")], "Latti iLa"),
    # the second line is drawn ABOVE the first in list order and further left: O1 reads top first
    ("three_lines", (150, 116), [(60, 84, "GG"), (10, 10, "RKBR"), (30, 46, "KKK")], "aLia LLL tt"),
    ("blank", (80, 40), [], ""),
]
