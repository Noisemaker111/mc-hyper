import struct,subprocess,collections,bisect,sys
import os
f=os.environ.get('PROF','/dev/shm/prof'); D=16
raw=open(f,'rb').read(); w=struct.unpack('<%dQ'%(len(raw)//8),raw[:len(raw)//8*8])
maps=[]
for l in open(f+'.maps'):
    p=l.split(); lo,hi=[int(x,16) for x in p[0].split('-')]; maps.append((lo,hi,int(p[2],16),p[5] if len(p)>5 else ''))
def syms(path,dyn):
    o=subprocess.run(['nm','-n','-C']+(['-D'] if dyn else [])+[path],capture_output=True,text=True).stdout
    r=[]
    for l in o.split('\n'):
        p=l.split(' ',2)
        if len(p)==3 and p[0] and p[1] in 'tTwWiI': r.append((int(p[0],16),p[2]))
    return r
cache={}
def find(a):
    for lo,hi,off,p in maps:
        if lo<=a<hi:
            if not p.startswith('/'): return '[jit]'
            if p not in cache:
                base=min(m[0]-m[2] for m in maps if m[3]==p)
                cache[p]=(base,syms(p,'libc' in p or 'libz' in p))
            b,s=cache[p]; i=bisect.bisect_right([x[0] for x in s],a-b)-1 if len(s)<5000 else bisect.bisect_right(s,(a-b,'~'))-1
            return p.split('/')[-1]+':'+(s[i][1] if i>=0 else '?')+('+%x'%(a-b-s[i][0]) if 'libc' in p else '')
    return '?'
c=collections.Counter(); par=collections.Counter()
n=len(w)//D
for i in range(n):
    s=w[i*D:(i+1)*D]; t=find(s[0])
    if 'libc.so' in t:
        fn=t.split('+')[0]; c[fn]+=1
        par[fn+' <- '+' <- '.join(find(x).split(':')[-1].split('$')[1][:40] if '$' in find(x) else find(x)[:30] for x in s[1:4] if x)]+=1
print(n)
for k,v in c.most_common(25): print(v,k)
print()
for k,v in par.most_common(45): print(v,k)
