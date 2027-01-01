# `blood-jvm`

A Java virtual machine for Minecraft's mods and plugins: it loads class files and jars, interprets and compiles their bytecode, and runs it on the JDK's own class library. It needs the files of an installed JDK, but starts no Java process.

Who uses it:

- **The Blood server, for plugins.** `plugins/` in a server folder runs on it through the Bukkit host (`blood-server/mc-proto/plugin_vm.blood`, `blood-server/bukkit-host`).
- **The Blood server, for mods. Paused.** `mods/` runs on it as described in [door-two](../door-two/README.md). Work on mods and modpacks is on hold, and nothing here is a claim that a pack works today.
- **The command line** in `blood-jvm-cli`, mostly for tests and for running a pack's own server.

The Blood client does not use it.

## Blood and C

The VM is written in Blood, but it is not free of C. The package links the C files beside it, and since `blood-server/mc-proto` and `blood-server/app` depend on it, every build of the server links them too, with or without plugins and mods:

| Platform | C that is linked |
| --- | --- |
| Linux | `aot_bridge.c`, `jit_bridge.c`, `posix_bridge.c`, `process_bridge.c`, `zlib_bridge.c`, `green_bridge.c`, `net_bridge.c`, `sampler.c`, and the system's zlib |
| macOS | The same without `sampler.c` |
| Windows | `aot_bridge.c`, `jit_bridge.c`, `zlib_bridge.c`, `windows_files.c`, `windows_native.c`, `windows_green.c`, `windows_net.c`, and zlib compiled from `third_party/zlib` |

They hold what Blood cannot do itself: memory for machine code, stack switching, signals, `dlopen`, and the operating system's files, sockets and processes. Region files and archives go through zlib because HotSpot does, so they come out byte for byte. `package.blood` is the list that counts.

## Where things are

Every file says at its top what it does. The main groups:

