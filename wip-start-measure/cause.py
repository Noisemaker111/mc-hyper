# cause.py <cpu seconds before replay>: exclusive root causes of the start, innermost matching frame wins
exec(open('/srv/t3/.cache/pp-kit/libc.py').read().split('c=collections.Counter()')[0])
import re
n=len(w)//D
def short(x):
    x=x.split(':',1)[-1]; return x.split('$')[1] if '$' in x else x
memo={}
raw=find
def find(a):
    if a not in memo: memo[a]=raw(a)
    return memo[a]
limit=int(float(sys.argv[1])/.004); n=min(n,limit)
R=[('collector','gc_collect|trace_object|mark_'),('compiling methods','jit_compile|jit_recompile|jit_link|jit_register|jit_flow|jit_callable|jr_|jt_|take_code|mprotect'),
('kept start: read or write','start_wake|read_start|start_keep|start_settle|start_key|Pack_for'),
('class load, link, resolve','load_class|parse_class|define_class|ensure_class_loaded|try_ensure|load_through|link_|resolve_method|read_class_bytes|handle_for|run_class_init|supertype|initiated'),
('annotations and reflection','annotation|reflect|method_type|public_methods'),
('allocation and pools','pool_refill|new_instances|arena_put|exec_new|new_primitive|slab_|block_new'),
('JDK calls answered by name','intercept_jdk|host_group|try_callback|try_extended|try_phase3|run_route|run_leaf|route|host_invoke|_native'),
('profiler own cost','census|count_host_call'),
('thread switching','green_'),
('compiled code leaving to the VM','jit_step|jit_in_place|jit_call_in_place|jit_insn|jit_enter|jit_frames|jvm_jit_'),
('interpreter','exec_|resolve_invoke|invoke_'),
('server side in Blood','mc_proto|mc_world|refract|worldgen|anvil')]
C=collections.Counter(); inner=collections.defaultdict(collections.Counter)
for i in range(n):
    s=[x for x in w[i*D:(i+1)*D] if x]; N=[re.sub(r'_[0-9a-f]{20,}.*','',short(find(x))) for x in s]
    if find(s[0])=='[jit]': c='compiled Java itself'
    else:
        c=None
        for f in N:
            for name,pat in R:
                if re.search(pat,f): c=name; break
            if c: break
        if not c: c='no frames: '+N[0].split('+')[0].split('@')[0]
    C[c]+=1; inner[c][N[0]]+=1
print('start cpu %.1f s'%(n*.004))
for k,v in C.most_common(20): print(f'{v*4:6d} ms {v*100/n:4.1f}% {k:34s}', ', '.join(f'{a[:34]} {b*4}' for a,b in inner[k].most_common(5)))
