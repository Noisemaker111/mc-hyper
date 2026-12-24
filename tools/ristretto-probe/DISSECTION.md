# One NeoForge startup run, dissected (2026-12-18, cloud box)

Run: unmodified NeoForge 21.1.268 `--initSettings` on the pure-Rust Ristretto fork
(v0.36.0 + `module.patch`), JDK 25 class libraries, `perf record` at ~1ms CPU
sampling + monotonic log timeline + scheduler counters (`trace.sh`), hard-capped
at 1500s by the *profiling wrapper* (`--seconds 1500`), not by any server limit.
Exit 124 (cap), **no `server.properties` generated** — startup never finished.
Raw artifacts: `/tmp/mch-init-slajeu0u` on the cloud box (`cpu.data`, `samples.tsv`,
`stages.jsonl`, `events.jsonl`); local copy of decoded tables in `.runs/ristretto-dissection/`.

Headline: **wall 1506.1s, CPU user 1767.9s + kernel 60.2s, peak RSS 2251 MB,
865,282 perf samples. The leader (main) thread was runnable-busy 99.4% of the
dominant stage and waited in the runqueue only 2,955 ms total.** This run is not
blocked on I/O, locks, or the scheduler. It is burning a core for 25 minutes on
runtime overhead per Java call.

## Where the wall time went (stage = span from log marker; labels name the starting event)

| stage | wall | % wall | CPU-s | leader CPU | samples | leader busy |
|---|---|---|---|---|---|---|
| vm-start | 5.7s | 0.4% | 6 | 5.6s | 2,516 | 98.5% |
| launcher | 111.7s | 7.4% | 117 | 108.9s | 53,533 | 97.5% |
| mod-launcher | 8.7s | 0.6% | 9 | 8.2s | 4,224 | 94.8% |
| mixin | 21.3s | 1.4% | 23 | 19.8s | 10,430 | 93.1% |
| discovery | 58.1s | 3.9% | 131 | 32.9s | 60,658 | 56.6% |
| forge-server | 38.1s | 2.5% | 76 | 36.6s | 35,242 | 96.0% |
| minecraft (after "Initializing MixinExtras", silent) | 1262.5s | 83.8% | 1466 | 1255.3s | 698,679 | 99.4% |

After 06:02:59 (`Initializing MixinExtras`) the log goes completely silent for
the remaining ~21 minutes while the leader thread stays saturated. Everything
after that marker is one undifferentiated CPU burn — vanilla bootstrap inside
`Main.main` (registries, block states, shapes) at interpreter speed.

## What the CPU was doing (865,282 samples; sample counts are statistical, not ms)

Overall families (regex on symbol names — fuzzy, see caveats): loader 23.8%,
other 19.3%, libc-memory 15.7%, dispatch 15.1%, jit-bridge 10.0%, unknown
(generated/native unattributed) 4.5%, heap 4.3%, interpreter 3.7%, compiler
2.2%, intrinsics 1.3%.

Top named symbols across all stages:

- `[unknown]` 38,785 (4.5%) — generated JIT code / unattributed.
- `__memmove_avx_unaligned_erms` 37,447 + `__memmove_avx_unaligned` 21,511 (6.8% combined).
- `FastStackSyncGuard::enter` 28,052 (3.2%) — #1 named Rust symbol in every stage after vm-start.
- `_int_malloc` 21,566 + `malloc` 19,421 + `_int_free`/`cfree` ~23k (7.4% combined allocator traffic).
- `jit_fast_invoke_slow` closure 20,661; `dispatch_method` 19,806; `GcObject::as_reference` 20,161; `guard_ffi` 12,439.

Per-10s-wall regime shift (`samples.tsv` buckets): 0–10s is Cranelift/regalloc
(JDK bootstrap JIT burst); 10–170s the compiler share collapses and
invoke_slow/memmove/malloc lock in; 170–390s sample rate triples (discovery
worker threads, up to ~2.7 cores); from ~400s to the cap it is one saturated
leader core at ~500 samples/10s, composition stable — a steady-state grind,
not a phase that ends.

## Why: the crossing tax + two rejected opcodes (execution-profile dump, survived in `run.log`)

Ristretto's own counters at cap-exit: **entries interp=7,609,273 compiled=40,824,070
intrinsic=69,613,422; jit_ok=13,781 jit_fail=0 jit_compile_ms=52,096.**

