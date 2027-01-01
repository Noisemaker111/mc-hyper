# `blood-mixin`

**Paused.** Work on mods is on hold. The code is kept, and nothing here is a claim that a given mod works.

A bytecode weaver in Blood. It reads Fabric, Quilt, NeoForge and Forge mod jars, applies their SpongePowered Mixins (with MixinExtras), Fabric access wideners and NeoForge or Forge access transformers to class files, and writes the changed classes. This package has no C of its own. [`blood-jvm`](../blood-jvm/README.md), [`blood-mod-aot`](../blood-mod-aot/README.md) and the Blood server depend on it. NeoForge packs do not go through it: there the pack's own Sponge Mixin weaves, run by `blood-jvm`.

| File | What it does |
| --- | --- |
| `classfile.blood` | Parses a class file (JVMS §4) without losing anything: the exact bytes of names, unknown attributes, annotations |
| `writer.blood` | Writes one back |
| `jar_zip.blood` | Reads a jar. `pkg/zip` is strict; jars it refuses, such as those with an entry twice, are read through a bounded fallback |
| `discovery.blood` | Which mixin configs, access wideners and transformers each loader's metadata declares |
| `mixin_meta.blood` | Parses those files and the Mixin and MixinExtras annotations, and finds jars inside jars |
| `refmap.blood` | `*.refmap.json`: the running game's names for what a mixin names |
| `sites.blood` | Finds each injector's targets |
| `weaver.blood` | Applies access rules and injectors |
| `member_merge.blood` | The fields, methods, lambdas and initializers a mixin brings |
| `chained.blood` | `@WrapOperation` on a call another mixin already wrapped or redirected |
| `mixin_owned.blood` | Which mixins a config's plugin refuses, and accessor and inner classes a mixin brings along |
| `sugar.blood` | MixinExtras' `LocalRef` and `@Share` |
| `frames.blood` | Computes every woven method's stack map by data flow (JVMS §4.10.1) |
| `main.blood`, `mixin_tests.blood` | The command line, and the tests |

Things worth knowing:

- Targets are found in the bytecode as it was before any mixin, so an ordinal still counts a call that an earlier mixin replaced.
- A mixin's field initializers are cut out of its constructor by Sponge's line-number rule.
- Only the configs that the running loader declares are read, and a target without the client's entry point gets no `client` mixins.
- Where two different reference types meet and the original code had no frame, the stack map says `java/lang/Object`.
- A handler that wove nothing, or got no value for an argument, is reported and not silently dropped.

## Use

Run these from the repository root.

```sh
blood test mixin
blood build mixin.main -o blood-mixin-cli
./blood-mixin-cli roundtrip a.jar [b.jar...]                         # parse and write every class; exits 1 if a byte differs
./blood-mixin-cli inspect mod.jar [...]                              # configs, annotations and access rules of a mod
./blood-mixin-cli weave target.jar mod.jar [...] [--out-dir DIR]
```

`bun tools/mixin-scan.ts BINARY [JDK 21 home] [--fabric]` weaves a large set of real NeoForge or Fabric 1.21.1 mods, ranks what could not be woven and runs Java's own verifier over the result. It reads the mods from a folder whose path is fixed in the script, so set that first. It reports in [docs/mixin-scan.md](../docs/mixin-scan.md) and [docs/mixin-scan-fabric.md](../docs/mixin-scan-fabric.md); those list what is missing. Quilt is covered by unit tests only.
