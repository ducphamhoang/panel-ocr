import json,statistics as st
order=json.load(open('order.json'))
D={'none':0,'minor':1,'major':2};T={'none':0,'faint':1,'readable':2}
R={}
for h in 'AB':
    for i in (1,2,3):
        for e in json.load(open(f'k{h}_{i}.json')):
            k=str(e['item'])
            for pos,arm in zip('ABC',order[k]['order']):
                R.setdefault(k,{}).setdefault(arm,[]).append((D[e[pos]['d']],T[e[pos]['t']]))
print('items',len(R),set(len(l) for v in R.values() for l in v.values()))
S={k:{a:(st.median([x[0] for x in l]),st.median([x[1] for x in l])) for a,l in v.items()} for k,v in R.items()}
for a in 'BAF':
    print(a,'major',sum(s[a][0]>=2 for s in S.values()),'minor',sum(s[a][0]==1 for s in S.values()),'readable',sum(s[a][1]>=2 for s in S.values()),'faint',sum(s[a][1]==1 for s in S.values()))
for x,y in (('F','B'),('F','A'),('A','B')):
    print(x,'vs',y,'damage better',sum(s[x][0]<s[y][0] for s in S.values()),'worse',sum(s[x][0]>s[y][0] for s in S.values()),'| text better',sum(s[x][1]<s[y][1] for s in S.values()),'worse',sum(s[x][1]>s[y][1] for s in S.values()))
