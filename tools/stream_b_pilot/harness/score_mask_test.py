import json,statistics as st,math
order=json.load(open('order.json'))
D={'none':0,'minor':1,'major':2};T={'none':0,'faint':1,'readable':2}
R={}
for h in 'AB':
    gs=[json.load(open(f'g{h}_{i}.json')) for i in (1,2,3)]
    for g in gs:
        for e in g:
            k=str(e['item']);o=order[k]['order']
            for pos,arm in zip('ABC',o):
                R.setdefault(k,{}).setdefault(arm,[]).append((D[e[pos]['d']],T[e[pos]['t']]))
n=len(R);print('items',n)
S={}
for k,v in R.items():
    S[k]={a:(st.median([x[0] for x in l]),st.median([x[1] for x in l]),len(l)) for a,l in v.items()}
print('graders per item', set(len(l) for v in R.values() for l in v.values()))
for a in ('B','M1','M2'):
    maj=sum(1 for s in S.values() if s[a][0]>=2);minr=sum(1 for s in S.values() if s[a][0]==1)
    rd=sum(1 for s in S.values() if s[a][1]>=2);fa=sum(1 for s in S.values() if s[a][1]==1)
    print(a,'major',maj,'minor',minr,'readable',rd,'faint',fa)
for a in ('M1','M2'):
    b=sum(1 for s in S.values() if s[a][0]<s['B'][0]);w=sum(1 for s in S.values() if s[a][0]>s['B'][0])
    print(a,'damage better',b,'worse',w)
