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

1. `blood-jvm` gets one native hook: a host registers handlers for `(owner, name, descriptor)` and
   `System.load`, and can read fields, strings and arrays, call Java and throw.
2. `blood-jvm` takes `jimage.blood` and `jdk_home.blood` (JDK 25 has no `.jmod`; 26.3 needs this),
   then `vfs.blood` and `vfs_boundary.blood` (jar paths and resources).
3. `blood-client-runtime/package.blood` depends on `jvm` by path and keeps only the LWJGL, off-heap
   memory and `c/` files. Its `jdk_boundary*.blood`, `runtime_vm.blood`, `classfile.blood` and
   `jar_zip.blood` are deleted.

Open: the path dependency crosses two repos, so worktrees and the `door` runner need the sibling
checkout at the same relative place. Settle that before step 3.

`run-pack` with a relative `--pack` fails in `Mth.<clinit>` with `default directory must be absolute`.
