# `blood-mixin`

100% pure-Blood (`v0.0.19`, zero C FFI) JVMS §4 classfile binary serializer + SpongePowered `@Mixin` / MixinExtras, Fabric Access Widener, and NeoForge/Forge Access Transformer bytecode weaver, reading Fabric, Quilt, NeoForge and Forge mod JARs.

## Modules

- [`classfile.blood`](classfile.blood) — Lossless JVMS §4 parser (all 17 constant-pool tags, exact MUTF-8 bytes, full recursive `RuntimeVisibleAnnotations` / `RuntimeInvisibleAnnotations` including nested `@At(...)`, structured `CodeAttr` + raw attribute preservation) and deduplicating constant-pool builder.
- [`writer.blood`](writer.blood) — Lossless JVMS §4 binary serializer (`write_class`, `encode_mutf8`, `BootstrapMethods` syncing).
- [`jar_zip.blood`](jar_zip.blood) — Tolerant JAR reader (strict `pkg/zip` fast path, bounded central-directory fallback for real-world mod JARs with duplicate entries).
- [`mixin_meta.blood`](mixin_meta.blood) — Parsers for `*.mixins.json` / `*.mixin.json`, `*.refmap.json` (`mappings` + `data.<env>` remapping), Fabric `*.accesswidener` (v1/v2, `accessible`/`extendable`/`mutable` + `transitive-*`), NeoForge/Forge `META-INF/accesstransformer*.cfg`, Mixin & MixinExtras bytecode annotations (`@Mixin`, `@Inject`, `@Redirect`, `@ModifyVariable`, `@ModifyArg`, `@ModifyArgs`, `@ModifyConstant`, `@ModifyReturnValue`, MixinExtras `@WrapOperation` / `@ModifyExpressionValue` / `@WrapWithCondition` / `@WrapMethod` / `@ModifyReceiver` / `@Local`, `@Overwrite`, `@Accessor`, `@Invoker`, `@Shadow`, `@Unique`, `@Mutable`, `@At`), `quilt.mod.json`, `neoforge.mods.toml` / `mods.toml`, and a recursive Jar-in-Jar (`META-INF/jars/*.jar` and `META-INF/jarjar/*.jar`) mod loader.
- [`weaver.blood`](weaver.blood) — Bytecode weaver & in-memory pipeline (`weave_jar_bytes_in_memory`): Access Widener/Transformer flag & `InnerClasses` upgrades, full JVMS §6 instruction walker, two-pass insertion/replacement splicer with JVMS §4.7.4/§4.10.1 frame-safe `StackMapTable` synthesis (`java -Xverify:all`-verified), cross-class CP & `BootstrapMethods` importer (`ldc` -> `ldc_w`), priority-ordered multi-mixin weaving, `@Accessor`, `@Invoker`, `@Overwrite`, `@Unique` members/duck interfaces, `@Inject` (`HEAD`/`RETURN`/`TAIL`/`INVOKE`/`FIELD`), `@Redirect` (`INVOKE`/`FIELD`), `@ModifyVariable`, `@ModifyArg`, `@ModifyArgs`, `@ModifyConstant`, `@ModifyReturnValue`, `@WrapOperation` (`INVOKE`/`FIELD`/`NEW`/`INSTANCEOF`/`CONSTANT`), `@ModifyExpressionValue` (including `@Expression` + `@Definition`), `@WrapWithCondition`, `@WrapMethod`, `@ModifyReceiver`, and `@Local` capture.
- [`refmap.blood`](refmap.blood) — `*.refmap.json`: the running game's names for what a mixin names.
- [`sites.blood`](sites.blood) — finds each injector's targets in the bytecode as it was before any mixin, so an ordinal still counts a call an earlier mixin replaced; `shift = AFTER` and `BY` as Sponge places them (a branch to what follows skips the code); the locals `CAPTURE_...` hands over, a loop's unnamed ones included. A handler that wove nothing, or got no value for an argument, is reported.
- [`chained.blood`](chained.blood) — `@WrapOperation` on a call another mixin already wrapped or redirected.
- [`member_merge.blood`](member_merge.blood) — plain members, lambdas, `super` calls, and field initialisers cut out of the mixin's constructor by Sponge's line-number rule.
- [`mixin_owned.blood`](mixin_owned.blood), [`sugar.blood`](sugar.blood) — accessor and inner classes a mixin brings along; MixinExtras `LocalRef` and `@Share`.
- [`main.blood`](main.blood) — CLI (`roundtrip`, `inspect`, `weave`).
- [`mixin_tests.blood`](mixin_tests.blood) — Unit & round-trip test suite.

