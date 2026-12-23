# MC Hyper scoreboard

The [README](README.md#player-acceptance) defines real drop-in play and recovery. **North Star:** any unmodified Java Edition mod, modpack, and Minecraft version (`1.7.10`–`26.x`) across `Fabric`, `NeoForge`, `Forge`, `Quilt`, and `Paper`, running drop-in with zero JVM on our **pure-Blood (`v0.0.19`) server (`mc-hyper`)** and **pure-Blood 3D client (`mc-client-hyper/blood-client/`)**, backed by **MMT (`modding-accelerator`)**.

Every row below names the **exact real input** (Vanilla 1.21.1 / Modded ATM10 `.mca` world, real Mojang server/`client.jar`, or real Fabric/NeoForge mod JAR) and separates **real stock-client / game parity** from **partial protocol-bot / component slices**. Update the affected row after each measured step.

## Active pure-Blood (`v0.0.19`) stack status

All active engineering happens in Blood (`v0.0.19`). The legacy Rust server (`crates/`) and Horizon Rust client fork are **stopped / reference-only**.

| Component | Proof class | Exact real input tested | Latest verified result (`dev-box` / RTX 3070) | First remaining gap |
| --- | --- | --- | --- | --- |
| `blood-anvil/` (`.mca` + NBT + `NbtArena` + SIMD `NbtTape`) | **Real 1:1 data parity** | Real Vanilla 1.21.1 `r.0.0.mca` (`22.94 MiB`, 1,024 chunks / 24,576 sections) & Modded ATM10 `r.0.0.mca` (`30.88 MiB`, 1,024 chunks / 24,576 sections) | Bit-for-bit 6-field checksum match (`chunks=1024`, `sumX=15872`, `sumZ=15872`, `sumDv=4049920`, `sections=24576`), `BLOOD_RT_SCRUB=1` **29/29 tests**, 0 lint findings. ATM10 `mca_tape` 8T median **9.54 ms** (**3.24 GB/s**), `raw_tape` 8T **1.94 ms** (**15.91 GB/s**); Vanilla `mca_tape` 8T **10.35 ms** (**2.22 GB/s**). Binary **605.8 KB** | Multi-era pre-1.21 chunk schema support (`1.12.2`, `1.20.1`) and block-entity round-trip audit under live modded edits |
| `blood-server/` (`mchyper-blood`, 1.21.1 protocol 767) | **Partial live slice** (real `.mca` boot + `blood-client/` + protocol bots; **not yet stock desktop client**) | Real Vanilla 1.21.1 `r.0.0.mca` (`--world`, 9–25 disk chunks, 236,044 non-air blocks, 45 Vanilla states); synthetic procedural chunks for multi-region streaming & bot stress | `BLOOD_RT_SCRUB=1 blood test --release` **26/26 passed** (incl. `pkg/verify` DPOR region-lock proofs), 0 lint findings. Real `r.0.0.mca` boot **22 ms** load / **98 ms** boot-to-join (`tools/client-probe.ts`), atomic `.mca` save **0–1 ms** per dirty region across `SIGTERM` restart. Binary **1.16 MiB**. *(Note: 50-bot / 1,000-mob 20 TPS `2.47 ms` MSPT run is a protocol-bot + simplified SoA mob slice, not stock Minecraft AI/physics parity.)* | Real unmodified Vanilla 1.21.1 desktop client join + block break/place + stock world reopen; wiring `blood-jvm/` + `blood-mod-aot/` into the live tick loop |
| `blood-jvm/` (JVMS §4 loader, Jar-in-Jar, `<clinit>`, `invokedynamic`, interpreter) | **Real 1:1 bytecode parity (subset)** | Real unmodified MC 26.3 `minecraft-extracted_server.jar` + nested `joml-1.10.9.jar`; 8 real Fabric/NeoForge mod JARs (`fabric-api`, `sodium`, `carryon`, `lithostitched`, `malilib`, `appleskin`, `betteradvancements`: 104 nested JARs, 4,548 classes, 862 `@Mixin`) | `BLOOD_RT_SCRUB=1 blood test --release` **9/9 passed**, 0 lint findings. Unmodified MC 26.3 `Vec3i -> Mth -> BlockPos -> ChunkPos -> SectionPos` `<clinit>` chain (**989,630 ops**, 13 `invokedynamic`, `LambdaMetafactory`) matches HotSpot JDK 25 bit-for-bit (`atan2` within 1 ULP). 8-mod recursive Jar-in-Jar scan in **97.9 ms** (46,432 classes/s). Binary **1.31 MiB** | Full JDK `java.base` class/native boundary coverage, Mixin weaving, and full unmodified Fabric/NeoForge modpack startup |
| `blood-mod-aot/` (per-mod-hash Java bytecode -> native Blood AOT) | **Design / in-flight** (not yet landed on trunk) | Target: unmodified Fabric & NeoForge mod JARs (starting with small 1.21.1 mods, scaling to ATM10) | Architecture locked: content-hashed AOT compilation of unmodified `.jar` bytecode into cached native Blood code on load (zero manual mod rewrites, zero copyrighted redistribution—unlike Marrow's manual Blood-port approach) | Initial crate/package landing, bytecode-to-Blood lowering, cache invalidation tests, and 1:1 HotSpot differential proof |
| `mc-client-hyper/blood-client/` (pure Blood + thin `wgpu-native` C shim) | **Partial live slice** (real 1.21.1 `.mca` + real `1.21.1/client.jar` textures + live `mchyper-blood` multiplayer; **not yet stock server cross-join**) | Real Vanilla 1.21.1 `client.jar` (`31/31` block/Steve PNG tiles) + live 25-chunk real Vanilla 1.21.1 Overworld served by `mchyper-blood --world` | `BLOOD_RT_SCRUB=1 blood test` **16/16 passed**, 0 lint findings. Live 25-chunk real Vanilla world meshed in **19.98 ms** (`46,024` greedy quads), live DDA break/place synced to remote peer, **0.255 ms/frame** (1080p, RTX 3070, 60-frame bench, 12/25 frustum-culled chunks). Binary **1.96 MiB** Win / **1.89 MiB** Linux | Joining a real unmodified Vanilla 1.21.1 server, full block-model/item/GUI parity, and modded client asset/code loading |

## Cross-version & loader matrix (honest end-to-end status)

Component probes (region decoding, wire handshakes, static JAR scans, or protocol-bot runs) never count as playable modpack support.

| Version / loader | Pure-Blood server (`mc-hyper`) | Pure-Blood client (`blood-client/`) | MMT data & oracle (`modding-accelerator`) | Distance to drop-in play |
| --- | --- | --- | --- | --- |
| **1.21.1 Vanilla** | Real `r.0.0.mca` load/save + live TCP server (`blood-server/`) verified with `blood-client/` and protocol bots; **stock desktop client join unverified** | Real `1.21.1/client.jar` textures + live 25-chunk `mchyper-blood` play verified; **stock Vanilla server join unverified** | Pinned 1.21.1 registries & Java oracle wired | Close stock-client <-> `mchyper-blood` and `blood-client/` <-> stock-server 1:1 round-trip |
| **1.21.1 Fabric** | `blood-jvm/` scans real `fabric-api` Jar-in-Jar (48 nested JARs) and runs Fabric test mod `onInitialize`; **not yet wired into `blood-server/`** | Modded client assets/code not yet wired | Pinned version maps & registry oracle wired | Wire `blood-jvm/` + `blood-mod-aot/` into `blood-server/` and prove a real Fabric mod end-to-end |
| **1.21.1 NeoForge** | `blood-anvil/` verified bit-for-bit on real ATM10 `r.0.0.mca` (`9.54 ms` 8T); `blood-jvm/` parses `neoforge.mods.toml`; **modpack boot not yet built in Blood** | Not started | Pinned NeoForge 21.1.268 / 21.1.233 censuses recorded | Build `blood-mod-aot/` + JDK/loader boundary coverage in Blood, then test real NeoForge mods |
| **1.21.1 Forge / 1.20.1 / 1.12.2 / 1.7.10 / Quilt / Paper** | Unverified end-to-end | Unverified end-to-end | Partial data (`SCOPE.md`) | Not started end-to-end |
| **26.x** (latest) | `blood-jvm/` runs unmodified MC 26.3 server math/pos classes bit-for-bit vs JDK 25; live 26.x server unverified | Unverified | Port/data checks exist for Fabric/NeoForge | Wire 26.x protocol & mod execution after 1.21.1 proves end-to-end |

## Active plan (pure Blood `v0.0.19`)

1. **Prove real 1:1 Vanilla 1.21.1 round-trip.** Join a real unmodified Vanilla 1.21.1 desktop client to `mchyper-blood --world <real-1.21.1-world>`, break and place blocks, restart, reconnect, and reopen the saved world in stock Vanilla 1.21.1 with zero chunk/NBT corruption. In parallel, join `blood-client/` to a real unmodified Vanilla 1.21.1 server.
2. **Land `blood-mod-aot/` on top of `blood-jvm/`.** Implement content-hashed AOT compilation from unmodified Java `.jar` bytecode into cached native Blood code with HotSpot JDK 21/25 differential checks and cache-invalidation tests (zero manual mod ports).
3. **Wire `blood-jvm/` + `blood-mod-aot/` into `blood-server/`.** Execute unmodified 1.21.1 Fabric and NeoForge mod JARs inside `mchyper-blood` with zero JVM, starting from one real block-registering mod and proving stock-client placement, persistence, and reopen before scaling to full packs (ATM10).
4. **Measure real 1:1 gameplay speed.** Once stock-client parity passes on a real world and modpack, run interleaved A/B benchmarks against stock HotSpot on the same real world, pack, and hardware (cold boot, warm cached boot, steady-state MSPT p50/p95, peak RSS).

---

## Archived reference: legacy Rust server (`crates/`) — stopped

> The Rust server (`crates/mchyper-*`) and Horizon Rust client fork are **stopped / reference-only**. No new features are built there. The automated coverage block below is retained solely because `door.json` (`tools/land-slice.ts --after`) and `tools/lib/land-slice.test.ts` read and verify it.

<!-- generated:headline (bun tools/land-slice.ts) -->
**External Java/MC call surface run from original bytecode or verified against the Java oracle: 176,201/284,710 (61.9%)**, over the server-side calls ATM10's 468 jars make into the JDK, Minecraft, NeoForge and libraries (one count per distinct method per jar; calls between mods in the pack excluded). Oracle-verified shims: 0.

**Hand-written shims remaining: 2,130.** 1,696 reimplement pure Java whose original bytecode ships in the pack or the JDK, 400 sit at the native boundary, 34 are unmapped. They serve 94,521 of the references above (33.2%). **Hand-written static field values remaining: 5,433** (5,433 stand in for a class whose original initializer ships).

**Invented runtime semantics open: 13/16** ([ledger](docs/invented-semantics.tsv)): `exec-step-budget`, `exec-depth-limit`, `platform-clinit-best-effort`, `eiie-enum-only`, `static-field-shim-descriptor-tolerant`, `method-shim-descriptor-tolerant`, `string-value-copy`, `string-unknown-field-default`, `native-getfield-default`, `native-putfield-dropped`, `interp-external-field-default`, `getfield-null-not-npe`, `object-tostring-stringify`.
<!-- /generated:headline -->

### Final legacy Rust snapshot (2026-12-20, frozen)

- **1.21.1 Fabric (1 small mod):** `Disenchanting Table 5.0.2` (3 original JARs) placed across two Horizon clients on `mchyper-server`, recovered after restart, and reopened in stock Fabric 1.21.1 (`dt-two-0fb68fa7`, `dt-stock-to-rust-13vnyl_q`).
- **1.21.1 NeoForge (ATM10 partial startup):** Discovery matched `580/580` stock files; isolated constructor runs reached `267/456` clean in ATM10 (`52/99` in second pack, `308/539` distinct archives clean, `231` failing) and `194/288` in session order before stopping short of listen (`wave-gsvJBR`, `neoforge-lifecycle/atm10-2`).
- **Shared Java oracle:** `327/327` calls matched JDK 21 across the Rust interpreter, native-first path, and Horizon (`compiled-tZW17l`).
- **Why stopped:** Hand-maintained Rust shims (`2,130` methods + `5,433` static fields) and split-brain Rust server/client codebases could not reach clean drop-in modpack parity or our performance ceiling; active work moved to the unified pure-Blood (`v0.0.19`) server, client, JVM loader, and per-mod-hash AOT compiler above.
