import sys, json, subprocess, time, re, unicodedata, os
sys.path.insert(0, sys.argv[1] + "/pylib")
import numpy as np
import cv2
from PIL import Image
import onnxruntime as ort
O = sys.argv[1]
GT = {
 "en-pepper-ep06-p04": ["...not to forget our local girl, Komona's very own witch",
   "...and finally, our last participant, from the forest of Squirrel's End, Pepper!",
   "All the way from the great Technologist's Union, it's an honor to welcome the ravishing and ingenious Coriander!",
   "...Our third participant comes to us from the lands of the setting moons, Shichimi!",
   "Saffron!", "Let the games begin!", "The vote will be by applaud-o-meter", "...fear death no more, thanks to my...",
   "First up, Coriander's demonstration", "...Potion of ZOMBIFICATION!", "Ladies & Gentlemen..."],
 "es-pepper-ep06-p04": ["... sin olvidar a nuestra paisana, la bruja más querida de Komona, ¡Azafrán!",
   "Desde el gran país de la Unión de Tecnólogos, es un honor acoger a la encantadora e ingeniosa ¡Celandria!",
   "... nuestra tercera participante viene del país de las puestas de luna, ¡Shichimi!",
   "...y para terminar, nuestra última participante, del bosque de Punta de Ardilla, ¡Pimienta!",
   "¡Azafrán!", "¡Que comience el concurso!", "¡El voto se medirá por aplausómetro!",
   "...ya no hace falta tener miedo a la muerte gracias a...", "... ¡mi poción de ZOMBIFICACIÓN!",
   "Y, para comenzar, veamos la demostración de Celandria", "Damas y caballeros..."],
 "es-grandesdet23-p04": {0:"GRANDES DETECTIVES", 2:"¡TODO LO QUE HAGA ESTARÁ DENTRO DE LA LEY!",
   3:"¡BAH! ¡EL TRABAJO ES PARA LOS TONTOS! ¡YO SÉ CÓMO HACER DINERO FÁCILMENTE!",
   4:"¡ESTE CUADRO NO CUELGA DERECHO! ¡ESE HOMBRE LO SUSTITUYÓ CON OTRO FALSO!", 5:"¡EY! ¡MIRE POR DONDE CAMINA!",
   6:"TRES DÍAS MÁS TARDE...", 7:"¡NO NOTARÁN QUE NO ES EL ORIGINAL HASTA QUE LO EXAMINEN MINUCIOSAMENTE!",
   8:"¿PODRÍA DECIRLE AL DIRECTOR DEL MUSEO LO QUE SUCEDIÓ, PERO NO ME CONVIENE!", 9:"¡ESE ES EL HOMBRE QUE SE ROBÓ EL CUADRO!"},
"en-pepper-ep06-p05": {3:"...but please, save your applause, people of Komona!", 4:"Because here is MY Potion!",
   5:"The real potion you've all been waiting for: the one which will amaze your neighbors...", 6:"...make them jealous!",
   7:"...Potion of POSHNESS!", 8:"...all this is possible with the simple application of a single drop of my...",
   10:"Fantastic! Incredible!", 11:"This potion could make all of Komona rich!", 12:"Your applause can't be wrong. Coriander has already been eliminated."},
 "es-grandesdet23-p09": {0:"GRANDES DETECTIVES", 1:"¡ESA ES TOTA SANCHEZ!", 2:"¡PARECE QUE LA REINA DE LAS CARTERISTAS HA PERDIDO SU ARTE!",
   3:"DOWN", 4:"Liquidación de MEDIAS", 6:"...ENTONCES LA ARRESTAREMOS", 7:"¡TAL PARECE QUE QUIERE QUE LA ATRAPEMOS!",
   8:"¡TODO LO QUE TENEMOS QUE HACER ES SEGUIRLA HASTA LA CALLE!..."},
 "en-redsun-bb005-p04": {0:"I DO NOT LIKE THIS THING, SON... BUT OUR LIVES DEPEND ON THE MEAT I CAN BRING TO OUR LODGE. THE MARE IS MY BEST HUNTING HORSE. I CANNOT LET HER DIE FOR A COLT WHO WILL PROBABLY ALWAYS BE LAME!",
   1:"And so, the code of the wild is taught to the young Indian boy. His father, chief of his tribe, is a kindly man-but he knows that sometimes a sacrifice must be made. Either the colt must die or the fine mare, mother of the colt, will starve herself to death to stay by the side of her ailing youngster...",
   2:"BUT THAT NIGHT BEFORE THE FIRE, LITTLE FOX THOUGHT HARD, FOR HE HATED TO SEE THE BEAUTIFUL LITTLE SORREL COLT DIE... AND QUIETLY AFTER EVERYONE ELSE HAD CRAWLED UNDER BUFFALO ROBES TO SLEEP, HE CREPT OUT OF THE TEPEE, PICKED UP A LEATHER BAG OF GRAIN AND A BRAIDED BRIDLE, AND WENT DOWN THE SLOPE TO THE MARE AND HER COLT...",
   3:"S-O-O, LITTLE HORSE, I HAVE SOMETHING IN THIS BAG YOU WILL LIKE!", 4:"... LITTLE HORSE, YOU DO NOT RUN, YET I CAN SEE YOU ARE FEARFUL. YOU MUST BE VERY SICK!",
   5:"NOW, WE'RE GETTING ALONG WELL, AREN'T WE? I DON'T THINK YOU'RE AFRAID OF ME, ARE YOU, LITTLE HORSE? BUT WILL YOU FOLLOW ME?"},
}
items = []   # (set, crop name, lang, gt)
for p, v in GT.items():
    lang = "eng" if p.startswith("en-") else "spa"
    pairs = v.items() if isinstance(v, dict) else enumerate(v)
    for k, g in pairs: items.append((p, f"{p}_{k:02d}", lang, g))

