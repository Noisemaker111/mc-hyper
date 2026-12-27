# early.py <from s> <to s>: who runs in that slice of CPU time, by outermost frames of ours
import sys,re,collections
a,b=float(sys.argv[1]),float(sys.argv[2]); sys.argv=[sys.argv[0],'99']
exec(open('/srv/t3/.cache/pp-kit/libc.py').read().split('c=collections.Counter()')[0])
def short(x):
    x=x.split(':',1)[-1]; return re.sub(r'_[0-9a-f]{20,}.*','',x.split('$')[1] if '$' in x else x)
memo={}
def nm(x):
    if x not in memo: memo[x]=short(find(x))
    return memo[x]
C=collections.Counter(); I=collections.Counter()
for i in range(int(a/.004),min(int(b/.004),len(w)//D)):
    s=[nm(x) for x in w[i*D:(i+1)*D] if x]
    I[s[0]]+=4
    for f in set(s): C[f]+=4
print('inclusive',*[f'{v:5d} {k}' for k,v in C.most_common(45)],sep='\n'); print('self',*[f'{v:5d} {k}' for k,v in I.most_common(15)],sep='\n')