## Build & Gates (the Linux build host)

```sh
blood check --all-errors
BLOOD_RT_SCRUB=1 blood test --release
blood lint classfile.blood writer.blood mixin_meta.blood jar_zip.blood weaver.blood main.blood mixin_tests.blood
blood build -o blood-mixin
```

Checked 2026-12-25: `blood-t3 blood-mixin -- test` passes, with the tests of every package that depends on it.

## Verified Real-JAR Results (Linux build host, JDK 25 `javap -v` + `java -Xverify:all`)

As recorded in [`scoreboard.md`](../scoreboard.md); update both together after a new measured run.

1. **Lossless Byte-for-Byte Round-Trip** (`roundtrip`):
   - **23,649 / 23,649** unmodified `.class` files (**127.56 MB**, `diff=0`) across MC 1.21.1 `server-srg.jar`, MC 26.3 `client.jar`, Sodium, FerriteCore, ModernFix, Waystones, Create, and Applied Energistics 2 in **986 ms**.
2. **Real modpack weaving** (`weave`):
   - **Sodium + Nvidium** -> MC 26.3 `26.3-client.jar`: **261 mixins** applied, **383/383 `javap -v` pass** (0 fails, `334.2 ms`), MixinExtras queue `0`.
   - **ATM10, 468 mods** (all 468 JARs load, including the duplicate-entry `ars_nouveau` JAR and 54 `META-INF/jarjar/*.jar` mods) -> MC 1.21.1 SRG server JAR: **1,098 classes** emitted, **1,720 mixins** applied, `0` errors, `2.50 s`. `javap -v` passed on the earlier 1,083 classes; the 15 added by JarJar recursion were checked by self-reparse only.
3. **Real Multi-Mixin + Refmap + Woven MC 26.3 `Mth` (`java -Xverify:all`)**:
   - Real `javac 25` multi-mixin pack (`*.refmap.json` + AW + `@ModifyVariable`, `@ModifyArg`, `@Redirect(FIELD)`, `@Inject(INVOKE/FIELD/HEAD/TAIL)`, chained priority-ordered `@ModifyReturnValue`, cancellable `CallbackInfoReturnable`) woven onto real MC 26.3 `net/minecraft/util/Mth` + `WorldBench`: **100% `javap -v` + `java -Xverify:all` pass** and bit-exact execution in `blood-jvm run-woven` vs HotSpot 25.

## Remaining Queue

- `bun tools/mixin-scan.ts <binary>` ranks what is not woven across 618 NeoForge 1.21.1 mods, or with `--fabric` 150 Fabric 1.21.1 mods, and runs Java's verifier over the woven classes ([NeoForge](../docs/mixin-scan.md), [Fabric](../docs/mixin-scan-fabric.md)). It weaves through the same `WeavePlan` a server's boot uses. Left: a few `@ModifyVariable` locals, `shift = BY` on `@ModifyVariable`, some handler arguments without a value, methods whose stack map cannot be computed (`WEAVE_ERR`, 11 NeoForge mods), and with every mod woven together one class Java rejects on each loader (`class_2852` on Fabric, the client's `MapRenderer$MapInstance` on NeoForge); four more Fabric classes need a mod built for Java 25, which the Java 21 verifier cannot read.
- Only the configs the running loader declares are read (`neoforge.mods.toml` and the manifest, or `fabric.mod.json`), and a target without the client entry point gets no `client` mixins.
- `frames.blood` computes every woven method's stack map by data flow; two different reference types meeting with no frame in the original code become `java/lang/Object`.
- Quilt support is covered by unit tests only; no live Quilt pack has been verified end-to-end.
