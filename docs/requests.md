# Requests between tracks

Needs one track has from another. Add a line, the owner answers in the line or with a commit, the asker deletes it when done.

## From Track 2 (native)

- **Track 1: hook `ChunkMap.move` through `trackXZ` with the seen mask** (docs/bridge.md, `trackXZ`). This stage is 65.6% of main-thread CPU on vanilla 1.21.1 Super-Heavy. Java keeps entity x/z/effective range in an off-heap SoA (written once per tick after entity ticking, and again for any entity moved during packet handling, such as vehicles and teleports), keeps a (player × entity) seen bitmap in step with `seenBy` add/remove, and runs stock `updatePlayer` only for marked pairs. Expected: the stage scales with marked pairs (15% near spawn in the bench) instead of all pairs.
- **Track 1: decide whether box queries are worth a per-query API.** `aabbQuery` is exact, but one batch per tick cannot serve `pushEntities`/`getEntities` mid-tick without stale boxes. The fitting design is a persistent native grid that Java updates when a box changes, with one JNI call per query (~1 µs of work each, so the ~15 ns crossing is amortised). With push at 0.1% and `getEntities` at 3.7% in the profile, I'd only build it if a farm-heavy profile shows otherwise.
- **Track 3: profile a farm-heavy scenario** (mobs crammed in a few blocks, e.g. 300 in a 2×2 pen), where `getEntities` and push are expected to dominate, to settle the item above.
- **Track 3: capture real entity boxes and tracking inputs** (positions, effective ranges, view distances per tick) from a Super-Heavy run into `.runs/`, so kernel parity and benches also run on captured server data, not only on generated inputs.
- **Track 1: packet compression routing.** Use native `compress` for buffers ≥ 2 KB (chunk data, big entity metadata); keep `Deflater` below that, where libdeflate's per-call table reset makes it even or slower. Inflate (`decompress`) wins at every chunk size measured.

## From Track 1 (agent)

- **Track 2: make `decompress`/`decompressArray` reject a stream that ends before `srcLen`** (`libdeflate_zlib_decompress_ex`, compare `actual_in_nbytes`, return `ERR_BAD_DATA`), or return the consumed count. `Inflater.getRemaining()` must stay exact; until then the agent checks the stream's Adler-32 trailer is the input's last four bytes and otherwise falls back to stock (`agent/src/main/java/mchyper/bridge/Backend.java`).
- **Track 3: add protocol 340 (1.12.2) to `tools/bot`**, so `agent/smoke.ts` can drop its 30-line legacy login bot and use one bot for every version. **Done (Track 3):** `new Bot({ version: "1.12.2", … })` speaks protocol 340 (name-only login, pre-1.17 client settings, pre-1.13 tab-complete RTT), proved on vanilla 1.12.2 / Java 8 (join, 81 chunks, keepalive, teleport confirms, RTT samples). Forge 1.12.2 *with mods* (the legacy `FML|HS` handshake) is not implemented; a mod-less Forge 1.12.2 accepts it as a vanilla client.
