#!/bin/bash
# copies my checkout's collector into the measuring tree with the timing line, and builds: sync.sh base|new [hist]
set -e
R=/srv/t3/.t3/worktrees/Projects/t3-71a02c3c-629a455a5cc8ccb4/mc-hyper; W=~/.cache/gcwork; T=$W/$1
if [ $1 != base ]; then for f in $(git -C $R diff --name-only HEAD -- 'blood-*'); do cp $R/$f $T/$f; done; else git -C $T checkout -q -- blood-jvm; fi
python3 - $T/blood-jvm/gc.blood "$2" <<'PY'
import sys
p,h=sys.argv[1],sys.argv[2]; s=open(p).read()
mark='    // What there was, less what goes: a live' if 'mark_reachable(state' in s else '    for i in 0u64..state.jni.weak.len()'
hist='''    let hist = Vec.filled<u64>(64u64, 0u64)
    let fieldn: u64 = 0u64
    for id in 1u64..count + 1u64 {
        if !m.has(id.to_u32()) { continue }
        let k: u64 = match state.heap.kinds.view_of()[id - 1u64] { .Instance { idx } => { fieldn += state.heap.instances.view_of()[idx.to_u64()].count.to_u64()
 0u64 }
.RefArray { idx } => { hist[20u64] += state.heap.ref_arrays.view_of()[idx.to_u64()].len()
1u64 }
.StringObj { .. } => 2u64
.ByteArray { .. } => 3u64
.IntArray { .. } => 4u64
.BoxedInt { .. } => 5u64
.ClassObj { .. } => 6u64
.Free => 7u64
_ => 8u64 }
        hist[k] += 1u64
    }
    let text = "HIST inst ${hist[0u64]} fields $fieldn refarr ${hist[1u64]} elems ${hist[20u64]} str ${hist[2u64]} valrefs ${state.heap.string_value_refs.len()} bytes ${hist[3u64]} ints ${hist[4u64]} box ${hist[5u64]} cls ${hist[6u64]} free ${hist[7u64]} other ${hist[8u64]}"
    let _h = dbg(text)
''' if h else ''
s=s.replace(mark,'    let marked_ns = std.perf.now_ns() - started\n'+hist+'    let swept_from = std.perf.now_ns()\n'+mark,1)
s=s.replace('    let pause = std.perf.now_ns() - started\n','    let pause = std.perf.now_ns() - started\n    let line = "GCT mark ${marked_ns / 1000u64} sweep ${(std.perf.now_ns() - swept_from) / 1000u64} live $live ids $count freed ${state.heap.gc.freed_objects}"\n    let _l = dbg(line)\n',1)
open(p,'w').write(s)
PY
cd $T && blood pkg fetch >/dev/null 2>&1; cd blood-server/app && blood build mchyper_blood.main --dev --opt 1 -o $W/$1.bin 2>&1 | tail -15
ls -la $W/$1.bin