def norm(s, alnum=False):
    s = s.replace("’", "'").replace("‘", "'").replace("“", '"').replace("”", '"').replace("…", "...")
    s = re.sub(r"-\s*\n\s*", "", s)           # joined hyphen-linebreaks
    s = re.sub(r"\s+", " ", s).strip().upper()
    if alnum: s = "".join(c for c in s if c.isalnum())
    return s
def lev(a, b):
    prev = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        cur = [i]
        for j, cb in enumerate(b, 1): cur.append(min(prev[j] + 1, cur[j-1] + 1, prev[j-1] + (ca != cb)))
        prev = cur
    return prev[-1]

# ---- PP-OCRv5 latin (recognition only) ----
sess = ort.InferenceSession(f"{O}/dl_pp/rec.onnx", providers=["CPUExecutionProvider"])
chars = open(f"{O}/dl_pp/dict.txt", encoding="utf8").read().split("\n")
if chars[-1] == "": chars = chars[:-1]
charset = ["<blank>"] + chars + [" "]
assert len(charset) == 504, len(charset)
def otsu(g):
    h = np.bincount(g.ravel(), minlength=256).astype(float); tot = g.size; sB = wB = 0; best = (0, 128); sm = (np.arange(256) * h).sum()
    for t in range(256):
        wB += h[t]
        if wB == 0: continue
        wF = tot - wB
        if wF == 0: break
        sB += t * h[t]; mB = sB / wB; mF = (sm - sB) / wF; v = wB * wF * (mB - mF) ** 2
        if v > best[0]: best = (v, t)
    return best[1]
def split_lines(rgb):
    g = np.asarray(Image.fromarray(rgb).convert("L")); t = otsu(g)
    text = (g < t) if np.median(g) >= 128 else (g > t)
    rows = text.sum(1); thr = max(2, 0.06 * rows.max()); on = rows > thr
    runs = []; start = None
    for y, v in enumerate(on):
        if v and start is None: start = y
        if not v and start is not None: runs.append([start, y]); start = None
    if start is not None: runs.append([start, len(on)])
    merged = []
    for r in runs:
        if merged and r[0] - merged[-1][1] < 4: merged[-1][1] = r[1]
        else: merged.append(r)
    merged = [r for r in merged if r[1] - r[0] >= 8]
    return merged or [[0, rgb.shape[0]]]
