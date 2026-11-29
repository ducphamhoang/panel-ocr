import json, sys, glob, os
import numpy as np
from PIL import Image
import easyocr
O=sys.argv[1]; r=easyocr.Reader(['en'],gpu=False,verbose=False); out={}
for f in sorted(glob.glob(f"{O}/crops/*.png")):
    n=os.path.basename(f)[:-4]; img=np.array(Image.open(f).convert("RGB"))
    # upscale tiny crops so CRAFT sees enough pixels
    s=max(1.0, 400/max(img.shape[:2])); big=np.array(Image.fromarray(img).resize((int(img.shape[1]*s),int(img.shape[0]*s))))
    h,fr=r.detect(big); bx=[(a/s,c/s,b/s,d/s) for a,b,c,d in h[0]]
    for poly in fr[0]:
        xs=[q[0] for q in poly]; ys=[q[1] for q in poly]; bx.append((min(xs)/s,min(ys)/s,max(xs)/s,max(ys)/s))
    out[n]=[[float(v) for v in b] for b in bx]
json.dump(out,open(f"{O}/craft_crops.json","w")); print(len(out),"crops")
