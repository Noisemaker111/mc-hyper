# `blood-jvm` — Pure-Blood JVM `.jar`/`.class` Loader & Live Hybrid AOT + Bytecode Runtime

Standalone pure-Blood (`v0.0.19`) Java Classfile (JVMS §4) parser, recursive Jar-in-Jar Minecraft mod `.jar` loader, live hybrid AOT (`dlopen`/`dlsym` `libmod_native.so` + reentrant `VmHostCtx`/`ObjRef` fiber bridge) and JVM bytecode interpreter whose `invokedynamic`, method handles and var handles are the JDK's own `java.lang.invoke`, automatic JVMS §5.5 `<clinit>` initialization chains, `multianewarray`, core JDK shims, and a native Blood host bridge (`mc/World` + event hooks) — built for MC Hyper's zero-JVM mod execution architecture.

## Files

- `package.blood` / `package.lock` — standalone package (`jvm`) using Blood's `pkg/zip`, `pkg/toml`, and thin `aot_bridge.c` FFI (`libdl`)
- `classfile.blood` — full JVMS §4 parser (Java 1.1 through Java 25 / major 69): all 17 constant pool tags, Java Modified UTF-8 decoder, access flags, fields, methods, `Code` attributes, `BootstrapMethods`, `SourceFile`, `Signature`, and `RuntimeVisible`/`RuntimeInvisible` annotations
- `jar.blood` — recursive `.jar` container scanner & bundle loader on `pkg/zip`, unpacking nested Jar-in-Jar (`META-INF/jars/*.jar`, up to depth 8) and extracting Fabric (`fabric.mod.json`), NeoForge (`META-INF/neoforge.mods.toml`), Forge (`META-INF/mods.toml`), Paper/Bukkit (`plugin.yml`/`paper-plugin.yml`), and `META-INF/MANIFEST.MF`
- `aot_bridge.c` / `aot.blood` — **live hybrid AOT dynamic loader & `VmHostCtx` bridge**:
  - Hashes each loaded `.jar` (or composite modpack `target JAR + ordered Mixin JARs + refmap/loader version`) with BLAKE3 (`blood-mod-aot-v3.0` cache key), looks up `<cache-dir>/<mod-hash>/libmod_native.so` (or compiles it on demand via `blood-mod-aot --emit cdylib`), `dlopen`s the library (entering the Blood runtime thread cleanly), parses `manifest.json`, and binds every `AOT_LOWERED` method's `@export` symbol via `dlsym`.
  - Routes pure native methods through zero-overhead direct C-ABI dispatch (`jvm_aot_call_direct_reg6` / `slice`) and `VmHostCtx`-bridged methods through a 64-slot reentrant stackful fiber pool (zero-syscall x86-64 SysV asm context switch with `ucontext` fallback) supporting live `try/catch` (`CATCH_EXC` op 18), balanced monitors (`MONITOR_ENTER`/`MONITOR_EXIT` ops 19–20), and `HostExceptionObj` subclass hierarchy matching.
