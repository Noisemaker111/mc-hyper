# `blood-mod-aot`

**Paused.** Work on mods is on hold. The code is kept, and nothing here is a claim that a given mod works.

An ahead-of-time compiler from Java bytecode to machine code. It takes a mod's jar, translates each method it can into Blood source, builds that with `blood build` into a native program or shared library, and keeps the result in a cache keyed by content. Every method ends up as `AOT_LOWERED`, or as `FALLBACK_INTERP` with a reason; the latter are left to [`blood-jvm`](../blood-jvm/README.md)'s interpreter.

The compiler is written in Blood and uses [`blood-mixin`](../blood-mixin/README.md) for weaving. Its output is not all Blood: a shared library also gets a generated C file, `aot_host_bridge.c`, that calls back into the VM.

This is not the machine code a Fabric pack gets when it is installed for the Blood server. That comes from `blood-jvm`'s own compiler (`blood-jvm/native_image.blood`). The libraries made here are used by `blood-jvm`'s `--aot-cache` option on its single-jar commands and by the server's `--mods-dir` path (`blood-server/mc-proto/mod_loader.blood`).

| File | What it does |
| --- | --- |
| `classfile.blood` | Parses class files and jars inside jars (`META-INF/jars`, `META-INF/jarjar`) |
| `lower.blood`, `lower_ops.blood`, `lower_flow.blood` | Bytecode to typed blocks. Methods on plain numbers and arrays become plain native code; methods that touch objects go through a table of callbacks into the VM, including `try`/`catch` and `synchronized` |
| `emit.blood` | Blocks to Blood source, with loops and branches recovered where possible and a `match` over blocks otherwise. The source is split into files of 48 methods |
| `cache.blood` | The cache: `<cache-dir>/<key>/` with `manifest.json`, the source and the result |
| `units.blood` | Compiles a whole pack in units of bounded size, so memory follows the unit and not the pack |
| `main.blood`, `aot_tests.blood` | The command line, and the tests |

The key is a BLAKE3 hash of the jar, the ordered mixin jars, the refmap and loader versions, and `AOT_COMPILER_VERSION` in `cache.blood`. Raise that version whenever the output changes, here and in `blood-jvm/aot.blood`, which looks results up by the same key.

## Use

Run these from the repository root.

```sh
blood test mod_aot
blood build mod_aot.main --release -o mod-aot
./mod-aot inspect mod.jar                                    # what would be compiled, and why not
./mod-aot compile mod.jar --cache DIR [--emit exe|cdylib]
./mod-aot weave-and-aot --target-jar game.jar --mixin-jar a.jar [--mixin-jar b.jar...] --cache DIR [--emit cdylib|exe]
./mod-aot compile-pack MODS_DIR --cache DIR
./mod-aot run mod.jar pkg/Class method "(I)I" 42 --cache DIR
./mod-aot cache-list --cache DIR
```

`mod-aot` with no arguments prints every option.

Known gaps: `jsr` and `ret` are not compiled, and most static initializers are left to the interpreter.
