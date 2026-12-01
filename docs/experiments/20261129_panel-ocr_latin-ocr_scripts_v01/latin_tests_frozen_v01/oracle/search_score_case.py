# Search that found the two bit patterns of the f64-mean-cast test (lo2 the_box_score_is_the_f64_mean_cast_to_f32_compared_below_0_6).
# Pinned: Python 3.13.18, numpy 2.5.5. Run: python -I search_score_case.py; it prints the first case of each kind.
import numpy as np
F32=np.float32; T=F32(0.6)
def stats(v):
    s64=np.float32(v.astype(np.float64).mean()); s32=v.mean()
    seq=np.cumsum(v,dtype=np.float32)[-1]/F32(len(v))
    exact=v.astype(np.float64).mean()
    return s64,s32,F32(seq),exact
found={}
for bw in range(8,41):
  for bh in range(4,13):
    n=bw*bh
    for a_ulps in range(-3,4):
      a=np.nextafter(T, F32(1)) if a_ulps>0 else T
      a=T
      for _ in range(abs(a_ulps)): a=np.nextafter(a, F32(1) if a_ulps>0 else F32(0))
      for kb in (1,2,3):
        for b_off in range(1,400):
          b=F32(a - F32(b_off)*F32(1e-7)) 
          v=np.full(n,a,np.float32); v[-kb:]=b
          s64,s32,seq,ex=stats(v)
          keepA = not (s64<T); keepP= not (s32<T); keepS= not(seq<T); keep64=not(ex<0.6); keepU = not (ex < float(T))
          tag=None
          if keepA and s64==T and not keepP and not keepS and not keep64 and not keepU: tag="A"
          if (not keepA) and keepP and keepS: tag="B"
          if tag and tag not in found:
              found[tag]=(bw,bh,float(a),a_ulps,kb,b_off,float(b),float(s64),float(s32),float(seq),ex)
              print(tag,found[tag])
      if len(found)==2: break
    if len(found)==2: break
  if len(found)==2: break
