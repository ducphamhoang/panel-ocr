import json,numpy as np
rng=np.random.default_rng(20261207)
C=json.load(open('cases.json'));print('cases',len(C),'tiles',len(set(c['tile'] for c in C)))
tiles=sorted(set(c['tile'] for c in C));by={t:[c for c in C if c['tile']==t] for t in tiles}
def tilemean(metric,arms,sub=None):
    # per-tile mean of (arm values) or paired diff (a-b)
    out=[]
    for t in tiles:
        cs=[c for c in by[t] if (sub is None or sub(c))]
        if not cs:continue
        if len(arms)==1:out.append(np.mean([c[arms[0]][metric] for c in cs]))
        else:out.append(np.mean([c[arms[0]][metric]-c[arms[1]][metric] for c in cs]))
    return np.array(out)
def ci(x,B=5000):
    m=[x[rng.integers(0,len(x),len(x))].mean() for _ in range(B)];return x.mean(),np.percentile(m,2.5),np.percentile(m,97.5)
for met in ('l1','psnr','vgg'):
    print(f'== {met} (per-arm mean over tiles)')
    for a in 'LAFT':print(' ',a,'%.3f'%tilemean(met,[a]).mean())
    for x,y in (('F','A'),('F','L'),('A','L')):
        m,lo,hi=ci(tilemean(met,[x,y]));print(f'  {x}-{y} paired mean {m:+.3f}  95% [{lo:+.3f},{hi:+.3f}]')
mp=np.array([c['mask_px'] for c in C]);q=np.percentile(mp,[33.3,66.6])
for name,sub in (('small',lambda c:c['mask_px']<=q[0]),('mid',lambda c:q[0]<c['mask_px']<=q[1]),('large',lambda c:c['mask_px']>q[1])):
    print('== coverage',name)
    for x,y in (('F','A'),('F','L')):
        m,lo,hi=ci(tilemean('l1',[x,y],sub));print(f'  l1 {x}-{y} {m:+.3f} [{lo:+.3f},{hi:+.3f}]')
print('cases F better than A (l1):',sum(c['F']['l1']<c['A']['l1'] for c in C),'of',len(C),'| F better than L:',sum(c['F']['l1']<c['L']['l1'] for c in C))
