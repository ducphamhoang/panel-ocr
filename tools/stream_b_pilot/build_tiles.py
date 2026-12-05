import json,glob,os,random,numpy as np
from PIL import Image
Image.MAX_IMAGE_PIXELS=None
random.seed(20261213)
T=256;MARG=16
chs=sorted(glob.glob('raw/dataset/*/'))
val_ch={'817945_145','844226_25','850666_3'}   # held-out titles/chapters for the loss monitor
stat={'train':0,'val':0};cand=0
for d in chs:
    name=os.path.basename(d[:-1]);split='val' if name in val_ch else 'train'
    info=json.load(open(d+'info.json'))
    cl=np.array(Image.open(d+'cleaned.png').convert('RGB'))
    ms=np.array(Image.open(d+'clean_mask.png'));ct=np.array(Image.open(d+'conf_text_seg.png'));cc=np.array(Image.open(d+'conf_text_ctd.png'));cb=np.array(Image.open(d+'conf_bubble_seg.png'))
    # cleaned.png == base outside clean_mask; we only keep tiles with no mask, so cleaned == original art
    tiles=[]
    for r in info['approved_regions']:
        for y in range(r['y0'],r['y1']-T+1,T):
            for x in range(r['x0'],r['x1']-T+1,T):
                y0,y1,x0,x1=max(0,y-MARG),y+T+MARG,max(0,x-MARG),min(cl.shape[1],x+T+MARG)
                if ms[y0:y1,x0:x1].any() or ct[y0:y1,x0:x1].max()>=32 or cc[y0:y1,x0:x1].max()>=32 or cb[y0:y1,x0:x1].max()>=64: continue
                t=cl[y:y+T,x:x+T]
                if t.shape[:2]!=(T,T): continue
                g=t.mean(2)
                if g.std()<18 or (np.abs(np.diff(g,axis=0))>12).mean()<0.04: continue   # busy art only
                tiles.append((y,x))
    cand+=len(tiles)
    cap=250 if split=='train' else 100
    random.shuffle(tiles)
    for k,(y,x) in enumerate(tiles[:cap]):
        Image.fromarray(cl[y:y+T,x:x+T]).save(f'pkg/{split}/{name}_{y}_{x}.png');stat[split]+=1
    print(name,split,len(tiles),flush=True)
print(stat,'candidates',cand)
