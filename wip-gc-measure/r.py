#!/usr/bin/env python3
# r.py <used|cold> <runs> <name...>: starts each named server in turn on one folder, to the end of its start.
import sys,os,subprocess,time,re,shutil,resource
W=os.path.expanduser('~/.cache/gcwork'); root=lambda n: f'{W}/xdg-{n}'
mode,runs,names=sys.argv[1],int(sys.argv[2]),sys.argv[3:]
open(W+'/empty.trace','w').write('0 I 0 24 22 255 15 14 13 38 64 1 255 51 33 1 16 19 21\n3000 E end\n')
env=dict(os.environ,JAVA_HOME='/usr/lib/jvm/java-21-openjdk-amd64')
def fresh(d):
    shutil.rmtree(d,ignore_errors=True); subprocess.run(['bun',W+'/folder.ts',d],check=True)
def go(n,d,show):
    a=W+'/answers'; 
    if os.path.exists(a): os.remove(a)
    t=time.time(); p=subprocess.Popen([W+'/'+n+'.bin','--pack',d,'--host','127.0.0.1','--port','0','--replay',W+'/empty.trace','--replay-out',a,'--replay-save'],cwd=d,env=dict(env,XDG_CACHE_HOME=root(n)),stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True)
    out=p.stdout.read(); _,st,ru=os.wait4(p.pid,0); w=time.time()-t
    g=re.findall(r'GCT mark (\d+) sweep (\d+) live (\d+) ids (\d+)',out)
    if show: print(f"{mode} {n:6} wall {w:5.1f} cpu {ru.ru_utime+ru.ru_stime:5.1f} rss {ru.ru_maxrss//1024} mark {'+'.join(str(int(x[0])//1000) for x in g)} sweep {'+'.join(str(int(x[1])//1000) for x in g)} gc {sum(int(x[0])+int(x[1]) for x in g)//1000} ms live {'/'.join(x[2] for x in g)} ids {'/'.join(x[3] for x in g)} exit {st} answered {os.path.exists(a)}",flush=True)
    for l in re.findall(r'HIST.*',out): print('  ',l)
    if st or not os.path.exists(a): print(out[-1500:])
for n in names:
    if mode=='used':
        d=f'{W}/srv-{n}'; fresh(d); go(n,d,False); time.sleep(16)  # keeps the start and uses the folder
for i in range(runs):
    for n in (names if i%2==0 else names[::-1]):
        d=f'{W}/srv-{n}'
        if mode=='cold': shutil.rmtree(root(n)+'/mc-hyper/starts',ignore_errors=True); fresh(d)
        go(n,d,True)
        if mode=='used': time.sleep(6)