- Interpreter, one job per file: `interp.blood` (value types and the opcode loop), `interp_objects.blood` (`ldc`, arrays and type checks, kept out of the loop so every frame stays small), `interp_invoke.blood`, `interp_fields.blood` (`invokedynamic` and fields), `frames.blood` (a plain bytecode call or return switches frames inside the opcode loop, with no recursion; 16,384 of them raise `StackOverflowError`), `frame.blood` (calls from the VM, natives, intrinsics and `synchronized` methods still recurse, bounded by the thread's native stack at 10-15 KB a frame: `posix_bridge.c` raises the main thread's soft stack limit to 112 MiB), `dispatch.blood`, `linkage.blood` (the VM half of `java.lang.invoke`), `receiver_dispatch.blood` (host methods picked by receiver), `callbacks.blood` (natives that re-enter bytecode), `exceptions.blood`, `class_loading.blood`, `classloaders.blood`, `module_boot.blood`, `vm.blood`, `heap.blood` / `heap_data.blood`, `gc.blood` (the collector), `jdk_runtime.blood` (real JDK objects), `green.blood` (threads and monitors), `aot_host.blood` (O(1) AOT interception, `try/catch` + `synchronized` from `libmod_native.so`)
- Compiled methods (x86-64): `jit.blood` compiles a method once it is hot (64 calls, or one long run), links its sites and turns compiled frames back into Java frames; `jit_bridge.c` holds the code in write-then-execute memory. Two compilers share one contract, so their code calls each other: the register compiler (`jit_types.blood` infers the type of every stack slot and local at each instruction, as the verifier does; `jit_regs.blood` and `jit_regs_ops.blood` emit the code) keeps operand stack values (a register per depth and kind) and the most used single-type locals (one register each, weighed by loop depth) in six general and fourteen `xmm` registers, fuses compares into branches, and writes every register back to the interpreter's slots, with its tag, before any exit; methods it cannot type (`jsr`/`ret`, over 255 locals or 64 stack slots) go to the baseline (`jit_compile.blood`, `jit_calls.blood`, `jit_access.blood`, `jit_x86.blood`: one template per instruction on the interpreter's slots), whose templates the register compiler also runs, on slots, for calls, fields, statics, arrays and type checks. Either way the collector sees every value. `jit_inline.blood` compiles small hot callees (up to 48 bytecode bytes, no handlers, monitors or `invokedynamic`) into their callers, with their own calls inlined in turn up to three levels deep (a callee is taken only when every call in it can be, it allocates, stores into object arrays, loads string constants or throws nothing, and none of its virtual or interface sites has seen a second receiver class), behind a receiver-class check for virtual and interface calls and a check of room for the callee's frame; where inlined code would leave, it first becomes a frame of its own (a frame record and the callee's locals and stack in their slots), so the interpreter or the callee's own compiled code carries on in it. A method is compiled again (three times at most) when one of its calls links to a callee that has become inlinable since (callees, transitively, with every call resolved to one method), or when its inlined code has left through its callees' frames 256 times; frames take the newest code at their next entry. `run-pack` prints `PACK_JIT` (methods compiled, on registers, calls inlined, recompiled). It covers locals, arithmetic and conversions, branches and switches, numeric constants, fields, statics, arrays, returns, and calls into other compiled methods (static, special, and virtual or interface with four receiver classes cached per site and more in ways all sites share), and `checkcast`/`instanceof` of plain objects (eight classes cached per site), and `Math`'s `max`/`min` of integers and longs, `abs` and `sqrt` in place. A compiled call keeps its frame in a record, not on the machine stack, so code can leave from any depth. Allocation (`new` of an initialized class, `newarray`, `anewarray`), `aastore`, string and class constants, type checks a site has answered before and calls the host answers itself (`leaf.blood`) are run by the VM on compiled code's slots, which then goes on at the next instruction with its frames as they were (`jit_in_place.blood`); other host-answered calls, `invokedynamic` and anything that throws go back to the interpreter one instruction at a time. Other processors stay interpreted
- JDK natives: `natives_{lang,boxed,util,collections,buffers,reflect,nio,io,unsafe}.blood`, `posix_files.blood` (every `java.io` / `sun.nio` file native, on `posix_bridge.c`), `posix_nio.blood` (off-heap memory, mounts), `natives_net.blood` (every `java.net` / `sun.nio.ch` network native on real sockets, `net_bridge.c`: NIO channels, selectors, UDP, pipes, name lookup, interfaces, and `java.nio.file` watch services on inotify), `zlib_natives.blood` (`Deflater` on zlib, `zlib_bridge.c`; the system's on Unix, `third_party/zlib` on Windows), `windows_natives.blood` (the natives only the Windows JDK declares: `WindowsNativeDispatcher`, process, environment and seed calls, on `windows_native.c`), `jdk_reflect.blood`, `annotations.blood`, `natives_stack.blood` (`StackWalker`), `natives_process.blood` (`ProcessHandle`, `ProcessBuilder`, the environment, `Runtime` and the management beans, on `process_bridge.c`; Linux only); `shims.blood` holds the shared heap helpers; `record_methods.blood` (record `equals`/`hashCode`/`toString`). In a pack, `List.of`, `Set.of`, `Map.of`/`copyOf`/`entry`, `Arrays.asList` and `ConcurrentHashMap.newKeySet` run the JDK's own classes
- `pack_discover.blood` / `pack.blood` — server pack discovery and the lazy classpath index; `classpath_cache.blood` + `archive_identity.blood` persist it
- Class and resource entries are read from their JAR or JMOD by file range on demand; only a JAR nested inside another is held in memory.
- `leaf.blood` answers the most frequent JDK calls at the invoking instruction, bound to the call site after its first run, without copying names or matching them again.
- `java/lang/MmtTrace` calls (in `interp_invoke.blood`) — observations for `mmt diff-trace --runtime server --call Class.method --jar x.jar` (modding-accelerator), which names the first call where `blood-jvm` differs from HotSpot; one stderr line each
- `intrinsics.blood` — bodies HotSpot replaces with hand-written kernels: MD5/SHA-1/SHA-256/SHA-512 `implCompress0`, `ArraysSupport.vectorizedMismatch`, `Unsafe.getLongUnaligned`/`getIntUnaligned`
- `leaf.blood` — small JDK methods answered at the invoking instruction with no frame and, after a site's first execution, no name matching: `String` length, `charAt`, `hashCode`, `equals`, `compareTo`, `indexOf`, `startsWith`, `substring` and `getBytes`, `Objects.equals` (an override runs as an ordinary frame), identity `hashCode`/`equals`, `System.arraycopy` (bulk copy), `Thread.currentThread` and a few `Math`/`Integer` kernels. A body answers only calls that return normally; anything that must throw takes the ordinary path. Host strings cache their UTF-16 length, ASCII-ness and hash. `run-pack --profile-ops` lists the busiest host bodies (`PACK_PROFILE_TOP_HOST`; `host-leaf` counts sites bound, not calls)
- `unsafe_leaf.blood` — the same call-site path for the `Unsafe` reference reads, ordered writes and compare-and-set behind the JDK's concurrent classes, and for `Object.getClass`, `Class.isPrimitive`/`isArray`/`isInterface`, `Reference.refersTo0` and `VM.isBooted`. Primitive `Unsafe` gets and puts stay in `native_mem.blood`
- `array_leaf.blood` — the call-site path for `Arrays.equals` on `byte[]`, `char[]` and `int[]` (and `byte[]` ranges) and `ArraysSupport.mismatch` on `byte[]`
- `copy_leaf.blood` — the call-site path for array `clone`, `Arrays.copyOf` on `byte[]`, `boolean[]`, `char[]` and `Object[]`, `Objects.checkIndex`/`checkFromToIndex`/`checkFromIndexSize`, `HashMap.tableSizeFor`, `Class.getComponentType` and `Array.newInstance`. A null, negative length or bad range runs the JDK's own bytecode, which throws what HotSpot throws; the host stand-ins it replaced are deleted
- `type_sites.blood` — `checkcast`, `instanceof` and string/class `ldc` remember each site's answer (the last two receiver kinds), so a warm site compares no names. A `String`, boxed value or primitive array answers type tests from its real JDK supertypes
- `conformance/` — Java programs run both by `blood-jvm` and a real JDK 21; `sh conformance/run.sh <blood-jvm> <JDK home>` prints `conformance <name>: match` or the differing lines. `Handles.java` covers method and var handles and hidden classes, `Dispatch.java` also class nesting names. The programs run side by side; `Gc.java` also runs with the collector forced every 500 safepoints (`--gc-stress 500`; every safepoint over a JDK boot takes hours). Run it after any change to the heap, natives or frame entry
- `main.blood` — CLI, run by the `../blood-jvm-cli` program (`blood build jvm_cli.main`) (`run-pack`, `scan`, `run`, `run-jar`, `bench`, `mc-proof`, `mod-run`, with `--aot-cache DIR` enabling live hybrid AOT dispatch)
- `jvm_tests.blood` — 11 self-contained unit & integration tests (all JVMS §4/interpreter tests + `aot_runtime_cache_key_value_packing_and_fiber_pool` + `phase3_composite_cache_key_and_extended_jdk_shims`)

## Booting real server packs (`run-pack`)

`blood-jvm run-pack --pack <server dir> --jmods <JDK jmods> [--entry pkg/Main] [--no-weave] [--trace-exceptions] [--profile-ops] [--gc-stress N]` executes the pack's real classpath and stops at the first thing it cannot run (`PACK_BLOCKER`, with the Java stack). The default step ceiling is 100 billion (`--max-steps`).

`--jmods` also takes a JDK home that only ships `lib/modules` (JDK 25), and arguments after `--` go to the entry class's `main`. The `java.version` properties come from that JDK's `release` file.

How it executes:

- `ModuleLayer.boot()` is the JDK's own: the first read of `System.bootLayer` runs `ModuleBootstrap.boot()` with the pack's `-p` module path and `--add-modules/opens/exports/reads` (`module_boot.blood`).
- Method handles, var handles, lambdas and dynamic constants are the JDK's own `java.lang.invoke`: the VM answers `MethodHandleNatives`, calls up to it to link a site or constant, runs `invokeBasic` and `linkTo*` as ordinary frames, and defines its hidden classes (`linkage.blood`). String concatenation and record `equals`/`hashCode`/`toString` are still run by the VM. All of this needs a JDK: the single-jar commands start the installed one (`JAVA_HOME` or the standard Linux paths), and `blood-server`'s mod host starts its own with `boot_jdk`, as every embedder must. `checkcast` and `instanceof` check class instances and reference arrays; the VM's other host-held objects are not checked by `checkcast` yet.
- `Throwable` stack traces list the Java frames' classes, methods and source files; frames keep no `pc`, so line numbers are unknown.
- Simple, canonical, declaring and enclosing class names come from the class file's `InnerClasses` and `EnclosingMethod` attributes, never from `$` in the binary name.
- `Class.getGenericSuperclass`, `getGenericInterfaces` and `getTypeParameters` parse the class file's `Signature` with the JDK's own `sun.reflect.generics` (`generics.blood`). Generic field, method and constructor signatures are still erased.
- A plain `server.jar` boot sets `java.class.path` to it and every library, so resources and `ServiceLoader` providers in libraries are found; Fabric and Quilt launch jars are class-path entries, not modules, as under `java -jar`; `java.time.Clock` reads the host clock; `System.in`, `System.out` and `System.err` are the JDK's own streams on file descriptors 0, 1 and 2; the VM's stand-in modules answer `getClassLoader` with the application loader; `Class.getPackage` reads the manifest's main section plus that package's own section.
- Runtime annotations (JVMS §4.7.16-22: class, field, method, parameter, type and default) are parsed by the JDK's own `sun.reflect.annotation` classes (`annotations.blood`): the VM keeps the attribute bytes and answers `jdk.internal.reflect.ConstantPool`. `jdk.internal.reflect.ConstantPool` answers its size, class, member, string and number entries (lambda type resolvers such as TypeTools read these); `getTagAt` and the raw index reads are not served, and `getUTF8At` only for annotated classes. `Class`, `Field`, `Method` and `Constructor` are still VM objects, so each `java.lang.reflect` method the JDK calls on them has to be served by the VM. `getAnnotatedReceiverType`, `AnnotatedType` owner types and `Method.getParameters` metadata are not implemented. String literals, `String.intern` and reflective names share one weakly held pool (JLS §3.10.5).
- Two checks are not real yet: `setAccessible` never refuses (module access is not enforced), and the collector clears no `Reference`, so `ReferenceHandler` parks for good and `Cleaner` actions and `ReferenceQueue` entries never happen.
- `ServiceLoader` is the JDK's own: providers are created one at a time and their failures arrive as `ServiceConfigurationError`. `Class.forName` through a module layer or a custom loader runs that loader's `loadClass`. An application native nothing binds throws `UnsatisfiedLinkError` to a handler; a missing JDK native stops the run. `SecurityManager.getClassContext` returns the Java frames' classes, and `--trace-exceptions` keeps the last 40 exceptions.
- Java class loaders define classes: `ClassLoader.defineClass` (`defineClass1`, `defineClass2`) loads the class from the loader's own bytes, and every reference from that class resolves through `loader.loadClass` (`classloaders.blood`). `PACK_PROGRESS` counts them as `defined=`. A class is its name plus its defining loader (JVMS §5.3, `class_identity.blood`): the second class of a name gets the handle `name;<id>`, which mirrors, supertype links and member owners carry; each loader remembers what it resolved, and a signature that ties two loaders to different classes of one name throws `LinkageError`. Array classes and `MethodType` parameter mirrors are still keyed by name alone. `PACK_WOVEN` measures the pack's own transformers: `transformed` (defined bytes differ from the pack's copy), `generated` (no copy), `mixin_classes` (carry `MixinMerged` members) `mixin_handler_calls` (runs of merged injector methods) and `same_name` (classes whose name another class already had). `transformed` compares against the VM's classpath copy, which is the pre-woven one unless `--no-weave`. `defineClass2` takes a direct `ByteBuffer`. Hidden classes (`defineClass0`) get the name `name/0x<id>`, keep their class data and join the lookup class's nest when asked.
- `Class.getResource` returns a `jar:file:` or `jrt:/` URL that the JDK's own handlers read; for a class a Java loader defined (the vanilla bundler's), that loader answers.
- Files are real. A pack reads and writes its directory as `java -jar` started there would, so run a throwaway copy of any pack you want to keep unchanged.
- Host-held `String`s and boxed values run the real JDK bytecode for any method without a host body, including their `value`/`coder` fields. Index and case `String` host bodies apply only to ASCII.
- In a pack, `StringBuilder` and `StringBuffer` are the JDK's own classes; natives read their `value`/`coder`/`count`.
- Field references resolve from the class named in the constant pool (JVMS §5.4.3.2), so obfuscated subclasses that reuse a field name read the right slot.
- `intrinsics.blood` runs a few JDK methods natively with the bytecode's results: the digest block functions, `ArraysSupport.vectorizedMismatch`, unaligned `Unsafe` reads, `BigInteger.implMulAdd` and the `jdk.zipfs` loops over jar entry names.
- The application class loader is created before `main`, so modules and classes never answer the bootstrap loader for application code.
- A `<clinit>` that throws is caught by the instruction that triggered it (`ExceptionInInitializerError`, then `NoClassDefFoundError`). `System.load` and `loadLibrary` of anything but the JDK's own libraries throw `UnsatisfiedLinkError` (there is no JNI). `Unsafe` field offsets are not HotSpot's byte layout, so layout probes such as JOML's fall back to their safe path.
- Field and method sites cache their resolution per receiver class after first use. An `invokedynamic` site links once; a signature-polymorphic call caches its target per call site.
- Reference arrays keep their class (`arrays.blood`): `getClass`, `instanceof` and `checkcast` answer as HotSpot does. `aastore` does not yet raise `ArrayStoreException`.
- With a JDK on the class path, `ArrayList.sort` and `Arrays.sort` run its own TimSort.
- Mixin's `CallbackInfo`, `CallbackInfoReturnable` and generated `Args` subclasses, and Minecraft's `StreamCodec` and `ByteBufCodecs`, are the real classes from the pack's jars: they run their own bytecode.
- Loggers (SLF4J, Log4j, Mojang `LogUtils`), `UUID`, `BitSet` and the `Atomic*` classes are the real classes from the pack and JDK. `StackWalker` walks the thread's Java frames; frames keep no call-site `pc`, so their line numbers are unknown. There is no flight recorder: the boot module layer is that of a `jlink` image without `jdk.jfr` (module-path modules stay visible, and a pack's own `--limit-modules` is kept), so Minecraft takes its no-profiler path, and the `jdk.jfr` natives still throw `UnsatisfiedLinkError`. The server loads the JDK's own libraries only: any other `System.load` throws `UnsatisfiedLinkError`, so Netty uses its NIO transport. A missing class raises `NoClassDefFoundError`.
- Processes are real: `ProcessBuilder` spawns them, and a read of a child's output lets other Java threads run. `System.getenv` is the host's environment. Memory figures are approximations: "used" is the process's resident size, "committed" adds the room left before the next collection, and the limit is a quarter of the machine's memory.
- Java threads are green threads on one OS thread (`green.blood`): a thread that parks, waits, sleeps, yields, joins or meets a held monitor keeps its whole stack, which `green_bridge.c` copies aside and back. A host native that is about to block answers `HostStep.Sleep`, so only its own thread waits (the client does this for GLFW's frame-limiter wait). Monitors (including `synchronized` methods), `wait`/`notify`, unpark permits, interrupts, timed waits and class-initialization waits follow HotSpot. A thread that spins without any of those is made to give way at a loop checkpoint after 10 ms, in interpreted and compiled loops alike. Blocking file reads still block every thread (a started thread reading stdin parks for good). Sockets, selectors and pipes do not: their descriptors are non-blocking, `Net.poll` and `EPoll.wait` hand the VM to other threads, and the scheduler sleeps in `poll(2)` when all of them wait. When every non-daemon thread is blocked with nothing to wake it, the run fails as a deadlock.
- Not real yet: virtual threads run on platform threads; there is no `ThreadMXBean` thread dump, so keep `max-tick-time=-1` on a slow boot.
- Method lookup ends at the JDK's `java.lang.Object`. Packs use the JDK's `java.util.Collections`, `System.setOut`/`setErr`/`setIn` redirect, and a relative `--pack` path is resolved against the current directory.
- `--trace-exceptions` prints each exception's message and causes.
- Packs run the JDK's own `java.util.stream`, including over host-held lists and sets. `Class.getProtectionDomain` points at the archive that defined the class, and `Class.newInstance` runs its constructor.
- VM-raised exceptions (null, array bounds, divide by zero) are catchable in the frame that raised them, and become real JDK objects the first time Java asks for behavior a shim lacks.
- The archive index is cached under `~/.cache/mc-hyper/jar-index`, keyed by every archive's content and the `blood-jvm` binary; a second run of a pack reads it back (`PACK_INDEX ... status=CACHE_HIT`).
- Classes from pack JARs report a stable `Module` (named per JAR on module-path launches).
- `Objects` equality, hashing and string conversion call the Java overrides on real objects. `StringBuilder.append(Object)` and `StringBuffer.append(Object)` use the object's `toString()`, including when the JDK constructs a JAR URL. Invoking an instance method on null throws into the invoking method's Java exception table.
- `ClassLoader.findLoadedClass` queries classes already defined in the indexed application classpath for that loader; it does not start a load or expose those classes as already loaded by arbitrary custom loaders.
- Bootstrap class lookup honors the selected JDK's `ModuleLoaderMap` instead of treating every indexed class as visible to the bootstrap loader. Indexed service providers enter the actual JDK stream factory. DataFixerUpper `Codec` calls and constants resolve from the pack's own JAR.

This package is a library: the client (`mc-client-hyper`) depends on it too. No server pack boots yet: Forge 1.20.1 and ATM10 8.7 now define classes their own transformers changed, Forge as far as the server's own startup, and ATM10 cut to a few of its mods runs `net.minecraft.server.Main` and registers blocks. A long boot prints a `PACK_AT` line (steps, seconds, classes, current method) on stderr every 2 billion bytecode steps. `run-pack` prints where each pack currently stops. A Minecraft server pack reports `PACK_BLOCKER` even when `main` returns, if it never listened on its port, lost a thread to an uncaught exception or wrote a crash report; `PACK_SERVER_ERROR` lines carry the server's first error. Vanilla 1.21.1 on an existing world opens its port and reaches `Preparing level "world"` after about 10 minutes on a loaded host, but has not printed `Done`, and a status ping there got no answer in 90 s. `kill -3` prints every Java thread's stack; on Windows `BLOOD_JVM_DUMP_EVERY=<seconds>` prints it on a timer.

## Garbage collection

`gc.blood` is a non-moving mark-sweep collector: object ids never change, and freed ids and payload slots are reused. It collects at a safepoint (method entry, invoke, `invokedynamic`, long loops) once the bytes allocated since the last collection reach the size of the live heap, never less than 128 MiB. `run-pack` prints `PACK_GC` with collections, objects freed and live, and total and worst pause. `--gc-stress N` collects every `N`th safepoint.

Roots are the live part of the operand and locals arenas (values are tagged, so this is exact apart from stale slots), statics, class mirrors, pending threads, monitors, VM-held objects and host roots:

- While host code (a shim, a `HostLibs` native) runs, its arguments, everything it allocates and everything Java returns to it stay rooted until it returns. Before it calls Java, the elements of the collections it holds are rooted too.
- `HostStep` `args` and `saved` words are roots for the duration of the native.
- A host that keeps an id past one native (JNI `NewGlobalRef`) must call `vm.pin(id)`, and `vm.unpin(id)` to release it. `vm.new_instance` returns a pinned object.

Not collected yet: classes are never unloaded, `WeakReference`/`SoftReference`/`PhantomReference` referents are held strongly and nothing is enqueued, no finalizers or cleaners run, and no collection happens while AOT code is on the stack.

Run `sh conformance/vanilla-group.sh <blood-jvm> <JDK 21 home> <Mojang 1.21.1 server.jar>` to check all 48 inverses in the actual `OctahedralGroup` against HotSpot. The test reads the original bundled game and dependency JARs. See the [scoreboard](../scoreboard.md) for headless pack startup measurements.

## Verified Measurements (Linux build host, Xeon E3-1270 v6, Blood `v0.0.19 #5e13f0cd`, JDK `25.0.5.1`)

### 1. Live End-to-End Hybrid AOT + Interpreter Proof (`--aot-cache`, Zero JVM)

Real Java 25 (`javac 25`) mod JAR bundling unmodified MC 26.3 `Mth`/`ChunkPos`/`SectionPos`/`Vec3i` + `joml` `Vector3f`, where interpreted `onInitialize` / `hybridWorkload` (`try/catch` + `HashMap` + `LambdaMetafactory` + `StringConcatFactory`) call both `VmHostCtx` object-graph AOT methods (`BiomeProfile.<init>`/`score`/`describe`) and pure native MC 26.3 kernels inside `<cache>/<hash>/libmod_native.so` (passes under `BLOOD_RT_SCRUB=1`):

- **Bit-exact parity** vs HotSpot JDK 25 and pure `blood-jvm` interpreter:
  - `MOD_LOG`: `Biome[plains,h=64,score=1611]|payload=overworld:tick=1|loop=145179489|mc=-7814361855287050407`
  - `block(10,64,-5) = 1348`, `block_score(10) = 3960`, `hybridWorkload(5) = 3030101879981101376`
- **Phase 3 Live Native `try/catch` + `synchronized` + Extended JDK Shims Proof (`javac 25`, `11/11 = 100%` AOT, `BLOOD_RT_SCRUB=1`)**:
  - Executes multi-catch (`ArithmeticException` divide-by-zero, `IllegalArgumentException` with `getMessage()`, `IndexOutOfBoundsException` via `Objects.checkIndex`), nested `try/finally`, `synchronized` static/instance methods + `synchronized (lock)` blocks (normal & exceptional unwind), `Integer.reverseBytes`, `Long.reverseBytes`, `Float`/`Double` raw bits, overlapping `System.arraycopy`, `Arrays.fill`/`copyOf`/`hashCode`, `Math.clamp`/`floorDiv`/`floorMod`, fast `StringBuilder`, `HashMap`/`ArrayList` natively via `libmod_native.so` (`aot_calls=18`, `interp=1` for `<clinit>` only, `0.26 ms`) — **100% bit-for-bit identical to OpenJDK 25 HotSpot**.
- **Live real-mod `dlopen` native execution (`BLOOD_RT_SCRUB=1`, `ops=0` interpreted, 12/12 bit-exact)**:
  - `sodium-fabric-0.9.3+mc26.3.jar` (`8.2 MB`, **6,108 syms**): `ColorARGB.pack(255,10,20,30) = 520030740`, `ColorARGB.toABGR(520030740) = 504630015`, `ColorMixer.mix(520030740,16711935,128) = 268371337` (all 3 verified bit-exact vs HotSpot JDK 25), `LightDataAccess.packBL(13) = 13`.
  - `lithium-fabric-0.15.2+mc1.21.1.jar` (`2.6 MB`, **1,913 syms**): `VoxelShapeHelper.getIndex(3,4,5,1,2,3) = 35`, `MoveToBlockGoalDistances.getVanillaSortOrderInt(3,-2,4) = 197639`, `getRing(5,-7) = 7`, `ItemEntityLazyIterationConsumer.getTransferAmount(64,12,100) = 52`, `ChunkAwareBlockCollisionSweeper.expandMin(16) = 15`, `expandMax(15) = 16`.
  - `ferritecore-7.0.0-fabric.jar` (`477 KB`, **305 syms**): `FastMap.useArrayMapForSize(4) = 1`, `FastMap.useArrayMapForSize(32) = 0`.

| Hybrid Workload (Exact Same `.jar`, 5-run median) | `blood-jvm` Live Hybrid (Warm `.so`) | HotSpot JDK 25 | `blood-jvm` Pure Interp | Live Hybrid Speedup |
|---|---:|---:|---:|---|
| `mod-run` (`onInitialize` + hooks + `mc/World`, `BLOOD_RT_SCRUB=1`) | **0.48 ms exec** (`4.32 ms` total incl. 510 `dlsym`s) | — | 134.04 ms exec | **278×–304× faster** than pure interp |
| `hybridWorkload(5)` in-proc (`aot_calls=21`, `interp=1`, `cb=39`) | **4.08 ms** (best **3.52 ms**) | **4.39 ms** warm C2 / **21.31 ms** first-run | 2,143.76 ms | **1.08× faster than warm C2**, **5.22× faster than first-run**, **525× faster than pure interp** |
| `hybridWorkload(5)` cold process wall-clock | **12.38 ms** (best **10.53 ms**) | **1,074.78 ms** | 2,145 ms | **86.8× faster** than HotSpot JDK 25 |

### 2. Real Unmodified Minecraft 26.3 Server Classes (`blood-jvm mc-proof`, Zero JVM)

Loaded straight from `minecraft-extracted_server.jar` + nested `joml-1.10.9.jar` inside `minecraft-server.jar` (`BlockPos` deliberately loaded before `Vec3i`). Automatic `<clinit>` chain fired lazily with zero manual init calls:
`Vec3i -> Mth -> BlockPos -> ChunkPos -> SectionPos` (**989,630 ops**, **13 `invokedynamic`**, **1 `LambdaMetafactory` closure running 65,536 iterations of `Mth.lambda$static$0`**, **11.18 ms exec**, passes under `BLOOD_RT_SCRUB=1`):

| Real MC 26.3 Method | `blood-jvm` (Zero JVM) | HotSpot JDK 25 | Match |
|---|---|---|---|
| `BlockPos.asLong(123456, -64, -789012)` | `33935598525796288` | `33935598525796288` | Bit-for-bit |
| `BlockPos.getX/Y/Z(packed)` | `(123456, -64, -789012)` | `(123456, -64, -789012)` | Bit-for-bit |
| `new BlockPos(123456,-64,-789012).asLong()` | `33935598525796288` | `33935598525796288` | Bit-for-bit |
| `ChunkPos.pack(-37, 512)` | `2203318222811` | `2203318222811` | Bit-for-bit |
| `ChunkPos.getX / getZ / hash` | `-37 / 512 / 253556476` | `-37 / 512 / 253556476` | Bit-for-bit |
| `ChunkPos.containing(bp).pack()` | `-211802017227228` | `-211802017227228` | Bit-for-bit |
| `Mth.sin(1.0d)` / `Mth.cos(1.0d)` | `0.8414514` (`1062693212`) / `0.54033285` (`1057641281`) | `0.8414514` (`1062693212`) / `0.54033285` (`1057641281`) | Bit-for-bit |
| `Mth.log2(30_000_000)` | `24` | `24` | Bit-for-bit |
| `Mth.atan2(1.0, 2.0)` | `0.46364726346100127` | `0.4636472634610012` | 1 ULP (`5.5e-17`, `std.f64.asin` vs `StrictMath.asin`) |

### 3. Recursive Jar-in-Jar (`META-INF/jars/*.jar`) Scanning on Real Mod JARs

| Real Mod JAR | Nested JARs | Total Classes (Nested) | Nested Mods | `@Mixin` Classes | Time & Rate |
|---|---:|---:|---:|---:|---|
| `fabric-api-0.102.0+1.21.jar` | 48 | 1,377 (1,377) | 48 | 305 | **31.5 ms** (43,783 classes/s) |
| `fabric-api-0.106.1+1.21.2.jar` | 47 | 1,372 (1,372) | 47 | 303 | **29.4 ms** (46,720 classes/s) |
| `sodium-fabric-0.9.3+mc26.3.jar` (Java 25 / major 69) | 9 | 1,274 (478) | 9 | 222 | **27.8 ms** (45,820 classes/s) |
| 8-mod Fabric + NeoForge batch (above + `carryon`, `lithostitched`, `malilib`, `appleskin`, `betteradvancements`) | **104** | **4,548 (3,227)** | **104** | **862** | **97.9 ms** (**46,432 classes/s**, **128.9 MB/s**) |

### 4. End-to-End Live Woven Modpack Execution (`blood-jvm run-woven --aot-cache`, Zero JVM)

- **Multi-Mixin + Refmap + Woven Real MC 26.3 `Mth` (`BLOOD_RT_SCRUB=1`, zero SpongePowered JAR)**:
  - Executes `WorldBench.runAllChecks(1000) = 1761735767` (`14.93 ms` incl. real MC 26.3 `Mth.<clinit>` 65,536-entry `SIN` table) and `hotWovenLoop(5,000,000) = 1394905856` (**`19.55–21.03 ms`** in-proc vs warm HotSpot 25 C2 `20.27 ms`; **cold process `26.29 ms`** vs HotSpot 25 `1,057.72 ms` — **40.2× faster**), 100% bit-for-bit identical to OpenJDK 25 HotSpot under `java -Xverify:all`.
- **Real 3-Mod Pack (`ferritecore` + `lithium` + `waystones`) + Real MC 26.3 Composite `.so` (`3,331` syms, `BLOOD_RT_SCRUB=1`)**:
  - Executes `FastMap.useArrayMapForSize(4) = 1` (`0.92 ms`, `ops=0`), `VoxelShapeHelper.getIndex(3,4,5,1,2,3) = 35` (`0.94 ms`, `ops=0`), and `SectionPos.asLong(12,-3,45) = 52776606367741` (`2.13 ms`) natively from a single composite-key `libmod_native.so`.

### 5. Build, Check & Gate Numbers

- `blood check --all-errors`: `ok: check`
- `blood build jvm_cli.main --release -o blood-jvm`: **1.9 MiB**
- `blood lint classfile.blood jar.blood aot.blood interp.blood shims.blood main.blood jvm_tests.blood`: **0 findings**
- `BLOOD_RT_SCRUB=1 blood test --release`: **25/25 passed, 0 failed, 0 skipped, 0 refused**

## Commands

```sh
blood check --all-errors
blood lint classfile.blood jar.blood aot.blood interp.blood shims.blood main.blood jvm_tests.blood
BLOOD_RT_SCRUB=1 blood test --release
blood build jvm_cli.main --release -o blood-jvm
./blood-jvm scan path/to/mod.jar
./blood-jvm run-jar path/to/app.jar pkg/Class method "(I)Ljava/lang/String;" 7 [--aot-cache .aot-cache]
./blood-jvm run-woven --target-jar path/to/mc.jar --mixin-jar mod1.jar [--mixin-jar mod2.jar]... --aot-cache .aot-cache pkg/Class method "(I)I" 7
./blood-jvm mc-proof path/to/minecraft-extracted_server.jar path/to/minecraft-server.jar
./blood-jvm mod-run path/to/fabric-mod.jar [--aot-cache .aot-cache]
./blood-jvm bench path/to/jvm-bench.jar [--aot-cache .aot-cache]
```

## Windows

The VM builds and runs natively on Windows x86-64 with a Windows JDK 21 (`windows_files.c`, `windows_native.c`, `windows_net.c`, `windows_green.c`; `aot_bridge.c` and `zlib_bridge.c` carry their own Windows branches). Path syntax, `os.name` and the class path separator follow the JDK's `release` file. zlib is compiled in. `conformance/Files.java` (files, channels, mappings, locks, compression, adapters aside) matches HotSpot there.

`windows_net.c` answers the JDK's WEPoll selector natives over its own epoll emulation and takes Windows socket option numbers, so NIO and Netty clients connect; DNS configuration comes from `GetNetworkParams`.

`conformance/Net.java` runs through on Windows; its output differs from Java's only in interface names (`lo`, Java: `loopback_0`). A thread dump (`BLOOD_JVM_DUMP_EVERY`) starts with `MEM` lines: what the heap, class records, archive cache and thread stacks hold.

A thread inside a host library's callback is not preempted, so no other Java thread calls into the library while its call is suspended. `Class.getSigners` verifies a signed class-path JAR's entry with the JDK's own `JarFile` and returns its certificates.

`System.exit` ends the whole process with its status, whichever thread calls it, after the shutdown hooks. On Windows, `File.getCanonicalPath` of a file that does not exist yet succeeds as in Java, so log4j creates `logs/latest.log`.

Not on Windows yet: Unix domain sockets, subprocesses, AWT and file-watching. [docs/jvm-gaps-windows.md](../docs/jvm-gaps-windows.md) lists every Windows JDK native the client can reach that has no body (`bun tools/jvm-gaps.ts windows <JDK home> <game dir>`).

No file in a Blood package may carry the Unix executable bit: Windows cannot keep it, so the package's hash never matches there.
