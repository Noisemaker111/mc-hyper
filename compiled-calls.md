# blood-jvm compiled code: native calls with arguments in registers

What one operation of compiled code cost before and after, why calls were the piece to redesign, and how they work now.
The code is `blood-jvm/jit_native.blood` (calls, returns, ways out) and `jit_frames` in `blood-jvm/jit.blood` (its frames as the VM reads them).

## Measured first (2026-12-25, `28273af`)

The Blocks probe (`Blocks` init and one `rebuildCache`), profiled with the emitted code marked by operation. 53.9% of
54 CPU s was compiled Java code, 29.3 s:

| Share of compiled time | Operation | Times | Each |
|---:|---|---:|---:|
| 57% | calls that are not inlined, and their returns | 457 million | 36.8 ns |
| 22% | field access | 763 million | 8.6 ns |
| 7% | locals, arithmetic, branches | 4.07 billion | 0.56 ns |
| 3.5% | array access | 133 million | 8.4 ns |
| 2.5% | statics | 78 million | |
| 5% | `new`, type checks, inlining guards, leaving | | |

Within the 57%: finding the way and checking budget 15.0, returns 9.1, the frame record and copying arguments 7.8, the
callee loading its registers 7.6, reloading locals after 7.1, the result 3.8, spilling 3.7, room for the frame 3.3. 87%
of calls were not inlined (69 million were). Tagged 16-byte slots cost about 2 ns a call in stores, so 8-byte slots
alone would not have paid.

What a redesign could reach, estimated from that table: calls alone about 2x on compiled code; raw-pointer fields on
top about 2.8x. Compiled code being half the probe, the whole probe gains at most about 2.2x however fast compiled code
gets: no single redesign makes the run 3x faster.

## The design

- A compiled method calls another with `call` and `ret`, on a 256 KB stack of its own (the end of its context) that
  holds return addresses only. Values stay in registers and the interpreter's arenas.
- The first six integer, `long` and reference arguments travel in `r8 r9 r10 r11 r13 rbp`, the first fourteen floating
  ones in `xmm2`-`xmm15`, the rest in the callee's local slots; the result comes back in `rax` or `xmm0`. No register
  survives a call: the caller stores what it still needs (locals live after the call, and the stack under the
  arguments; `jt_liveness`) with their tags, and loads only that again. The caller moves the frame bases by constants.
- No frame record is written. The no-op after each `call` holds the distance to a block naming the site (caller, `pc`,
  frame sizes), and `jit_frames` works the records out from the return addresses, only when the VM runs Java code over
  the frames or takes them apart; most exits need none. A nested run or another green thread uses the same stack: the
  return addresses are written back from the records after it.
- A site that cannot call (not linked, budget spent, no room, null receiver) goes to a stub that follows the same
  convention and lands on the site's way out, which puts the arguments in their slots and leaves at the call.
- Nothing another thread reads moves: code, call blocks and the directory stay in place; the context, its stack
  and the arenas belong to one running thread.

## Measured after (same host, load 6-8, both builds run at once on the probe)

| | before | after | HotSpot |
|---|---:|---:|---:|
| static call, ns | 10.9 | 3.2 | 1.2 |
| virtual call, ns | 17.2 | 9.8 | 1.9 |
| interface call, ns | 12.5 | 4.6 | 1.5 |
| five-argument call, ns | 12.2 | 5.1 | 1.9 |
| field read, ns | 3.5 | 3.6 | 0.6 |
| array read, ns | 3.3 | 3.4 | 0.1 |
| compiled code in the probe, CPU s | 28.3 | 13.2 | |
| the whole probe, profiled, CPU s | 53.5 | 36.0 | |
| code compiled for the probe, MB | 48.8 | 22.4 | |

The operations are `bench/Operations.java` (`sh blood-jvm/bench/operations.sh`), the best of three rounds; the call
lines include the callee's own work (the virtual one reads two fields). Probe rounds are in
[scoreboard.md](../scoreboard.md).

## Limits, and what is next

- Methods the register compiler cannot type (`jsr`/`ret`, over 255 locals or 64 stack values) are entered from the
  interpreter only; a compiled caller leaves at a call to one.
- 256 compiled calls deep, the interpreter makes the next call and compiled code starts again above it.
- Fields and arrays still go through the directory on every access: the largest piece of compiled time now. Slices 4-6
  of [object-layout.md](object-layout.md) remove it. `aastore` still does not check the element's type.
