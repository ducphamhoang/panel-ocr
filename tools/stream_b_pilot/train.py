"""Fine-tune the AOT-GAN generator on synthetic lettering over clean webtoon tiles (research pilot).
Usage: python train.py --data . --out ckpt --iters 6000 [--resume ckpt/last.pt]
Loss: L1(hole)*6 + L1(valid)*1 + perceptual(VGG19)*0.1 + style*250 + adversarial(hinge)*0.01 (AOT-GAN paper defaults, from memory)."""
import argparse, glob, os, random, sys, time
import numpy as np, cv2, torch, torch.nn as nn, torch.nn.functional as F
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from aot_arch import AOTGenerator, Discriminator
from synth import composite
ap = argparse.ArgumentParser()
ap.add_argument('--data', default='.'); ap.add_argument('--out', default='ckpt'); ap.add_argument('--iters', type=int, default=6000)
ap.add_argument('--bs', type=int, default=8); ap.add_argument('--lr', type=float, default=5e-5); ap.add_argument('--adv', type=float, default=0.01)
ap.add_argument('--resume', default=''); ap.add_argument('--save_every', type=int, default=500); ap.add_argument('--smoke', action='store_true')
a = ap.parse_args()
dev = 'cuda' if torch.cuda.is_available() else 'cpu'; os.makedirs(a.out, exist_ok=True)
def load(split):
    fs = sorted(glob.glob(os.path.join(a.data, split, '*.png')))
    return [cv2.cvtColor(cv2.imread(f), cv2.COLOR_BGR2RGB) for f in fs]
tr, va = load('train'), load('val'); print('tiles', len(tr), len(va), 'device', dev, flush=True)
if a.smoke: tr, va, a.bs = tr[:16], va[:8], 2
def batch(tiles, seeds):
    xs, ys, ms = [], [], []
    for t, s in zip(tiles, seeds):
        t2 = t
        if s % 2: t2 = t[:, ::-1]                       # random hflip (clean target flipped too)
        t2 = np.ascontiguousarray(t2); w, m = composite(t2, seed=s)
        xs.append(w); ys.append(t2); ms.append(m)
    f = lambda L: torch.from_numpy(np.stack(L)).permute(0, 3, 1, 2).float() / 127.5 - 1
    return f(xs).to(dev), f(ys).to(dev), (torch.from_numpy(np.stack(ms)).float() / 255).unsqueeze(1).to(dev)
G = AOTGenerator().to(dev); sd = torch.load(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'inpainting.ckpt'), map_location='cpu')
G.load_state_dict(sd['model'] if 'model' in sd else sd); D = Discriminator().to(dev)
og = torch.optim.Adam(G.parameters(), lr=a.lr, betas=(0.5, 0.999)); od = torch.optim.Adam(D.parameters(), lr=a.lr, betas=(0.5, 0.999))
import torchvision
vgg = torchvision.models.vgg19(weights=torchvision.models.VGG19_Weights.IMAGENET1K_V1).features[:30].to(dev).eval()
for p in vgg.parameters(): p.requires_grad = False
LAY = {3, 8, 17, 26, 29}
MEAN = torch.tensor([0.485, 0.456, 0.406], device=dev).view(1, 3, 1, 1); STD = torch.tensor([0.229, 0.224, 0.225], device=dev).view(1, 3, 1, 1)
def feats(x):
    x = ((x + 1) / 2 - MEAN) / STD; out = []
    for i, l in enumerate(vgg):
        x = l(x)
        if i in LAY: out.append(x)
    return out
def gram(f): b, c, h, w = f.shape; f = f.view(b, c, h * w); return f @ f.transpose(1, 2) / (c * h * w)
it0 = 0
if a.resume and os.path.exists(a.resume):
    c = torch.load(a.resume, map_location='cpu'); G.load_state_dict(c['G']); D.load_state_dict(c['D']); og.load_state_dict(c['og']); od.load_state_dict(c['od']); it0 = c['it']; print('resumed at', it0)
def val_l1():
    G.eval(); tot = 0
    with torch.no_grad():
        for i in range(0, len(va), 8):
            x, y, m = batch(va[i:i+8], [10_000_000 + i + j for j in range(len(va[i:i+8]))])
            p = G(x * (1 - m), m); tot += (torch.abs(p - y) * m).sum().item() / max(1.0, m.sum().item()) * len(x)
    G.train(); return tot / max(1, len(va))
rng = random.Random(7); t0 = time.time(); G.train()
for it in range(it0, a.iters):
    idx = [rng.randrange(len(tr)) for _ in range(a.bs)]
    x, y, m = batch([tr[i] for i in idx], [it * a.bs + j for j in range(a.bs)])
    xin = x * (1 - m); p = G(xin, m); comp = p * m + y * (1 - m)
    # discriminator (hinge)
    dr, df = D(y), D(comp.detach()); dl = F.relu(1 - dr).mean() + F.relu(1 + df).mean()
    od.zero_grad(); dl.backward(); od.step()
    # generator
    l1h = (torch.abs(p - y) * m).sum() / (m.sum() * 3 + 1e-6); l1v = (torch.abs(p - y) * (1 - m)).sum() / ((1 - m).sum() * 3 + 1e-6)
    fp, fy = feats(comp), feats(y); perc = sum(F.l1_loss(u, v) for u, v in zip(fp, fy)); style = sum(F.l1_loss(gram(u), gram(v)) for u, v in zip(fp, fy))
    adv = -D(comp).mean(); gl = 6 * l1h + l1v + 0.1 * perc + 250 * style + a.adv * adv
    og.zero_grad(); gl.backward(); og.step()
    if it % 50 == 0: print(f'it {it} g {gl.item():.3f} l1h {l1h.item():.3f} d {dl.item():.3f} {time.time()-t0:.0f}s', flush=True)
    if (it + 1) % a.save_every == 0 or it + 1 == a.iters:
        v = val_l1(); print(f'it {it+1} val_hole_l1 {v:.4f}', flush=True)
        torch.save({'G': G.state_dict(), 'D': D.state_dict(), 'og': og.state_dict(), 'od': od.state_dict(), 'it': it + 1}, os.path.join(a.out, 'last.pt'))
        torch.save({'model': G.state_dict()}, os.path.join(a.out, f'G_{it+1}.ckpt'))
    if a.smoke and it >= 2: break
print('done')