def pp_line(rgb_line):
    h, w = rgb_line.shape[:2]; nw = max(16, int(round(48 * w / h)))
    im = Image.fromarray(rgb_line).resize((nw, 48), Image.BICUBIC)
    a = np.asarray(im).astype("float32")[:, :, ::-1] / 255.0          # BGR like PaddleOCR/cv2
    a = ((a - 0.5) / 0.5).transpose(2, 0, 1)[None]
    out = sess.run(None, {"x": a})[0][0]                               # (T, 504)
    idx = out.argmax(1); res = []; prev = -1
    for i in idx:
        if i != prev and i != 0: res.append(charset[i])
        prev = i
    return "".join(res)
def pp_ocr(path):
    rgb = np.asarray(Image.open(path).convert("RGB")); lines = []
    for y0, y1 in split_lines(rgb):
        y0 = max(0, y0 - 4); y1 = min(rgb.shape[0], y1 + 4); lines.append(pp_line(rgb[y0:y1]))
    return " ".join(lines)

def tess_lines(path, lang):
    out = subprocess.run(["tesseract", path, "stdout", "-l", lang, "--psm", "6", "--tessdata-dir", f"{O}/dl_tess", "tsv"], capture_output=True, text=True).stdout.split("\n")
    L = []
    for ln in out[1:]:
        f = ln.split("\t")
        if len(f) >= 12 and f[0] == "4": L.append((int(f[6]), int(f[7]), int(f[6]) + int(f[8]), int(f[7]) + int(f[9])))
    return sorted(L, key=lambda b: (b[1], b[0]))
CRAFT = json.load(open(f"{O}/craft_crops.json"))
def craft_lines(name):
    bx = sorted(CRAFT.get(name, []), key=lambda b: (b[1] + b[3]) / 2); lines = []
    for b in bx:
        for ln in lines:
            ov = min(ln[3], b[3]) - max(ln[1], b[1])
            if ov > 0.5 * min(ln[3] - ln[1], b[3] - b[1]):
                ln[0] = min(ln[0], b[0]); ln[1] = min(ln[1], b[1]); ln[2] = max(ln[2], b[2]); ln[3] = max(ln[3], b[3]); break
        else: lines.append(list(b))
    return [tuple(int(round(v)) for v in l) for l in sorted(lines, key=lambda l: l[1])]
def pp_from_lines(path, lines):
    rgb = np.asarray(Image.open(path).convert("RGB")); H, W = rgb.shape[:2]; outl = []
    for x0, y0, x1, y1 in lines:
        if x1 - x0 < 6 or y1 - y0 < 6: continue
        x0 = max(0, x0 - 4); y0 = max(0, y0 - 4); x1 = min(W, x1 + 4); y1 = min(H, y1 + 4)
        outl.append(pp_line(rgb[y0:y1, x0:x1]))
    return " ".join(outl)