Rejections by opcode (methods, interpreted entries):

- `unsupported_instruction(0xba)` = invokedynamic: **1,650 methods, 5,282,934 entries (69% of ALL interpreted entries)**.
- `unsupported_instruction(0xc2)` = monitorenter: 226 methods, 1,324,333 entries.
- `synchronized_method`: 165 methods, 483,390 entries.
- `native_method`: 260 methods, 0 entries.

JIT compile is a non-issue (52s total, 0 failures, 0.8% of minecraft-stage
samples). The top interpreted method is `StateHolder.getValue` (582,786
entries, rejected for 0xba), followed by `Shapes` voxel-shape lambdas — vanilla
bootstrap work that HotSpot would JIT after warmup but this runtime interprets
forever, re-crossing the JIT↔runtime boundary on every call into them.

Each crossing pays `FastStackSyncGuard::enter` (`ristretto_vm/src/fast_jit/exceptions.rs:68`):
walk the whole JIT shadow-frame chain, allocate two fresh `Vec`s (`raw_frames`,
`extra_frames`), `expand_inline_frames` allocates more, clone an `Arc<Class>` +
`Arc<Method>` per frame, then `sync_fast_shadow_frames` takes the stack lock
and pushes a mirrored frame per JIT frame (`thread.rs:624`); `Drop`/unsync
reverses it under the lock again. Cost per crossing is O(call depth) allocations
plus O(depth) lock+push work — paid on every `jit_fast_invoke_slow`, every
intrinsic/native slow call (69.6M intrinsic entries!), every GC-safe slow path.
This is the mechanism behind the memmove/malloc/dispatch leaders in every stage.

## Assumption ledger (speed skill §4)

- **Law:** leader busy 99.4%, runqueue wait ~3s total → not waiting-bound; CPU
  work must simply be done less or cheaper. JIT compile totalled 52s and never
  failed → compiler throughput is not the gap.
- **Law:** 69% of interpreted entries come from invokedynamic-rejected methods;
  HotSpot compiles them. Interpretation here is a *choice* (FastCompiler opcode
  coverage), not a limit of the problem.
- **Choice:** mirroring the full shadow stack on every crossing, with heap
  allocation and per-frame `Arc` clones. Nothing in the Java/JVMS contract
  requires eager full-chain sync — exact PCs are only observable on exception,
  stack trace, GC root scan, or safepoint.
- **Choice:** re-crossing per call into rejected/native/intrinsic methods
  instead of inlining a direct-to-runtime stub with a cheap fixed-size frame
  record. 118M total method entries in 1506s ≈ 78k entries/s — the crossings,
  not the Java work, dominate.
- **Unknown (honest):** `[unknown]` 4.5% + `other` 19.3% of samples hide
  generated code and mis-categorized symbols (e.g. `GcObject::as_reference`
  files under "loader"). Category percentages are indicative, never exclusive
  costs. The last 25s call-chain sample (`late.data`, 2,285 stacks) showed
  ~60% of stacks containing the invoke_slow + stack-sync path — overlapping
  attribution, not additive.

## Fix order this dissection implies (for swarm attack)

1. **Make crossing cheap:** allocation-free FastStackSyncGuard (fixed-capacity
   inline buffer, raw pointer + retain count instead of Arc clone per frame,
   one lock acquisition for push and one for pop). Multiplies across all
   118M entries and every stage.
2. **Lower invokedynamic (0xba) in FastCompiler** via the existing slow-path
   trampoline (bootstrap/link once, then direct call): unlocks 1,650 methods /
   5.28M entries incl. `StateHolder.getValue` and the Shapes lambdas.
3. **Lower monitorenter/monitorexit (0xc2/0xc3) + synchronized_method** with a
   thin-lock fast path falling back to the existing slow path: 391 methods /
   1.8M entries.
4. **Attack allocator/memmove churn** in dispatch (`is_assignable_from` chains,
   Vec drop glue seen in stage tops) once 1–3 land and re-profile — measure,
   don't guess (Gate 0 rule).
5. Re-run the identical capped trace; success = `minecraft` stage wall and
   10s-bucket invoke_slow share both collapse, ideally `server.properties`
   appears inside the cap.

