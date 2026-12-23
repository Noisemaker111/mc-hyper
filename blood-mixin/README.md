# `blood-mixin`

100% pure-Blood (`v0.0.19`, zero C FFI) JVMS §4 classfile binary serializer + SpongePowered `@Mixin`, Fabric Access Widener, and NeoForge/Forge Access Transformer bytecode weaver.

## Modules

- [`classfile.blood`](classfile.blood) — Lossless JVMS §4 parser (all 17 constant-pool tags, exact MUTF-8 bytes, full recursive `RuntimeVisibleAnnotations` / `RuntimeInvisibleAnnotations` including nested `@At(...)`, structured `CodeAttr` + raw attribute preservation) and deduplicating constant-pool builder.
- [`writer.blood`](writer.blood) — Lossless JVMS §4 binary serializer (`write_class`, `encode_mutf8`, `BootstrapMethods` syncing).
- [`mixin_meta.blood`](mixin_meta.blood) — Parsers for `*.mixins.json` / `*.mixin.json`, `*.refmap.json` (`mappings` + `data.<env>` remapping), Fabric `*.accesswidener` (v1/v2, `accessible`/`extendable`/`mutable` + `transitive-*`), NeoForge/Forge `META-INF/accesstransformer*.cfg`, Mixin & MixinExtras bytecode annotations (`@Mixin`, `@Inject`, `@Redirect`, `@ModifyVariable`, `@ModifyArg`, `@ModifyReturnValue`, `@Overwrite`, `@Accessor`, `@Invoker`, `@Shadow`, `@Unique`, `@Mutable`, `@At`), and recursive Jar-in-Jar (`META-INF/jars/*.jar`) mod loader.
- [`weaver.blood`](weaver.blood) — Bytecode weaver & in-memory pipeline (`weave_jar_bytes_in_memory`): Access Widener/Transformer flag & `InnerClasses` upgrades, full JVMS §6 instruction walker, two-pass insertion/replacement splicer with JVMS §4.7.4/§4.10.1 frame-safe `StackMapTable` synthesis (`java -Xverify:all`-verified), cross-class CP & `BootstrapMethods` importer (`ldc` -> `ldc_w`), priority-ordered multi-mixin weaving, `@Accessor`, `@Invoker`, `@Overwrite`, `@Unique` members/duck interfaces, `@Inject` (`HEAD`/`RETURN`/`TAIL`/`INVOKE`/`FIELD`), `@Redirect` (`INVOKE`/`FIELD`), `@ModifyVariable`, `@ModifyArg`, and `@ModifyReturnValue`.
- [`main.blood`](main.blood) — CLI (`roundtrip`, `inspect`, `weave`).
- [`mixin_tests.blood`](mixin_tests.blood) — Unit & round-trip test suite.

## Build & Gates (Linux `dev-box`)

```sh
blood check --all-errors
BLOOD_RT_SCRUB=1 blood test --release
blood lint classfile.blood writer.blood mixin_meta.blood weaver.blood main.blood mixin_tests.blood
blood build -o blood-mixin
```

Binary size: **1.3 MiB** standalone native executable (`BLOOD_RT_SCRUB=1 blood test --release`: **8/8 passed**, 0 lint findings).

## Verified Real-JAR Results (`dev-box`, JDK 25 `javap -v` + `java -Xverify:all`)

1. **Lossless Byte-for-Byte Round-Trip** (`roundtrip`):
   - **23,649 / 23,649** unmodified `.class` files (**127.56 MB**, `diff=0`) across MC 1.21.1 `server-srg.jar`, MC 26.3 `client.jar`, Sodium, FerriteCore, ModernFix, Waystones, Create, and Applied Energistics 2 in **986 ms**.
2. **Real Fabric 26.3 Weaving** (`weave` + `javap -v` on 100% of emitted classes):
   - **Sodium + Nvidium** (+ 10 nested Jar-in-Jar Fabric API modules) -> MC 26.3 `26.3-client.jar`: **375 classes** emitted (`5.31 MB`), **420** AW rules + **246** mixins woven (`48` HEAD, `55` RETURN, `30` TAIL, `48` INVOKE, `5` FIELD, `31` `@Redirect`, `5` `@ModifyVariable`, `7` `@ModifyArg`, `7` `@ModifyReturnValue`, `18` `@Overwrite`, `25` `@Accessor`, `13` `@Invoker`, `23` synthesized `StackMapTable`s) in **789.7 ms** (`javap -v`: **375/375 pass**, 0 errors).
3. **Real Multi-Mixin + Refmap + Woven MC 26.3 `Mth` (`java -Xverify:all`)**:
   - Real `javac 25` multi-mixin pack (`*.refmap.json` + AW + `@ModifyVariable`, `@ModifyArg`, `@Redirect(FIELD)`, `@Inject(INVOKE/FIELD/HEAD/TAIL)`, chained priority-ordered `@ModifyReturnValue`, cancellable `CallbackInfoReturnable`) woven onto real MC 26.3 `net/minecraft/util/Mth` + `WorldBench`: **100% `javap -v` + `java -Xverify:all` pass** and bit-exact execution in `blood-jvm run-woven` vs HotSpot 25.

## Remaining Queue

- `@ModifyArgs`, `@ModifyConstant`, MixinExtras `@WrapOperation` / `@ModifyExpressionValue` / `@WrapWithCondition` / `@WrapMethod`, and `@Local` variable capture.
