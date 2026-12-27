import sys,os,subprocess,struct,re,collections
W=os.path.expanduser('~/.cache/gcwork'); n=sys.argv[1]; top=int(sys.argv[2]) if len(sys.argv)>2 else 40
b=f'{W}/{n}.bin'; d=f'{W}/srv-{n}'; pf=f'{W}/{n}.prof'
env=dict(os.environ,JAVA_HOME='/usr/lib/jvm/java-21-openjdk-amd64',XDG_CACHE_HOME=f'{W}/xdg-{n}',BLOOD_JVM_PROFILE=pf)
o=subprocess.run([b,'--pack',d,'--host','127.0.0.1','--port','0','--replay',W+'/empty.trace','--replay-out',W+'/answers','--replay-save'],cwd=d,env=env,capture_output=True,text=True)
print(*re.findall('GCT.*',o.stdout+o.stderr),sep='\n')
raw=open(pf,'rb').read(); w=struct.unpack(f'<{len(raw)//8}Q',raw)
maps=[l.split() for l in open(pf+'.maps')]; mine=[m for m in maps if m[-1]==b]
base=min(int(m[0].split('-')[0],16)-int(m[2],16) for m in mine)
rip=collections.Counter(w[i]-base for i in range(0,len(w),16)); 
sym=sorted((int(a,16),c) for a,t,c in (l.split(None,2) for l in subprocess.run(['nm',b],capture_output=True,text=True).stdout.splitlines() if len(l.split(None,2))==3) if t in 'tTwW')
import bisect; at=[s[0] for s in sym]; f=collections.Counter()
for a,c in rip.items():
    i=bisect.bisect(at,a)-1; f[sym[i][1].strip() if 0<=i<len(sym) and a<at[-1]+100000 else '?']+=c
print('samples',len(w)//16)
for k,c in f.most_common(400):
    if re.search('mark|trace|gc_coll|Marking|release_pay|payload_b|give_pl',k): print(c,k)
hot=[k for k,_ in f.most_common(400) if 'mark_reach' in k or 'trace_ob' in k][:1]+[k for k,_ in f.most_common(400) if 'gc_collect' in k]
for hh in hot:
    i=[s[1].strip() for s in sym].index(hh); lo,hi=sym[i][0],sym[i+1][0]
    dis=subprocess.run(['objdump','-d','--no-show-raw-insn','-M','intel',f'--start-address={lo}',f'--stop-address={hi}',b],capture_output=True,text=True).stdout.splitlines()
    for l in dis:
        m=re.match(r'\s*([0-9a-f]+):\s*(.*)',l)
        if m: print(f"{rip.get(int(m[1],16),0):5} {m[1]} {m[2][:90]}")