Floor note: stock HotSpot boots this same folder to settings in seconds
(re-measure apples-to-apples with the identical harness); the gap to close is
the 83.8% silent minecraft stage, not the 5.7s vm-start.

## Appendix: 5-critic swarm synthesis (2026-12-18, all citations verified on the cloud box)

Five read-only Ember critics attacked the fix order above. Lead verified every
load-bearing `file:line` against `/tmp/mch-probe/upstream` on the cloud box (Beat 1),
then attacked the critics' own math (Beat 2). Surviving conclusions:

1. **"Crossing tax dominates" is plausible, not proven (C4+C5).** Guard self-time
   is 3.2%; the minecraft-stage crossing self-sum (enter+invoke_slow+dispatch+
   guard_ffi) is 9.0%. Inclusive 25s call-chain sample (2,285 stacks, exact
   recount): `jit_fast_invoke_slow` in 60.0% of stacks, `FastStackSyncGuard`
   in only 10.3%, both in 7.5%, interpreter body in 2.2%. Entry-share ceilings
   are not time ceilings — but C5's ≤1.04× for invokedynamic is *also* flawed
   for tiny methods (`StateHolder.getValue` body ≈ a few bytecodes; per-entry
   overhead is the cost). Resolution: measure, don't argue (falsifier below).
2. **Guard fix must stay eager (C1).** Slow paths execute Java that reads
   `thread.stack` (`StackWalker`, `@CallerSensitive`, class init via
   `initialize_class`); there is no lazy observer hook. Safe form: eager sync
   with stack buffers (no Vec growth), one lock per push/pop. Also two latent
   bugs to fix regardless: entry-frame PC is mutated by sync and never
   restored (`exceptions.rs` Drop only unsyncs), and unsync blind-pops by
   count. `take_frame` allocates on pool miss — pool-hit rate gates the win.