| Files | Job |
| --- | --- |
| `classfile`, `jar`, `jar_zip`, `jimage`, `classpath_cache` | Reading class files, jars inside jars, and a JDK's `.jmod` files or `lib/modules`. The index of a class path is kept in `~/.cache/mc-hyper/jar-index` |
| `interp*`, `frames`, `frame`, `dispatch`, `exceptions` | The interpreter. A plain bytecode call stays in the opcode loop; natives and calls made by the VM recurse on the native stack |
| `class_loading`, `classloaders`, `class_identity`, `module_boot` | Classes, their loaders and the boot module layer. A class is its name plus the loader that defined it |
| `linkage`, `lambda_sites` | The VM's half of `java.lang.invoke`; the rest is the JDK's bytecode. String concatenation and record methods are run by the VM |
| `jit*` | The compiler for x86-64 ([below](#compiled-code)) |
| `heap*`, `field_pages`, `arrays`, `gc` | Objects and the collector ([docs/object-layout.md](../docs/object-layout.md)) |
| `green` | Java threads |
| `natives_*`, `posix_*`, `windows_natives`, `zlib_natives`, `jdk_reflect`, `annotations`, `generics` | The JDK's native methods, and reflection |
| `leaf`, `array_leaf`, `copy_leaf`, `unsafe_leaf`, `type_sites`, `intrinsics`, `crypto_intrinsics`, `cipher_code`, `curve_math` | JDK methods that have bytecode but are answered by the VM, as HotSpot's intrinsics are. A case that must throw runs the bytecode instead |
| `jni`, `jni_bridge`, `native_host` | Native libraries that Java code brings, and natives an embedding program provides |
| `pack*`, `launch`, `native_image`, `saved_start` | Finding, starting and keeping a pack or a server's start |
| `pack_world`, `pack_shapes`, `shape_join`, `mod_changes`, `mod_scan`, `mixin_index`, `module_graph`, `jar_files`, `jar_moves`, `class_moves`, `class_look`, `host_bodies`, `game_names` | Named pieces of Minecraft, NeoForge, Mixin and Paper code that Blood answers in place of their bytecode. Each checks that the code it stands in for is the one it was written from |
| `aot`, `aot_host` | Loads the libraries that [`blood-mod-aot`](../blood-mod-aot/README.md) makes |

## Build and test

From the repository root:

```sh
blood test jvm
blood build jvm_cli.main --release --opt 1 -o /tmp/blood-jvm          # --opt 1 keeps the build short
sh blood-jvm/conformance/run.sh /tmp/blood-jvm <JDK 21 home>
```

`conformance/run.sh` runs the Java programs in `conformance/` on HotSpot and here and prints `match` or what differs. Every method is compiled on its first call there (`BLOOD_JVM_JIT_AFTER=1`; the variable sets the threshold for any run), and `Gc` and `Natives` run again with the collector forced. Run it after any change to the heap, natives, threads or the compiler: no workflow does. Two more need files you have to bring: `conformance/mod-scan.sh` (a NeoForge server folder) and `conformance/vanilla-group.sh` (Mojang's 1.21.1 `server.jar`).

To find where the VM spends its own time, build with `--symbols`, run with `BLOOD_JVM_PROFILE=<file>` on Linux, and read the file with `bun tools/jvm-profile.ts <binary> <file>`. `kill -3` prints every Java thread's stack; on Windows `BLOOD_JVM_DUMP_EVERY=<seconds>` does.

## Running a pack

```sh
blood-jvm run-pack --pack <server folder> --jmods <JDK>/jmods
```

This runs the folder's own Java server and stops at the first thing it cannot run (`PACK_BLOCKER`, with the Java stack). A Minecraft server also reports `PACK_BLOCKER` when it never listened on its port, lost a thread to an exception or wrote a crash report. Files are real: the server reads and writes its folder, so run a copy of anything you want to keep.

| Option | Meaning |
| --- | --- |
| `--jmods DIR` | A JDK's `jmods` folder, or a JDK home that only ships `lib/modules`. Minecraft gets the Java release it asks for |
| `--entry pkg/Main`, `-- ARGS` | Another main class; arguments for it |
| `--install` | Weave and compile a Fabric pack, and stop |
| `--no-weave` | Do not weave mods with `blood-mixin` first |
| `--aot-cache DIR` | Where woven classes and images are kept (default `.aot-cache`) |
| `--max-steps N`, `--gc-stress N` | A ceiling on bytecode steps; collect at every Nth safepoint |
| `--trace-exceptions`, `--trace-loads`, `--profile-ops` | What they say |

- **Fabric** packs are woven once with [`blood-mixin`](../blood-mixin/README.md), and every method of the result is compiled and kept as an image, keyed by the jars, the running binary and what the mods' mixin plugins answered. The loader methods that would start Sponge Mixin are answered from the image.
- **NeoForge** packs are not woven ahead: NeoForge's loader defines the classes and the pack's own Sponge Mixin changes them at every start.

The other commands are `scan`, `run`, `run-jar`, `run-woven`, `mod-run` and `mc-proof`; each prints its usage when called without arguments.

## What differs from HotSpot

Known from the code. [docs/jvm-gaps.md](../docs/jvm-gaps.md) and [docs/jvm-gaps-windows.md](../docs/jvm-gaps-windows.md) are generated lists of the JDK's natives that have no body here.

- **Threads are green threads on one OS thread.** They switch where Java blocks or yields, and at a loop checkpoint once a thread's slice is over. Sockets, selectors and pipes let other threads run. A blocking file read, or a native library's call, stops them all, so a library that waits for events itself (Netty's own transports) is refused, and its Java falls back. Virtual threads run as ordinary ones.
- **Weak references are strong.** The collector clears no `Reference`, so nothing reaches a `ReferenceQueue` and no `Cleaner` or finalizer runs. Classes are never unloaded.
- **`aastore` does not check the element's type**, so it never throws `ArrayStoreException`. `System.arraycopy` does.
- **`setAccessible` refuses nothing.**
- **Stack traces have no line numbers.**
- **Text is kept as UTF-8**, so half of a surrogate pair alone in a string becomes U+FFFD.
- **There is no flight recorder** (`jdk.jfr` is left out of the boot layer).
- **Native libraries** that Java code brings run on x86-64 Linux only. There is no tool interface (JVMTI).
- **Java code is compiled on x86-64 only.** Elsewhere everything is interpreted.
- **There are no Unix domain sockets**; the JDK uses loopback instead. Starting a process works on Linux only, and so does watching a folder for changes.

No file of a Blood package may carry the Unix executable bit: Windows cannot keep it, so the package's hash would never match there.

## Embedding it

A program provides the service `HostLibs` (`native_host.blood`) to answer natives the VM does not have. The server provides none (`HostLibs.None`). A host never calls back into the VM. It returns a `HostStep` that asks for a Java call, and the VM makes the call and hands the result to `resume`. A native that is about to block returns `HostStep.Sleep`, so only its own Java thread waits.

While host code runs, its arguments, what it allocates and what Java returned to it are kept alive, as are the `args` and `saved` words of a step. An id that a host keeps longer needs `vm.pin(id)`, and `vm.unpin(id)` when it is done. `vm.new_instance` returns a pinned object. `boot_jdk` starts the JDK for a program that embeds the VM; `launch_pack` starts a whole pack.

## Garbage collection

`gc.blood` is a mark-sweep collector that moves nothing: an object's id never changes, and freed ids and places are used again. It collects at a safepoint (a method entry, a call, a long loop) once enough was allocated since the last time: never under 256 MiB, above that in proportion to what is alive. The heap's limit is the pack's own `-Xmx`, else a quarter of what the container or the machine has. Roots are the live parts of the operand stacks and locals, statics, class mirrors, threads, monitors, and what the host holds. No collection happens while code from `blood-mod-aot` is on the stack.

## Compiled code

A method is compiled after 64 calls, or sooner when one frame of it loops for long.

- **Two compilers share one frame layout.** The register compiler (`jit_types`, `jit_regs`, `jit_regs_ops`, `jit_heap_ops`) infers the type of every stack slot and local as the verifier does, keeps values in registers, and writes each one still needed back to the interpreter's slots, with its tag, before any call or exit. Methods it cannot type go to the baseline (`jit_compile`, `jit_access`), one template for each instruction. Either way the collector sees every value.
- **Small hot callees are compiled into their callers** (`jit_inline`), up to three deep, behind a check of the receiver's class. Where inlined code would leave, it first becomes a frame of its own.
- **Leaving is cheap when it can be.** An allocation, a literal, a type check or a call the VM answers itself is done on the compiled frame's slots, and the code goes on at the next instruction (`jit_in_place`). Compiled frames become interpreted ones only when something is thrown that the frame does not catch, the budget is spent or the native stack is nearly full.
- **`new` takes a blank object from a pool** its site keeps and the VM refills. Short primitive arrays come from shelves that all sites share. What waits in them is a root for the collector.

### Calls between compiled methods

One compiled method calls another with `call` and `ret`, on a stack of its own that holds return addresses only. Values stay in registers and in the interpreter's arenas (`jit_native.blood`).

- The first six `int`, `long` and reference arguments travel in `r8 r9 r10 r11 r13 rbp`, the first fourteen floating ones in `xmm2` to `xmm15`, and the rest in the callee's local slots. The result comes back in `rax` or `xmm0`.
- No register survives a call. The caller stores what it still needs, with its tags, and loads only that again.
- No frame record is written. The no-op after each `call` holds the distance to a block that names the site, and `jit_frames` works the records out from the return addresses, only when the VM runs Java code over the frames or takes them apart.
- A site that cannot call (not linked, budget spent, no room, a null receiver) goes to a stub that follows the same convention and lands on the site's way out. That puts the arguments in their slots and leaves at the call.
- Compiled calls go at most 256 deep. The interpreter makes the next one, and compiled code starts again above it.
- Nothing another thread could read moves: code, call blocks and the object directory stay in place.
