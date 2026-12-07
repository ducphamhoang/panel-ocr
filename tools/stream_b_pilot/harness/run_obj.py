import sys,os,glob,json,time,numpy as np,cv2,torch,onnxruntime as ort
from PIL import Image
Image.MAX_IMAGE_PIXELS=None
FT='/tmp/claude-0/-home-user-panel-ocr/98ceae0c-a98c-561e-89d2-1d5a63456c1b/scratchpad/ft'
sys.path.insert(0,f'{FT}/pkg')
from aot_arch import AOTGenerator
from synth import composite
import torchvision
torch.set_num_threads(4)
def load(p):
    g=AOTGenerator();sd=torch.load(p,map_location='cpu');g.load_state_dict(sd['model'] if 'model' in sd else sd);return g.eval()
A=load(f'{FT}/pkg/inpainting.ckpt');F=load(f'{FT}/result/G_8000.ckpt')
lama=ort.InferenceSession('/root/.cache/panel-ocr/models/lama-manga.onnx',providers=['CPUExecutionProvider'])
vgg=torchvision.models.vgg19(weights=torchvision.models.VGG19_Weights.IMAGENET1K_V1).features[:30].eval()
MEAN=torch.tensor([0.485,0.456,0.406]).view(1,3,1,1);STD=torch.tensor([0.229,0.224,0.225]).view(1,3,1,1)
LAY={3,8,17,26,29}
def feats(x):
    x=((x+1)/2-MEAN)/STD;o=[]
    for i,l in enumerate(vgg):
        x=l(x)
        if i in LAY:o.append(x)
    return o
def run_aot(g,img,m):
    x=torch.from_numpy((img.astype(np.float32)/127.5-1).transpose(2,0,1).copy())[None];mm=torch.from_numpy((m>0).astype(np.float32))[None,None]
    with torch.no_grad():o=g(x*(1-mm),mm)[0].permute(1,2,0).numpy()
    return np.clip(o*127.5+127.5,0,255).astype(np.uint8)
def run_lama(img,m):
    x=(img.astype(np.float32)/255).transpose(2,0,1)[None];mm=(m>0).astype(np.float32)[None,None]
    o=lama.run(None,{'image':x,'mask':mm})[0][0].transpose(1,2,0)
    return np.clip(o*255,0,255).astype(np.uint8)
def run_telea(img,m):
    return cv2.cvtColor(cv2.inpaint(cv2.cvtColor(img,cv2.COLOR_RGB2BGR),(m>0).astype(np.uint8)*255,3,cv2.INPAINT_TELEA),cv2.COLOR_BGR2RGB)
ARMS={'L':run_lama,'A':lambda i,m:run_aot(A,i,m),'F':lambda i,m:run_aot(F,i,m),'T':run_telea}
def vggl1(a,b):
    ta=torch.from_numpy(a.astype(np.float32)/127.5-1).permute(2,0,1)[None];tb=torch.from_numpy(b.astype(np.float32)/127.5-1).permute(2,0,1)[None]
    with torch.no_grad():return float(sum(torch.nn.functional.l1_loss(u,v) for u,v in zip(feats(ta),feats(tb))))
vals=sorted(glob.glob(f'{FT}/pkg/val/*.png'));print(len(vals),flush=True)
out=[];strips={};t0=time.time()
for ti,f in enumerate(vals):
    b=os.path.basename(f)[:-4];parts=b.split('_');ch='_'.join(parts[:2]);y,x=int(parts[2]),int(parts[3])
    if ch not in strips:
        strips.clear();strips[ch]=np.array(Image.open(f'{FT}/raw/dataset/{ch}/base.png').convert('RGB'))
    S=strips[ch];H,W=S.shape[:2]
    wx=min(max(0,x+128-256),max(0,W-512));wy=min(max(0,y+128-256),max(0,H-512));win=S[wy:wy+512,wx:wx+512].copy()
    if win.shape[:2]!=(512,512):continue
    tx,ty=x-wx,y-wy;tile=win[ty:ty+256,tx:tx+256].copy()
    for s in range(5):
        seed=20_000_000+10*ti+s;wt,mk=composite(tile,seed=seed)
        w2=win.copy();w2[ty:ty+256,tx:tx+256]=wt;m2=np.zeros((512,512),np.uint8);m2[ty:ty+256,tx:tx+256]=mk
        hole=m2>0;n=int(hole.sum())
        if n==0:continue
        rec={'tile':ti,'name':b,'seed':seed,'mask_px':n}
        for a,fn in ARMS.items():
            r=fn(w2,m2);comp=w2.copy();comp[hole]=r[hole]
            d=np.abs(comp[hole].astype(np.float32)-win[hole].astype(np.float32))
            mse=float(((comp[hole].astype(np.float32)-win[hole].astype(np.float32))**2).mean())
            rec[a]={'l1':float(d.mean()),'psnr':float(10*np.log10(255**2/max(mse,1e-9))),'vgg':vggl1(comp[ty:ty+256,tx:tx+256],win[ty:ty+256,tx:tx+256])}
        out.append(rec)
    print(ti,len(out),f'{time.time()-t0:.0f}s',flush=True)
    json.dump(out,open(f'{FT}/obj/cases.json','w'))
print('done',flush=True)