# ---- PP-OCR DB text-line detector (ONNX), PaddleOCR-style pre/post-processing; rules fixed before the run ----
DET = {v: ort.InferenceSession(f"{O}/dl_det{v}/det.onnx", providers=["CPUExecutionProvider"]) for v in (5, 3)}
DB_THRESH, BOX_THRESH, PAD = float(os.environ.get('DB_THRESH', 0.3)), float(os.environ.get('BOX_THRESH', 0.6)), 16
UNCLIP, SCALE = float(os.environ.get('UNCLIP', 1.5)), float(os.environ.get('SCALE', 2.0))
MEAN = np.array([0.485, 0.456, 0.406], "float32"); STD = np.array([0.229, 0.224, 0.225], "float32")
def db_lines(path, ver):
    rgb = np.asarray(Image.open(path).convert("RGB")); H0, W0 = rgb.shape[:2]
    padded = np.pad(rgb, ((PAD, PAD), (PAD, PAD), (0, 0)), constant_values=255)
    h, w = padded.shape[:2]; sc = min(SCALE, 960 / max(h, w))
    nh = max(32, int(round(h * sc / 32)) * 32); nw = max(32, int(round(w * sc / 32)) * 32)
    im = cv2.resize(padded, (nw, nh)); a = (im[:, :, ::-1].astype("float32") / 255.0 - MEAN) / STD   # BGR + ImageNet stats, as PaddleOCR does
    pm = DET[ver].run(None, {"x": a.transpose(2, 0, 1)[None]})[0][0, 0]
    bitmap = (pm > DB_THRESH).astype("uint8")
    cnts, _ = cv2.findContours(bitmap, cv2.RETR_LIST, cv2.CHAIN_APPROX_SIMPLE); boxes = []
    for c in cnts:
        if cv2.contourArea(c) < 8: continue
        x, y, bw, bh = cv2.boundingRect(c)
        score = pm[y:y + bh, x:x + bw][cv2.drawContours(np.zeros((bh, bw), "uint8"), [c - [x, y]], -1, 1, -1) > 0].mean()
        if score < BOX_THRESH: continue
        d = (bw * bh) * UNCLIP / (2 * (bw + bh))                                    # PaddleOCR unclip distance
        x0 = (x - d) / nw * w - PAD; x1 = (x + bw + d) / nw * w - PAD; y0 = (y - d) / nh * h - PAD; y1 = (y + bh + d) / nh * h - PAD
        boxes.append((int(max(0, x0)), int(max(0, y0)), int(min(W0, x1)), int(min(H0, y1))))
    return sorted(boxes, key=lambda b: ((b[1] + b[3]) // 2, b[0]))
def tess(path, lang, datadir=None):
    cmd = ["tesseract", path, "stdout", "-l", lang, "--psm", "6"] + (["--tessdata-dir", datadir] if datadir else [])
    return subprocess.run(cmd, capture_output=True, text=True).stdout
engines = {"PP naive lines": lambda p, l: pp_ocr(p), "PP + Tesseract lines": lambda p, l: pp_from_lines(p, tess_lines(p, l)), "PP + CRAFT lines": lambda p, l: pp_from_lines(p, craft_lines(os.path.basename(p)[:-4])), "PP + DB-v5-server lines": lambda p, l: pp_from_lines(p, db_lines(p, 5)), "PP + DB-v3-mobile lines": lambda p, l: pp_from_lines(p, db_lines(p, 3)), "Tesseract5 psm6": lambda p, l: tess(p, l, f"{O}/dl_tess")}
if os.environ.get('ONLY'): engines = {k: v for k, v in engines.items() if os.environ['ONLY'] in k}
res = {e: {} for e in engines}; times = {e: 0.0 for e in engines}; rows = []
for (setn, name, lang, gt) in items:
    row = {"crop": name, "gt": gt}
    for e, f in engines.items():
        t0 = time.time(); out = f(f"{O}/crops/{name}.png", lang); times[e] += time.time() - t0; row[e] = out.strip().replace("\n", " ")
    rows.append((setn, row))
json.dump([r for _, r in rows], open(f"{O}/ocr_results3_{os.environ.get('TAG','main')}.json", "w"), ensure_ascii=False, indent=1)
print(f"{len(items)} crops; total OCR time per engine (s): " + ", ".join(f"{e}: {t:.1f}" for e, t in times.items()))
for alnum in (False, True):
    print("\nCER (edit distance / reference chars), " + ("letters+digits only" if alnum else "all characters incl. punctuation, case-insensitive"))
    for setn in GT:
        line = f"{setn:24}"
        for e in engines:
            d = n = 0
            for s, r in rows:
                if s != setn: continue
                g = norm(r["gt"], alnum); o = norm(r[e], alnum); d += lev(g, o); n += len(g)
            line += f" | {e}: {d/n*100:5.1f}%"
        print(line)
    line = f"{'ALL':24}"
    for e in engines:
        d = n = 0
        for s, r in rows:
            g = norm(r["gt"], alnum); o = norm(r[e], alnum); d += lev(g, o); n += len(g)
        line += f" | {e}: {d/n*100:5.1f}%"
    print(line)
