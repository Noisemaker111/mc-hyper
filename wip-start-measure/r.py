# r.py <label> <n> [ENV=V...]: start+replay in the used folder, waiting out CoreProtect's lock; wall, cpu, faults
import sys,os,subprocess,time,resource,re
import fcntl; lock=open('/srv/t3/.cache/pp-kit/lock','w'); fcntl.flock(lock,fcntl.LOCK_EX)
D='/dev/shm/pp-d'; K='/srv/t3/.cache/pp-kit'; B=os.environ['BIN']; env=dict(os.environ); env['XDG_CACHE_HOME']='/srv/t3/.cache/pp-x'; env['JAVA_HOME']='/usr/lib/jvm/java-21-openjdk-amd64'; lab=sys.argv[1]; n=int(sys.argv[2])
fresh='FRESH' in os.environ or 'COLD' in os.environ
for a in sys.argv[3:]: k,v=a.split('=',1); env[k]=v
for i in range(n):
    if 'COLD' in os.environ: subprocess.run(['rm','-rf','/srv/t3/.cache/pp-x/mc-hyper/starts'])
    if fresh: subprocess.run(['bash',K+'/fresh.sh',D],check=True)
    else: time.sleep(max(0,22-time.time()+(os.path.getmtime(K+'/stopped') if os.path.exists(K+'/stopped') else 0)))
    open("/tmp/r-t0-%s"%lab+"","w").write(str(time.monotonic_ns())); t=time.time(); p=subprocess.Popen(['taskset','-c','0-3',B,'--pack',D,'--host','127.0.0.1','--port','0','--replay',D+'/0.trace','--replay-out',D+'/0.answers','--replay-save'],stdout=open('/srv/t3/.cache/pp-kit/last.log','w'),stderr=subprocess.STDOUT,env=env)
    begin=None
    while p.poll() is None:
        time.sleep(0.02)
        if begin is None and 'the replay begins' in open('/srv/t3/.cache/pp-kit/last.log',errors='replace').read(): begin=time.time()-t
        if os.path.exists(f'/proc/{p.pid}/stat'):
            try:
                s=open(f'/proc/{p.pid}/stat').read().rsplit(')',1)[1].split(); cpu=(int(s[11])/100,int(s[12])/100); mf=int(s[7]); rss=[l for l in open(f'/proc/{p.pid}/status') if 'VmHWM' in l][0].split()[1]
            except Exception: pass
    open(K+'/stopped','w').close(); w=time.time()-t; print(mf,'faults',end=' '); ms=re.findall(r'replayed .* in (\d+) ms',open('/srv/t3/.cache/pp-kit/last.log',errors='replace').read())
    print(f'{lab}: start {begin or 0:.1f} s, all {w:.1f} s, cpu {cpu[0]:.1f}+{cpu[1]:.1f}, rss {int(rss)//1024} MB, replay {ms}',flush=True)
