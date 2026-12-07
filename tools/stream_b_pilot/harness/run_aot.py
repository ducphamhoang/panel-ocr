import cv2,numpy as np,json,onnxruntime as ort,sys,os
SC='/tmp/claude-0/-home-user-panel-ocr/98ceae0c-a98c-561e-89d2-1d5a63456c1b/scratchpad'
s=ort.InferenceSession(f'{SC}/aot/aot.onnx',providers=['CPUExecutionProvider'])
base={'c2d':f'{SC}/c2d/run/A','c2f':f'{SC}/c2f/run/A','rt':f'{SC}/rt/run/B0'}
pool=json.load(open(f'{SC}/sb/pool.json'))
MARG=128
def aot(img,mask):
    h,w=img.shape[:2]; sc=min(1.0,1024/max(h,w))
    if sc<1: img=cv2.resize(img,None,fx=sc,fy=sc,interpolation=cv2.INTER_AREA); mask=cv2.resize(mask,(img.shape[1],img.shape[0]),interpolation=cv2.INTER_NEAREST)
    H,W=img.shape[:2]; ph,pw=(8-H%8)%8,(8-W%8)%8
    ip=cv2.copyMakeBorder(img,0,ph,0,pw,cv2.BORDER_REFLECT); mp=cv2.copyMakeBorder(mask,0,ph,0,pw,cv2.BORDER_CONSTANT,value=0)
    x=(ip[:,:,::-1].astype(np.float32)/127.5-1).transpose(2,0,1)[None]; m=(mp>0).astype(np.float32)[None,None]
    x=x*(1-m)
    out=s.run(None,{'image':x,'mask':m})[0][0].transpose(1,2,0)
    out=np.clip(out*127.5+127.5,0,255).astype(np.uint8)[:,:,::-1][:H,:W]
    if sc<1: out=cv2.resize(out,(w,h),interpolation=cv2.INTER_CUBIC)
    return out
if __name__=='__main__':
    ks=range(len(pool)) if len(sys.argv)<2 else [int(a) for a in sys.argv[1:]]
    for k in ks:
        p=pool[k]; n=p['page']; st=p['set']; x,y,w,h=p['box']
        o=cv2.imread(f'{SC}/{st}/pages/{n}.jpg'); b=cv2.imread(f'{base[st]}/{n}_clean.jpg'); H,W=o.shape[:2]
        x0,y0,x1,y1=max(0,x-MARG),max(0,y-MARG),min(W,x+w+MARG),min(H,y+h+MARG)
        oc,bc=o[y0:y1,x0:x1],b[y0:y1,x0:x1]
        d=(np.abs(oc.astype(int)-bc.astype(int)).sum(2)>12).astype(np.uint8)
        d[:max(0,y-y0-2),:]=0; d[y+h-y0+2:,:]=0; d[:,:max(0,x-x0-2)]=0; d[:,x+w-x0+2:]=0
        d=cv2.morphologyEx(d,cv2.MORPH_CLOSE,np.ones((7,7),np.uint8)); d=cv2.dilate(d,np.ones((5,5),np.uint8))
        r=aot(oc,d*255)
        res=oc.copy(); res[d>0]=r[d>0]
        full=o.copy(); full[y0:y1,x0:x1]=res
        cv2.imwrite(f'{SC}/aot/out/{k:03d}.png',full[y0:y1,x0:x1]); cv2.imwrite(f'{SC}/aot/out/{k:03d}_mask.png',d*255)
        print(k,'mask px',int(d.sum()),flush=True)
