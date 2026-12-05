"""Synthetic lettering renderer for the Stream B fine-tune pilot (research only).
Returns (text_layer_rgb, alpha) for a TxT tile; the mask is the dilated alpha."""
import glob, os, random, math
import numpy as np, cv2
from PIL import Image, ImageDraw, ImageFont
HERE = os.path.dirname(os.path.abspath(__file__))
FONTS = sorted(glob.glob(os.path.join(HERE, 'fonts', '*')))
WORDS = ['BOOM','CRASH','WHOOSH','BANG','SLASH','THUD','ZAP','POW','SPLASH','CRACK','RUMBLE','SWISH','KRAK','BZZT','FWOOSH',
         'CLANG','SMASH','VROOM','THWACK','SNAP','GRRR','AAAH','HA HA','OH NO','WHAT?!','STOP!','RUN!','GO!','NOW','EPISODE','CHAPTER',
         'TO BE CONTINUED','THE END','Sound','Boom','Splash','Crash!','...','?!','!!!','Credits','Art by','Story','Page','LOADING']
PALETTE = [(255,255,255),(0,0,0),(255,230,40),(230,40,40),(40,120,255),(255,140,0),(60,200,90),(255,60,160),(20,20,60),(250,250,250)]
def _rand_word(rng):
    w = rng.choice(WORDS)
    if rng.random() < 0.2: w = ''.join(rng.choice('ABCDEFGHIJKLMNOPQRSTUVWXYZ') for _ in range(rng.randint(2, 7)))
    return w
def _render_one(T, rng):
    big = T * 2
    font = ImageFont.truetype(rng.choice(FONTS), rng.randint(int(T*0.12), int(T*0.45)))
    word = _rand_word(rng)
    fill = rng.choice(PALETTE); line = rng.choice([c for c in PALETTE if c != fill])
    sw = rng.choice([0, 0, 2, 3, 4, 6, 8])
    img = Image.new('RGBA', (big, big), (0, 0, 0, 0)); d = ImageDraw.Draw(img)
    bb = d.textbbox((0, 0), word, font=font, stroke_width=sw)
    w, h = bb[2]-bb[0], bb[3]-bb[1]
    if w <= 0 or h <= 0: return None
    pos = (big//2 - w//2 - bb[0], big//2 - h//2 - bb[1])
    if rng.random() < 0.3:   # shadow
        off = rng.randint(2, 6); d.text((pos[0]+off, pos[1]+off), word, font=font, fill=(0,0,0,150), stroke_width=sw, stroke_fill=(0,0,0,150))
    if sw and rng.random() < 0.5:   # double outline
        d.text(pos, word, font=font, fill=fill+(255,), stroke_width=sw+rng.randint(2,4), stroke_fill=rng.choice(PALETTE)+(255,))
    d.text(pos, word, font=font, fill=fill+(255,), stroke_width=sw, stroke_fill=line+(255,))
    a = np.array(img).astype(np.float32)
    # geometry: stretch, rotation, shear, perspective, wave
    sx, sy = rng.uniform(0.6, 1.7), rng.uniform(0.8, 1.3)
    ang = rng.uniform(-35, 35) if rng.random() < 0.75 else 0
    sh = rng.uniform(-0.3, 0.3) if rng.random() < 0.4 else 0
    M = cv2.getRotationMatrix2D((big/2, big/2), ang, 1.0)
    M = M @ np.array([[sx, sh, big/2*(1-sx)], [0, sy, big/2*(1-sy)], [0, 0, 1]])[:3] if False else M
    S = np.array([[sx, sh, big/2*(1-sx-sh)], [0, sy, big/2*(1-sy)]], np.float32)
    a = cv2.warpAffine(a, S, (big, big), flags=cv2.INTER_LINEAR)
    a = cv2.warpAffine(a, M, (big, big), flags=cv2.INTER_LINEAR)
    if rng.random() < 0.35:  # wave
        amp, per = rng.uniform(3, 14), rng.uniform(60, 200)
        ys, xs = np.mgrid[0:big, 0:big].astype(np.float32)
        a = cv2.remap(a, xs, ys + amp*np.sin(xs/per*2*math.pi), cv2.INTER_LINEAR)
    if rng.random() < 0.3:  # perspective
        k = rng.uniform(0.05, 0.2)*big
        src = np.float32([[0,0],[big,0],[big,big],[0,big]]); dst = src + np.float32([[rng.uniform(0,k), rng.uniform(0,k)],[-rng.uniform(0,k), rng.uniform(0,k)],[-rng.uniform(0,k), -rng.uniform(0,k)],[rng.uniform(0,k), -rng.uniform(0,k)]])
        a = cv2.warpPerspective(a, cv2.getPerspectiveTransform(src, dst), (big, big))
    a = cv2.resize(a, (T, T), interpolation=cv2.INTER_AREA)
    # random placement shift
    dx, dy = rng.randint(-T//3, T//3), rng.randint(-T//3, T//3)
    a = np.roll(a, (dy, dx), axis=(0, 1))
    a[..., 3] *= rng.uniform(0.85, 1.0)
    return a
def synth_layer(T=256, seed=None, n=None):
    rng = random.Random(seed)
    n = n or rng.choice([1, 1, 2, 3])
    rgb = np.zeros((T, T, 3), np.float32); alpha = np.zeros((T, T), np.float32)
    for _ in range(n):
        a = _render_one(T, rng)
        if a is None: continue
        al = a[..., 3:4] / 255.0
        rgb = rgb * (1 - al) + a[..., :3] * al; alpha = alpha + (1 - alpha) * al[..., 0]
    return rgb.astype(np.uint8), alpha
def composite(clean_rgb, seed=None):
    """clean_rgb HxWx3 uint8 (RGB) -> (with_text, mask uint8 0/255)."""
    T = clean_rgb.shape[0]
    rgb, alpha = synth_layer(T, seed)
    out = (clean_rgb.astype(np.float32) * (1 - alpha[..., None]) + rgb.astype(np.float32) * alpha[..., None]).astype(np.uint8)
    m = (alpha > 0.02).astype(np.uint8)
    m = cv2.dilate(m, np.ones((3, 3), np.uint8))
    return out, m * 255
