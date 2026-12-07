import cv2,numpy as np,json,random,itertools
SC='/tmp/claude-0/-home-user-panel-ocr/98ceae0c-a98c-561e-89d2-1d5a63456c1b/scratchpad'
random.seed(20261214)
pool=json.load(open(f'{SC}/sb/pool.json'));base={'c2d':f'{SC}/c2d/run/A','c2f':f'{SC}/c2f/run/A','rt':f'{SC}/rt/run/B0'}
perms=list(itertools.permutations(['B','A','F']));last=None;order={}
for k,p in enumerate(pool):
    s,n=p['set'],p['page'];x,y,w,h=p['box']
    o=cv2.imread(f'{SC}/{s}/pages/{n}.jpg');b=cv2.imread(f'{base[s]}/{n}_clean.jpg');H,W=o.shape[:2]
    wx0,wy0,wx1,wy1=max(0,x-128),max(0,y-128),min(W,x+w+128),min(H,y+h+128)
    def paste(path):
        a=o.copy();a[wy0:wy1,wx0:wx1]=cv2.imread(path);return a
    res={'B':b,'A':paste(f'{SC}/aot/out/{k:03d}.png'),'F':paste(f'{SC}/ft/result/out/{k:03d}.png')}
    perm=random.choice([q for q in perms if q!=last]);last=perm
    m=30;x0,y0,x1,y1=max(0,x-m),max(0,y-m),min(W,x+w+m),min(H,y+h+m)
    crops=[o[y0:y1,x0:x1]]+[res[q][y0:y1,x0:x1] for q in perm]
    sc=min(1.0,300/crops[0].shape[1]);crops=[cv2.resize(c,None,fx=sc,fy=sc,interpolation=cv2.INTER_AREA) for c in crops]
    crops=[cv2.copyMakeBorder(c,0,0,0,6,cv2.BORDER_CONSTANT,value=(255,0,255)) for c in crops]
    cv2.imwrite(f'{SC}/ft/result/items/item_{k:03d}.png',np.hstack(crops));order[k]=dict(set=s,page=n,order=list(perm))
json.dump(order,open(f'{SC}/ft/result/order.json','w'));print(len(order))
