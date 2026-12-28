import gzip,sys
f=sys.argv[1]
def rd(d):
    q=[l.strip() for l in gzip.open(d+f+'.asked.gz','rt') if l[0]=='Q']; a=[l.rstrip('\n') for l in gzip.open(d+f+'.said.gz','rt')]; return dict(zip(q,a)),len(q),len(a)
o,q0,a0=rd(sys.argv[2]); n,q1,a1=rd(sys.argv[3])
print(q0,a0,q1,a1,'gone',len(o.keys()-n.keys()),'new',len(n.keys()-o.keys()))
d=[k for k in o if k in n and o[k]!=n[k] and not('SaveData' in k and len(sys.argv)>4)]; print('changed',len(d))
for k in d[:20]: x=set(o[k].split(' '))^set(n[k].split(' ')); print(k[:120],str(sorted(x))[:300])
