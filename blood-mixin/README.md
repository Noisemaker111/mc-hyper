# `blood-mixin`

100% pure-Blood (`v0.0.19`, zero C FFI) JVMS §4 classfile binary serializer + SpongePowered `@Mixin`, Fabric Access Widener, and NeoForge/Forge Access Transformer bytecode weaver.

## Modules

- [`classfile.blood`](classfile.blood) — Lossless JVMS §4 parser (all 17 constant-pool tags, exact MUTF-8 bytes, full recursive `RuntimeVisibleAnnotations` / `RuntimeInvisibleAnnotations` including nested `@At(...)`, structured `CodeAttr` + raw attribute preservation) and deduplicating constant-pool builder.
- [`writer.blood`](writer.blood) — Lossless JVMS §4 binary serializer (`write_class`, `encode_mutf8`, `BootstrapMethods` syncing).
- [`mixin_meta.blood`](mixin_meta.blood) — Parsers for `*.mixins.json` / `*.mixin.json`, Fabric `*.accesswidener` (v1/v2, `accessible`/`extendable`/`mutable` + `transitive-*`), NeoForge/Forge `META-INF/accesstransformer*.cfg` (visibility, `-f`/`+f`, `*`/`*()` wildcards), Mixin class annotations (`@Mixin`, `@Inject`, `@Overwrite`, `@Accessor`, `@Invoker`, `@Shadow`, `@Unique`, `@Mutable`, `@At`, plus Phase 2 inventory), and recursive Jar-in-Jar (`META-INF/jars/*.jar`) mod loader.
- [`weaver.blood`](weaver.blood) — Bytecode weaver: Access Widener/Transformer flag & `InnerClasses` upgrades, full JVMS §6 instruction walker, two-pass branch/switch/exception-table/JVMS §4.7.4 `StackMapTable` relocator, cross-class constant-pool & `BootstrapMethods` importer (`mixin -> target` remapping + `ldc` -> `ldc_w` promotion), `@Accessor` (+ `@Mutable`), `@Invoker` (virtual/special/static/constructor), `@Overwrite`, `@Unique` members/duck interfaces, and `@Inject(at = @At("HEAD" | "RETURN" | "TAIL"))` (cancellable & non-cancellable `CallbackInfo` / `CallbackInfoReturnable`).
- [`main.blood`](main.blood) — CLI (`roundtrip`, `inspect`, `weave`).
- [`mixin_tests.blood`](mixin_tests.blood) — Unit & round-trip test suite.

## Build & Gates (Linux `dev-box`)

```sh
blood check --all-errors
BLOOD_RT_SCRUB=1 blood test --release
blood lint classfile.blood writer.blood mixin_meta.blood weaver.blood main.blood mixin_tests.blood
blood build -o blood-mixin
```

Binary size: **1,172,624 bytes (1.12 MiB)** standalone native executable.

## Verified Real-JAR Results (`dev-box`, JDK 25 `javap -v`)

1. **Lossless Byte-for-Byte Round-Trip** (`roundtrip`):
   - **23,649 / 23,649** unmodified `.class` files (**127.56 MB**, `diff=0`) across MC 1.21.1 `server-srg.jar`, MC 26.3 `client.jar`, Sodium, FerriteCore, ModernFix, Waystones, Create, and Applied Energistics 2 in **986 ms**.
2. **Real NeoForge 1.21.1 Pack Weaving** (`weave` + `javap -v` on 100% of emitted classes):
   - **9 core mods** (FerriteCore, ModernFix, Waystones, Jade, Curios, AE2, Create, Moonlight, YungsApi) -> MC 1.21.1: **234 classes** emitted, **210** AT rules + **171** mixins woven (56 `HEAD`, 46 `RETURN`, 25 `TAIL`, 14 `@Overwrite`, 77 `@Accessor`, 16 `@Invoker`) in **159 ms** (`javap -v`: **234/234 pass**, 0 errors).
   - **Full ATM10 pack (467/468 valid mod JARs)** -> MC 1.21.1: **1,017 classes** emitted (13.64 MB), **3,162** AT rules + **1,270** mixins woven (571 `HEAD`, 261 `RETURN`, 172 `TAIL`, 28 `@Overwrite`, 446 `@Accessor`, 136 `@Invoker`, 411 `@Unique` fields, 139 `@Unique` methods, 648 interfaces) in **799 ms** (`javap -v`: **1,017/1,017 pass**, 0 errors).
3. **Real Fabric 26.3 Weaving** (`weave` + `javap -v`):
   - **Sodium + Nvidium** (+ 10 nested Jar-in-Jar Fabric API modules) -> MC 26.3 `client.jar`: **355 classes** emitted (4.85 MB), **420** AW rules + **213** mixins woven (48 `HEAD`, 55 `RETURN`, 30 `TAIL`, 18 `@Overwrite`, 25 `@Accessor`, 13 `@Invoker`) in **185 ms** (`javap -v`: **355/355 pass**, 0 errors).

## Phase 2 Queue

Tracked in `WeaveStats` during sweeps:
- `@Inject` with non-`HEAD`/`RETURN`/`TAIL` `@At` points (`INVOKE`, `FIELD`, `NEW`, `JUMP`, `CONSTANT`)
- `@Redirect`, `@ModifyVariable`, `@ModifyArg`, `@ModifyArgs`, `@ModifyConstant`
- MixinExtras (`@WrapOperation`, `@ModifyExpressionValue`, `@WrapWithCondition`, `@ModifyReturnValue`)
- Local-variable capture (`LocalCapture.CAPTURE_FAILHARD` / `@Local`) and Mojmap/Intermediary/SRG refmap remapping
