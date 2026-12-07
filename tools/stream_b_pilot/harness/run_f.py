import cv2,numpy as np,json,sys,torch
sys.path.insert(0,'/tmp/claude-0/-home-user-panel-ocr/98ceae0c-a98c-561e-89d2-1d5a63456c1b/scratchpad/ft/pkg')
from aot_arch import AOTGenerator
SC='/tmp/claude-0/-home-user-panel-ocr/98ceae0c-a98c-561e-89d2-1d5a63456c1b/scratchpad'
torch.set_num_threads(4)
def load(p):
    g=AOTGenerator();sd=torch.load(p,map_location='cpu');g.load_state_dict(sd['model'] if 'model' in sd else sd);return g.eval()
base={'c2d':f'{SC}/c2d/run/A','c2f':f'{SC}/c2f/run/A','rt':f'{SC}/rt/run/B0'}
pool=json.load(open(f'{SC}/sb/pool.json'))
def infer(g,img,mask):
    h,w=img.shape[:2];sc=min(1.0,1024/max(h,w))
    if sc<1: img=cv2.resize(img,None,fx=sc,fy=sc,interpolation=cv2.INTER_AREA);mask=cv2.resize(mask,(img.shape[1],img.shape[0]),interpolation=cv2.INTER_NEAREST)
    H,W=img.shape[:2];ph,pw=(8-H%8)%8,(8-W%8)%8
    ip=cv2.copyMakeBorder(img,0,ph,0,pw,cv2.BORDER_REFLECT);mp=cv2.copyMakeBorder(mask,0,ph,0,pw,cv2.BORDER_CONSTANT,value=0)
    x=torch.from_numpy((ip[:,:,::-1].astype(np.float32)/127.5-1).transpose(2,0,1).copy())[None];m=torch.from_numpy((mp>0).astype(np.float32))[None,None]
    with torch.no_grad(): out=g(x*(1-m),m)[0].permute(1,2,0).numpy()
    out=np.clip(out*127.5+127.5,0,255).astype(np.uint8)[:,:,::-1][:H,:W]
    if sc<1: out=cv2.resize(out,(w,h),interpolation=cv2.INTER_CUBIC)
    return out
def region(k):
    p=pool[k];n=p['page'];st=p['set'];x,y,w,h=p['box']
    o=cv2.imread(f'{SC}/{st}/pages/{n}.jpg');H,W=o.shape[:2]
    x0,y0,x1,y1=max(0,x-128),max(0,y-128),min(W,x+w+128),min(H,y+h+128)
    d=cv2.imread(f'{SC}/aot/out/{k:03d}_mask.png',0)
    return o[y0:y1,x0:x1],(d>0).astype(np.uint8)*255
if __name__=='__main__':
    mode=sys.argv[1]
    if mode=='check':
        g=load(f'{SC}/ft/pkg/inpainting.ckpt');worst=0
        for k in (0,3,12,50,77):
            oc,d=region(k);r=infer(g,oc,d);res=oc.copy();res[d>0]=r[d>0]
            ref=cv2.imread(f'{SC}/aot/out/{k:03d}.png');diff=np.abs(res.astype(int)-ref.astype(int)).max();worst=max(worst,diff);print(k,'max abs diff vs onnx',diff)
        print('WORST',worst)
    else:
        g=load(f'{SC}/ft/result/G_8000.ckpt')
        for k in range(len(pool)):
            oc,d=region(k);r=infer(g,oc,d);res=oc.copy();res[d>0]=r[d>0]
            cv2.imwrite(f'{SC}/ft/result/out/{k:03d}.png',res)
        print('done')
