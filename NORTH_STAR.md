# MC Hyper — North Star

MC Hyper is a **100% pure-Rust, zero-JVM Minecraft server rewritten for mods**, built to run modded servers **10× faster** on a fraction of the RAM and boot time, with an integrated **Rust MMT layer** sitting between the server and every mod:

```
  [ mod 1 (.jar / .java) ]  [ mod 2 ]  [ mod 3 ]
+------------------------------------------------+
|             MMT Layer (100% Rust)              |  - Any Minecraft version (1.7.10–26.x)
|   Version/Loader Abstraction + Server Map AOT  |  - Any mod loader (Forge/NeoForge/Fabric)
+------------------------------------------------+  - Auto-optimizes via pre-proven Server Map
|        MC Hyper Server Core (100% Rust)        |  - Zero JVM at runtime (native Cranelift AOT)
+------------------------------------------------+
```

## Non-negotiable invariants

- **100% Pure Rust, zero JVM at runtime:** No HotSpot, no JNI bridge at server runtime, no Java add-on band-aids. Both `.jar` bytecode and `.java` source mods lower into one typed MMT IR, optimize through pre-proven Server Map passes, and compile ahead-of-time to native machine code via Cranelift over a pure-Rust runtime backed directly by Rust's SoA world and ECS.
- **Any version, any mod loader, `.jar` AND `.java` source:** The MMT layer abstracts Minecraft version and loader differences through generated version/registry/ABI tables and JarPort/source-porting rules, never hardcoded per-mod patches.
- **Pre-optimized Server Map, zero startup guesswork:** Structural finders and fix families scan, measure, and prove optimizations ahead of time (`map/*.jsonl`). At server launch, MC Hyper loads proven rows by artifact hash and post-mixin shape hash and fails closed when unsure.
- **Exact gameplay parity proved before claiming speed:** Terrain stays bit-exact; simulation stays within measured stock variance (`tools/parity-diff.ts` + live twin-server parity with mandatory negative controls). Never trade away gameplay or skip ticks without proof.
- **Tooling-first execution (micro to macro):** Build `<1s` verification, codegen, headless protocol clients, `0.03s` property fuzzers, real-world save auditors, and batched `$0` Ember worktree landing BEFORE writing bulk server/compiler code. Never debug inside 30-minute live loops.
- **Drop-in existing modpack compatibility (MC Hyper trumps existing perf mods):** Point MC Hyper directly at any existing modded server folder (`server.properties`, `world/` + dimensions, `mods/`, `plugins/`, `config/`, `kubejs/`, `datapacks/`) across eras (`1.7.10`–`26.x`, Forge/NeoForge/Fabric/Quilt/Paper plugins) without corrupting saves or forcing users to delete installed performance mods — structurally detect overlapping performance Mixins/hooks and **supersede (suppress) them while keeping their mod IDs/dependencies satisfied and running all 12/12 MC Hyper native optimizers at full speed**.
- **License and host safety:** Keep zero Calcite (AGPL-3.0) source or data in this repo. Leave live ARK servers on `dev-box` untouched.