3. **Invokedynamic: guarded direct extraction or nothing (C2).** A per-call
   slow trampoline keeps ~1 crossing/entry (583k for `StateHolder.getValue`
   alone). The interpreter re-reads `CallSite.getTarget()` and extracts
   `form`/`member` on *every* execution (`invokedynamic.rs:943-1008`). Real
   fix: resolve once, extract ultimate `MemberName` for `ConstantCallSite`
   only (lambda/string-concat), compile like a normal invoke, publish
   `DIRECT_FAST` with an `expected_target_ptr` guard (`fast/abi.rs:327-341`
   `CallIc` currently has no target-identity field — mutable call sites must
   stay slow). Bootstrap must run on first execution, not compile time
   (`resolve_call_site` keys on the executing frame's PC).
4. **Monitors: policy first, thin-lock later (C3).** Rejection is a flag
   (`ristretto_jit/src/lib.rs:258-266`); CFG already handles the operand
   stack. Lowering `monitorenter/exit` to the existing slow helper reuses the
   `explicit_monitors` ledger exactly. `synchronized_method` rejection is
   redundant — the monitor is already acquired pre-dispatch
   (`thread/execution.rs:107-186`) — lift it under a `MonitorGuard`. A header
   thin-lock would collide with identity-hash bits (`ristretto_gc/src/header.rs:73-82,301-324`)
   and split from the registry monitor used by `wait/notify`; only if the
   helper path profiles hot.
5. **Intrinsic dispatch is the unmeasured elephant (C5).** 69.6M intrinsic
   entries (59% of all entries) traverse async `dispatch_method`
   (`thread/execution.rs:391`: `as_values` + scoped access + monitor await +
   future per call). Inclusive share unknown. Synchronous intrinsic fast-path
   may outrank everything above.

**Falsifier (run before production compiler surgery):** A/B the eager
allocation-light guard (stack walk buffer, exact-capacity Vecs, PC
save/restore) on the identical 300s-capped trace vs this run's baseline
(marker times + execution-profile entries). <10% progress → guard-first
order falsified; pivot to intrinsic-dispatch fast-path measurement.
≥10% → keep guard win, then C2/C3 in that order.

### Falsifier result (2026-12-18): guard-first FALSIFIED (~0%)

Patched binary (stack-buffer walk in `FastStackSyncGuard::enter`, exact-capacity
extras Vec, entry-PC save/restore in `thread.rs` — full fork diff saved as
`fork-full.patch`; sealed-class check SEALED_OK) ran the identical trace at a
300s cap (`/tmp/mch-init-9rwtfkji` on the cloud box). Stage-marker offsets vs the
1506s baseline: launcher-end 115.5s vs 117.4s, mixin-end 146.2s vs 147.3s,
minecraft-start 245.0s vs 243.6s — all within ±1.6% noise. **Verdict: the
guard's allocations were never the tax; fix order #1 is demoted.** Keep the
patch anyway: PC save/restore is a correctness fix (Drop previously left the
entry frame's PC mutated), and the stack buffer is free.

Next measured levers, in order: (a) lift the `synchronized_method` rejection
(monitor already acquired pre-dispatch; 416k interp entries @300s) and lower
`monitorenter/exit` (0xc2: 943k interp entries @300s) to the existing slow
helper — one A/B each; (b) synchronous intrinsic fast-path in
`dispatch_method` (69.6M intrinsic entries full-run); (c) invokedynamic
guarded direct extraction (C2) for `ConstantCallSite`.

### Lever (a1) result: synchronized lift = entries fixed, wall worse (reverted)

Lifted the rejection for root compiles only (`rejection_in_root` +
`can_compile_root`; inline planning and FastDirect publication still exclude
synchronized targets, verified necessary: `jit_fast_invoke_slow` would
otherwise publish DIRECT_FAST and bypass `acquire_sync_monitor`).
300s A/B vs guard-only baseline: synchronized interp entries 416,236 → 3,322
(−99.2%), but minecraft-start marker 245.0s → 254.5s (+3.9%), total entries
28.31M → 26.78M per 306s (−5.4%), jit_compile_ms 44.6s → 48.1s. Verdict:
**no wall win — reverted.** Entering compiled code through dispatch costs
more than interpreting these mostly-tiny methods in-loop; entry counts are
again shown not to be time. (Box load ~1.9 during A/Bs; deltas beyond the
±1.6% noise band and consistently signed, so the no-win verdict stands.)
Remaining levers: (b) synchronous intrinsic fast-path in `dispatch_method`;
(c) invokedynamic guarded direct extraction (C2); monitorenter lowering only
if a helper-path profile justifies it.

### Lever (c-interpreter) result: indy extraction cache = no win (reverted)

Interpreter-side validated extraction cache (`call_site_cache.rs` targets map;
identity re-checked via `ptr_eq` against the call site's current `target`
field per call, so `MutableCallSite.setTarget` stays correct; skips the
`getTarget()` dispatch + descriptor re-parse + form/member lookups).
300s A/B vs guard-only baseline: minecraft-start 245.0s → 278.8s (+13.8%),
launcher-end 115.5s → 136.0s, total entries 28.31M → 24.14M. **No win —
reverted** (patch preserved in `fork-full.patch` git history via the saved
diff). Caveat applying to all three A/Bs above: the cloud box is shared
(load 1.35–1.85, 9 users) and each lever got a single run, so ±5–15% deltas
cannot be fully separated from load noise; what *can* be said is none of the
three showed the ≥10% win its hypothesis required. Future A/Bs need
interleaved runs or a quiet host before worth/revert decisions at this scale.

### Scoreboard (all measured on the identical capped NeoForge trace)

| lever | marker delta (minecraft-start) | verdict |
|---|---|---|
| allocation-light stack guard (kept: PC-restore correctness fix) | 243.6s → 245.0s (~0%) | falsified as speed lever |
| synchronized-method root compile | → 254.5s (+3.9%) | no win, reverted |
| interpreter indy extraction cache | → 278.8s (+13.8% ± noise) | no win, reverted |

The 83.8% silent-stage burn survives all three. The remaining structural
lever is C2's guarded direct extraction in the *compiler* (resolve once,
publish `DIRECT_FAST` with `expected_target_ptr` guard for
`ConstantCallSite`, mutable sites stay slow) — it removes both the crossing
and the interpreter indy machinery per call, unlike the interpreter cache
which still paid `call_method_handle_target` (LambdaForm dispatch) per call.
That is a multi-hour compiler feature with bootstrap-timing and
signature-layout traps (C2); it should be built as its own scoped track with
a quiet-host interleaved A/B, not rushed between falsifiers.
