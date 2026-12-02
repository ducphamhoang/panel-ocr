# INPUT producer (not an oracle) for the opt-in real-weights tests of
# crates/pc-ocr/tests/lo4b_latin_engine_real.rs (Latin OCR task LO-4b): renders four synthetic
# box crops, black text on white. Two fonts: Aileron Regular, embedded in Pillow
# (ImageFont.load_default(size); CC0), for the ASCII crops, and DejaVu Sans (DejaVuSans.ttf, the
# Bitstream Vera / DejaVu free licence; path in $LO4B_DEJAVU_SANS, sha256 asserted) for the
# accented crops, because the embedded Aileron has no glyphs for c-cedilla, e-grave or e-acute
# (measured: a first rendering with it read "a va trs bien," and "No lo sX.").
#
# The committed PNGs are the inputs, not this script's re-run: glyph rasterisation depends on the
# FreeType build, so a re-run elsewhere may give other bytes. lo4b_real_cases.py and the Rust test
# pin each PNG's sha256, so a re-rendered file cannot silently replace a committed one.
#
# Pinned: Python 3.13.18, Pillow 13.0.0 (FreeType 2 support).
# Run: LO4B_DEJAVU_SANS=/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf python -I -B lo4b_make_crops.py <out dir>
import hashlib
import os
import sys

import PIL
from PIL import Image, ImageDraw, ImageFont

assert sys.version_info[:3] == (3, 13, 18), sys.version
assert PIL.__version__ == "13.0.0", PIL.__version__

OUT = sys.argv[1]

DEJAVU_SHA = "ae7b7855e115a5966d8b1b3f80f254ccc117ec86f9965e202ee2940453837280"

# (file, font, font size, lines, left/top margin, line spacing)
CROPS = [
    ("real_one_line.png", "aileron", 26, ["Hello, world!"], 10, 0),
    ("real_two_lines.png", "aileron", 24, ["WHERE ARE YOU", "GOING NOW?"], 12, 8),
    ("real_three_lines.png", "dejavu", 22, ["Ça va très bien,", "merci beaucoup.", "Et toi ?"], 10, 6),
    ("real_spanish.png", "dejavu", 24, ["¿Qué pasó aquí?", "No lo sé."], 12, 8),
]


def load_font(which, size):
    if which == "aileron":
        font = ImageFont.load_default(size=size)
        assert font.getname() == ("Aileron", "Regular"), font.getname()
        return font
    path = os.environ["LO4B_DEJAVU_SANS"]
    with open(path, "rb") as f:
        assert hashlib.sha256(f.read()).hexdigest() == DEJAVU_SHA, path
    font = ImageFont.truetype(path, size)
    assert font.getname() == ("DejaVu Sans", "Book"), font.getname()
    return font


def render(which, size, lines, margin, spacing):
    font = load_font(which, size)
    boxes = [font.getbbox(t) for t in lines]
    line_h = max(b[3] for b in boxes)
    width = max(b[2] for b in boxes) + 2 * margin
    height = len(lines) * line_h + (len(lines) - 1) * spacing + 2 * margin
    img = Image.new("RGB", (width, height), (255, 255, 255))
    d = ImageDraw.Draw(img)
    for i, t in enumerate(lines):
        d.text((margin, margin + i * (line_h + spacing)), t, font=font, fill=(0, 0, 0))
    return img


def main():
    os.makedirs(OUT, exist_ok=True)
    for fname, which, size, lines, margin, spacing in CROPS:
        path = os.path.join(OUT, fname)
        render(which, size, lines, margin, spacing).save(path, optimize=False)
        with open(path, "rb") as f:
            data = f.read()
        print(f"{fname} bytes={len(data)} sha256={hashlib.sha256(data).hexdigest()} lines={lines!r}")


if __name__ == "__main__":
    main()
