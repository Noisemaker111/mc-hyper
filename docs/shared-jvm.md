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
   host keeps longer (a JNI global ref) needs `vm.pin` / `vm.unpin` (`gc.blood`). The server runs with `HostLibs.None`. `Unsafe` off-heap addresses are
   real memory (`native_mem.blood`), so a host's native libraries read the bytes Java wrote. A host starts a program
   with `launch_pack` (`launch.blood`), the same path `run-pack` takes.
2. Done: `blood-jvm` reads a JDK's `lib/modules` (`jimage.blood`), so `--jmods <JDK 25 home>` works.
   Next: `vfs.blood` and `vfs_boundary.blood` (jar paths and resources).
3. `blood-client-runtime/package.blood` depends on `jvm` by path and keeps only the LWJGL, off-heap
   memory and `c/` files. Its `jdk_boundary*.blood`, `runtime_vm.blood`, `classfile.blood` and
   `jar_zip.blood` are deleted.

Open: the path dependency crosses two repos, so worktrees and the `door` runner need the sibling
checkout at the same relative place. Settle that before step 3.

## Clients on blood-jvm today

A directory holding the client as `server.jar` plus `libraries/`:

```sh
blood-jvm run-pack --pack <dir> --entry net/minecraft/client/main/Main --jmods <JDK jmods or home> --no-weave \
  -- --version x --accessToken 0 --assetsDir . --gameDir . --username x
```

| client | JDK | classes | bytecode ops | stops at |
|---|---|---:|---:|---|
| 1.21.1 | 21 | 3747 | 4.08 G (471 s, 3.7 GB RSS, host at load ~20) | `AtomicReference.setPlain`, in DataFixerUpper's type rewrite |
| 26.3 | 25 | 134 | 32.9 k | `Class.getResource` (log4j start-up) |

No frame is drawn: LWJGL natives are not wired into blood-jvm yet (step 1).
