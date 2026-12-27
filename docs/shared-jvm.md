# One Blood JVM for server and client

Decision: `blood-jvm/` is the one VM. `../mc-client-hyper/blood-client-runtime` moves onto it.
Its execution engine is not ported: measured head to head, it is not materially faster.

## Engine race (2026-12-24)

Same driver over unmodified 1.21.1 `client.jar` classes (`ImprovedNoise.noise` obfuscated `eof.a`,
`Mth.sin` `ayo.a`, plus their libraries), release builds, JDK 21, server at `dc47fff`, client at
`55d229adb2`, 8-thread host at load 18-23, three alternating runs. All runs printed HotSpot's result.

| 300,000 iterations, median | blood-jvm (`run-pack --no-weave`) | blood-client-runtime (`probe`) |
|---|---:|---:|
| execution | 9.75 s | 9.18 s |
| bytecode ops | 249.8 M | 248.6 M |
| user CPU | 6.69 s | 6.43 s |
| peak RSS | 110 MB | 392 MB |

The 30,000-iteration runs agree (1.13 s and 0.99 s). The client's `8.87x` was against its own earlier
version. This is one compute-bound workload; it says nothing about dispatch-heavy or allocation-heavy code.

```java
eof noise = new eof(new dyz(42L));
double sum = 0;
for (int i = 0; i < 300000; i++) { sum += noise.a(i * 0.05, i * 0.013, i * 0.07); sum += ayo.a(i * 0.1f); }
System.out.println("BENCH " + (long) (sum * 1000000)); // 319992101
```

## Order of work

1. Done: the native hook is the `HostLibs` service (`native_host.blood`). A host package provides it and gets
   every native method the VM does not implement plus `System.loadLibrary`; it reads the `Vm` directly and asks
   for Java calls by returning a `HostStep`. The collector treats a step's `args` and `saved` as roots; an id the
   host keeps longer (a JNI global ref) needs `vm.pin` / `vm.unpin` (`gc.blood`). A library the host has no natives for runs its own code (`jni_bridge.blood`). The server runs with `HostLibs.None`, so all of them do. `Unsafe` off-heap addresses are
   real memory (`native_mem.blood`), so a host's native libraries read the bytes Java wrote. A host starts a program
   with `launch_pack` (`launch.blood`), the same path `run-pack` takes.
2. Done: `blood-jvm` reads a JDK's `lib/modules` (`jimage.blood`), so `--jmods <JDK 25 home>` works.
   Next: `vfs.blood` and `vfs_boundary.blood` (jar paths and resources).
3. Done: `blood-client-runtime` depends on `jvm` through a locked Git dependency (`package.lock`), so worktrees
   and the `door` runner need no sibling checkout; `blood pkg update jvm` moves it to a newer VM. The client
   keeps only the LWJGL, off-heap memory and `c/` files.

## The client on blood-jvm

Run it with the client repository's `probe` command; its README carries the live table. Measured 2026-12-24
on an 8-thread host at load 15-25, before the fixes listed as not re-run:

| client | JDK | classes | bytecode ops | gets to |
|---|---|---:|---:|---|
| 1.21.1 | 21 | 14,957 | 9.65 G (1310 s) | window, resource reload, texture atlases; stopped at `Unsafe.copySwapMemory0` (added, not re-run) |
| 26.3 | 25 | 6,684 | 2.40 G (337 s) | `Bootstrap.bootStrap`; stopped on a null block shape (boxing identity fixed, not re-run) |
