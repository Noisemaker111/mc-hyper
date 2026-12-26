# MC Hyper scoreboard

Builders' notes on progress and gaps, **not checked**. The score is in the [README](README.md#score): no verified score yet. Update the affected row after each measured step. Player acceptance gates are in the [README](README.md#player-acceptance).

## Summary

| Area | Furthest point | Next gap |
| --- | --- | --- |
| **Truth pack (the score)** | **893 of 931 recorded features match** stock 1.21.1 (2026-12-25, `bun truth-pack/server/score.ts`, 32 rounds, exact order, count and moment). The same server scored 1418 of 1424 under the old, looser rules | Largest families open: light that changes far off, what a window click is answered with. Added to the pack since, each with its own count: servers of other releases 86 of 460 (2026-12-25; terrain of 1.8 to 26.4 worlds converted, their chests, mobs and players not yet), clients of other releases 114 of 211 (2026-12-25; effects and chest lids for old clients. Some features cannot pass as recorded: a skipped item or block page, the replayer asking for full windows, packet ids above 127 cut to one byte, 1.18.2 stock's slow first command), plugins, mods ([families](truth-pack/README.md#what-is-in-it)). Still missing: Forge, real logins, busy worlds, a held-out part |
| Stock client play | Headless client built from stock 1.21.1 classes: everyday play, Nether and End, two players at once, and superflat login, `/tp` rotation, fire, gamerules and death drops pass on stock and MC Hyper; falling, drowning, suffocating, the void, cactus and magma hurt a survival player (13 of 13 headless checks on MC Hyper alone, not yet compared against stock), and mobs burn in daylight, lava and fire and take falls (6 of 6, same), and TNT and creepers break blocks and a plugin can stop them (9 of 9 and 2 of 2, same); players log back into the Nether, and dropped items, clock and rain survive a restart; block and sky light match stock in 2808/2808 sections each on a world both had to light; stock reopens MC Hyper's saves with every compared line equal (overworld 624/624, Nether 1046/1046, End 1046/1046); untouched world 11,035/11,040, the rest flowing water and lava. Potions on mobs match stock (poison down to half a heart, regeneration, a zombie's blow 3 plain, 6 strengthened, 2 also weakened, no poison on the undead) and survive a restart and a stock reopen. The other hand swaps, saves and loads in stock, and a raised shield stops a zombie from the front, wears and lets blows from behind through, as stock does; the other hand places, eats, drinks, throws and shoots, and a player's axe knocks a shield down; lingering potions leave their cloud and a crossbow winds, holds and looses; a thrown trident strikes, returns and is saved. Run as 21 rounds; the last full run passed every one but `move`. Water and lava have since been rebuilt on stock's rules: `move` now matches 13,915 of 13,920 world sections and `light` 6,953 of 6,960 (the rest is flowing lava that also varies between two of stock's own runs, and a cobblestone block or two at the edge of view), `play`, `duo`, `survival` and `nether` were re-run and match, and the other 15 rounds have not been re-run since (2026-12-25, Linux build host). Those rounds are now recorded in the truth pack above, which is the score from here on. An unmodified 1.21.1 client on Java 21 joined `mchyper-blood` on a stock-generated world and drew it (2026-12-25, Xvfb, about 90 s, nothing placed or broken). Unlike the saved player, it was handed nine stacks of blocks | A person, or an allowed graphical run, joins and plays: models, feel and the new lighting are unseen on screen. Then: water and lava flow further than stock's and the flow queued in a saved chunk is not run, mobs live in the overworld only, unsupported plants and torches float, no crack animation for another player's digging, the rest of the gamerules are stored but change nothing |
| Vanilla world serving | Headless: loads, serves and saves a real 1.21.1 world, and makes a new one (normal or flat) in an empty server folder, starting players on the very block stock does (3 of 3 worlds from real servers). New overworld ground of a server folder takes its structures from the server jar's own templates: a village MC Hyper built 27,000 blocks out reopens in stock with every job-site block, bed and bell where it was and its 3 villagers, iron golem, 2 cats and 2 pigs in it (`village` suite, 2026-12-25) | Authentication; villagers take no jobs and golems do not fight; strongholds, monuments and mansions are not yet stock's; every other overworld structure is where and as stock's own code builds it, checked offline chunk by chunk, not by opening it in stock |
| Kinds of entity | Headless: 127 of the game's 130 can be summoned, are seen by independent clients from 1.8.9 to 1.21.11, saved, and killed by `/kill @e[type=...]`; `player`, `fishing_bobber` and `marker` are refused. Mobs, paintings, item frames, boats and minecarts of an existing overworld are now shown (2026-12-25) | 17 kinds of mob act, the rest only stand; the Nether and the End hold none |
| Items and windows | Headless, compared with stock: 3,265 window cases, 2,504 enchanting cases | Map painting, a crossbow's Multishot, Piercing and rockets, a trident's Riptide and Channeling; dragging items out of a window does not drop them |
| Other client versions | Headless bots: 50 releases from 1.8.9 to 26.4.1 join; chat, console lines, whispers, titles, named sounds and the scoreboard were read back by an independent client library on releases from 1.8.9 to 26.4.1 (2026-12-25) | No graphical run |
| Plugins | Corpus of the 80 most downloaded Paper 1.21.1 plugins, each booted alone with its dependencies (`tools/plugin-replay.ts`): last full sweep finished 79 of 80: 35 enable cleanly, 10 enable with errors, 33 do not enable, 1 stops the server starting (first measured the same day: 20, 7, 46, 7). The same host code on the JDK (`--java`, no server): 42, 12, 26. `tools/PluginScan.java`: 82.7% of their API call sites answered, 29.8% of event listeners can fire. Enabling is not the same as working; no corpus-wide behaviour check. On a real Paper 1.21.1 server folder, headless: the published Vault 1.7.3 enables and `vault-info` answers over RCON with the same four lines as Paper on HotSpot, a joined non-op is refused, and the published Simple Welcome Message greets that player (`bun tools/plugin-check.ts`, server ready in about 14 s). LuckPerms 5.5.95 enables and `lp info`, `lp creategroup staff` and `lp listgroups` answer (one run; the group list shows `default` and `staff`), and it disables cleanly at stop. A joined non-op is refused `gamemode` until LuckPerms grants it, and refused again once it is taken away (one run). Chunky 1.4.40 generates a 441-chunk square far from spawn and all 441 are in the region files after stop (one run). A local probe plugin and protocol bot saw chat, command preprocess, block break, block place, interact and move events fire and cancel, and block reads and writes change the world (one run; no Paper side-by-side). TAB 6.3.0 enables in a command-line boot; SkinsRestorer 15.12.7 enables on the built server. **Truth pack `paper` round (15 plugins, one server): nothing matches because startup never finishes in time.** Hand replay of its first session on 2026-12-25 (build host, load about 10) was still starting at 270 s, stopped there; the family check allows 110 s and the full score 20 s. Sampled stacks: Minecraft's registries for roughly the first 100 s, then Paper's mappings and LuckPerms fetching and relocating its libraries. The plugin VM interprets everything (no AOT, no kept image), so this needs compiled startup, not more Bukkit calls; what fails after startup is not yet known | No other event is raised; no item or inventory reaches a player; filling registries adds about 60 s to a server start; event item stacks carry type and count only (no item registry); SkinsRestorer's commands need server internals (`CraftServer.getServer`); Server calls MC Hyper has not built fail by name Server internals called by Spigot names still fail. Added after that sweep, on the built server: a test plugin's menu opens for a protocol bot, a click and the close reach it and it changes the open menu, and items it puts in the player's inventory stay (scratch probe, 58 s, not a graphical client); WorldEdit and WorldGuard now enable (with WorldEdit's adapter warnings; editing untested). Also reaching the protocol bot: title, subtitle, action bar, sound, tab header, a plugin-channel message, a teleport within the world and to the Nether, with the load, teleport and world-change events (96 s). Then, on the built server with scratch probes and protocol bots (no Paper side-by-side): death events change the message and drops and keep the inventory, damage after resistance reaches the listener and an arrow names its shooter; in a plugin menu a take, place, shift-click and drag move items, a cancelled click and a stack with lore stay put; WorldEdit 7.3.9 with our adapter and no override line moves and undoes a chest with its diamonds and sets and counts facing stairs; a plugin spawns mobs, cancels one spawn, cancels a hit on a zombie, turns a hit on a cow into a death with its own drops and hears a right click. The static scan is now 89.6% of call sites answered and 38.8% of listeners able to fire. Later the same day, also on the built server: two boss bars, offline-player lookups, tick rate and block data on a shield item (88 s). `--java`: 46 clean, 12 with errors, 22 not enabling; scan 90.2% of call sites. No new full sweep on the built server. Persistent data on a player: a test plugin's count and quit-time value come back after a rejoin and are in the player's file before the server stops (two-join probe on the built server, 92 s; that file not opened by stock Paper). Call sites answered are now 90.6%. Player damage (halved, cancelled, player melee with its damager), hotbar switch (refused one is undone) and respawn location events work for two protocol bots on the built server (66 s). Listeners able to fire: 43.2% (was 38.8%). Scoreboards: a sidebar, scores, a team prefix and a per-player board reach a protocol bot on the built server (58 s, packets not checked on a graphical client). PowerRanks now enables cleanly on `--java`; call sites answered 90.7%. WorldEdit 7.3.9 with its unsupported-version config line: `//set stone` on 27 blocks and `//count` answers 27; WorldGuard 7.0.12 `__global__ block-break deny` refuses a second bot's dig (80 s, two protocol bots, one run; no other WorldEdit command tried). Latest whole-corpus `--java` sweep after these: 46 clean, 13 with errors, 21 not enabling, of 80. After `libraries:`, player profiles and the per-world settings, the same `--java` sweep: 50 clean, 11 with errors, 19 not enabling, of 80 (no server behind it, so a plugin that reads the world there can report errors it would not on the built server). On the built server, one boot: libraries download from Maven Central and load, both Multiverse plugins enable, and AuraSkills still fails with a `NoSuchMethodError` on `blood-jvm` that the JDK does not raise. With `pvp=false` a player's arrow does no damage. Sign edits and chunk load and unload events reach a test plugin on the built server, and a cancelled sign edit keeps the old text (one protocol bot, 19 s; only a sign's front is stored). Listeners able to fire: 50.5% (was 43.2%); call sites answered 91.1%. Dropped items: a test plugin drops named stacks, breaks stone into cobblestone, refuses a throw and a pickup and sees a pickup, on the built server with a protocol bot (66 s, 51 s of it server start). Listeners able to fire: 52.0%; call sites answered 91.3%. Enchantments, `Registry.ENCHANTMENT` and Paper's `RegistryAccess` were failing for every plugin (registries not filled); 19 registry, tag and item-data lookups now answer on the built server (41 s, probe plugin). Player actions on the built server (one protocol bot, 49 s): potion effects, saturation, helmet, game mode by plugin and by `/gamemode` with one refused, a server command run for the player, and a kick all take effect; particles, sound, stop-sound, tab header, block preview and push packets arrive (not viewed on a graphical client). `--java` sweep after the registry fill: 49 clean of 80 (was 50; InvSee++ now logs a scheduled-task error). Listeners able to fire: 52.6%; call sites answered 91.9% (the scan had counted our packet-sending calls as missing). The published EssentialsX 2.22.1 enables, and on the built server one protocol bot gets `/sethome`, `/home`, `/setwarp`, `/warp`, `/heal`, `/fly`, `/speed`, `/exp set`, `/msg` and `/kit` to work (scratch probe, about 100 s a run, no Paper side-by-side); `/help` fails with a null error there, and `/seen` stops at the first-played date. Call sites answered: 92.0%. |
| Drop-in for real Java modpacks (`agent/` + `blood-dropin/`) | **Newest fair crowd pair (20 players, 66 mods, 300 ticks, same work on both sides, 2026-12-25), with creatures' movement and surroundings checks in: the whole server process uses 1.68x less CPU and takes 1.52x less time (one pair, load 25 to 31); recorded session repeated exactly, 5 of 5.** Three fair pairs before it: **20 players on a 66-mod server, both sides doing the same work (300 ticks, chunks within 1%, packets within 4%; two pairs, 2026-12-25): the whole server process uses 1.59x and 1.52x less CPU and takes 1.30x and 1.18x less time; start-up is 1-8% slower. Outcome identical in the recorded session, 5 of 5 ([pairs](agent/session/README.md)).** **An entity's movement step and ground check are now one Blood call each: 3.84x on real terrain without mods, recorded session repeated exactly (51,966 answered in Blood, 280 by the game); in a third fair crowd pair movement takes 1.76x less time, and the whole server 1.53x less CPU and 1.28x less time, no more than before it.** Older pairs below did not hold the work equal. **Who sees whom, the largest family of the main thread, now runs in Blood a whole sweep at a time: 28 to 30 -> 3 to 5 ms a tick in the 20-player crowd (two pairs, 2026-12-25), recorded session repeated exactly. Whole server process 1.37x and 1.05x less CPU a tick, but the two sides were sent different numbers of chunks, so that is not yet a fair total.** Before that: **20 players and 1,300 creatures in one area of a 66-mod server, normal threads, real clock, both sides at the same moment (`bench.ts ab --scenario crowd`, seven pairs, 2026-12-25): with batched packets (the last three) the whole server process uses 1.20x, 1.21x and 1.15x less CPU a tick; ticks a second 1.20x, 1.40x and 1.01x; network threads 2.0x and 2.1x less; before them 0.95-1.12x, no gain proved; start-up is 8-17% slower ([pairs](agent/session/README.md)).** Before that day's tracking fixes it was slower than plain Java. In the one-player single-thread replay: whole server process 1.00x, launch to exit 0.92x. Client and full pack not measured. Same outcome (a gate, no points); 5 of 5 kinds of work seen running in Blood by the harness, 0 of 5 for a do-nothing drop-in; in the recorded player session on a 66-mod NeoForge server (`bun agent/session.ts score`, 2026-12-25): outcome identical; terrain 1.7-1.8x, chunk save 1.8-1.9x, packet compression 1.7x, lighting 1.1-1.3x, chunk load 1.1-1.2x, biomes 1.05-1.1x, server thread 1.12-1.15x; those are the calling thread only ([session](agent/session/README.md)). One jar in `mods/` starts itself in the 43-mod ATM10 server on Java 21 and patches the tracking sweep; the server generated chunks, saved and stopped (one headless boot, no player, 2026-12-25). Fabric 1.21.1 and Forge 1.20.1 servers also start it from `mods/` and patch biome search, chunk compression, NBT and entity tracking (headless, no player). Engine library is all Blood, built for Linux and Windows x86-64; on Windows only the unit tests (36 of 36) and a Fabric start under Wine ([table](agent/README.md#what-has-been-run)). Chunk storage through the game's own `RegionFile` and NBT code with the jar added, on 290 of that world's chunks: load 292 -> 131 us (2.2x), save 1,237 -> 490 us (2.5x), content identical after 6 rewrites (wall time, load 21 on 12 threads); repeated as thread CPU time at load 117: load 227 -> 175 us (1.3x), save 1,232 -> 519 us (2.4x), content identical (`bun agent/build.ts families`). Biome search (`Climate.RTree.search`, vanilla overworld tree, thread CPU time, load 26): 3.5x in chunk order, 4.3x on unrelated points, identical biomes; the whole biome lookup 1.07x since climate sampling stays Java. Entity tracking sweep through the game's `ChunkMap.move` (1,500 seeded entities, 4 players, CPU time, load 24): 1.5x, identical packets and watcher sets; mostly Java glue, the Blood mask alone 1.1x. Block collision (new, 2026-12-25): 2.08x on real chunks, identical; about 1.3x on the scan in the crowd, 1% of the main thread. Box queries, pathfinding and block entities stay stock ([why](agent/README.md#replaced-families)). World feature placement and mod event dispatch stay stock: an exact Blood ore-vein kernel was only 1.1-1.3x on the geometry (about 4% of ore placement), and the event bus itself is 0.14% of the recording ([why](agent/README.md#replaced-families)). Client chunk meshing and render preparation stay stock too: the plain-arithmetic parts are each about 0.5% of the recording or less, and 53% of `render-draw` is inside the GL driver ([why](agent/README.md#replaced-families)). Kernels alone, against the real game's classes and JDK zlib on 200 of that world's chunks, no mismatches: inflate 2.3-3.1x, deflate 2.0-3.4x, noise 1.3-1.7x in batches of 49 or more and 0.85x at 5 (shared box, load up to 40). Light propagation (`lighting.increase`): the game's own light engine lighting 144 real chunks from nothing, thread CPU time 1,282 -> 797 us per chunk (1.61x, load 12 on 12 threads), every light nibble and changed section identical (2026-12-25). NBT chunk load and save and packet compression on 290 real chunks (CPU time, load 25, 2026-12-25): load 1.9x with a third less allocation, save 3.5x, compress 4.2x, decompress 2.1x, content identical; NBT is Java glue, not Blood ([agent/README.md](agent/README.md#replaced-families)). New terrain (density, aquifers, ore veins; CPU time, load 24): overworld 2.66x (21.7 -> 8.2 ms a chunk), nether 1.57x, identical blocks. A 66-mod NeoForge server with ATM10's terrain mods, one headless boot with every call also run stock: terrain 1,038 chunks, lighting 225 batches, 2.7 million biome searches and 3,819 chunk saves, 0 mismatches; 108 chunks and 243 light batches stayed stock (2026-12-25). | **Measured only on a shared Linux machine, on a 66-mod server with bot players.** The recorded real pack cannot be replayed: it holds timings, not inputs or outcomes. Entity ticking beyond tracking, features and meshing stay Java; no terrain or lighting on Fabric or Forge 1.20.1; Windows library never run on real Windows |
| Modpacks on `blood-jvm` | ATM10's server cut to **up to 43** of its mod jars starts the NeoForge dedicated server in about 4 minutes, ticks at **20 TPS**, answers console commands, takes a NeoForge protocol bot (45 chunks, 40 s, not kicked) and stops cleanly with its world saved. The full 468 mods reach the JDK module resolver with no failure in 60 billion bytecode steps. Forge 47.4.28 / 1.20.1 with 31 mods finishes mod loading and recipe loading (the same four recipe errors as HotSpot) and reaches `Preparing level "world"` in about 25 minutes (12-core build host; HotSpot reaches `Done` in 37 s) | With 43 jars a joining bot times out; with sixteen the server ran at 7.8 TPS just after a player joined; the server stalls for up to 10 s as a player joins; the saved world has not been reopened by stock Minecraft; no graphical client has joined; the full ATM10 has not reached a world and is far too slow (28 minutes to the end of mod construction) |
| Speed | Component benchmarks only. `blood-jvm` is 4-12x slower than HotSpot's interpreter (`-Xint`) on loops, calls, fields, allocation and most library calls (Java microbenchmark, Windows, 2026-12-24). Client boot, first 1G bytecodes of 1.21.1 on Windows (LTO build): 30.8 s -> 27.7 s with smaller Java frames, then 26.4 s -> 24.1 s on newer trunk with field accesses finished in the opcode loop, then 22.4 s -> 20.0-20.8 s with plain calls flattened into the loop (static call 216 -> 148 ns, virtual 250 -> 167, `-Xint` about 27; 21.2 -> 20.5 s after rebasing onto call-site intrinsics, compiler off on both sides, since compiled instructions are not counted). The Windows 1.21.1 client draws its first-run menu on an RTX 3070 161-181 s after launch (first loading frame 78 s; one run, `mc-client-hyper`) | Java call and dispatch cost; then compiled hot methods. Gameplay A/B against stock once stock-client play passes |
| Drop-in truth map | Real Java 21 HotSpot recording of ATM10-Core (30 flagship ATM10 mods on NeoForge 21.1.268 / MC 1.21.1, RTX 3070 / Ryzen 9 3900X, 48.1 s live window: 619 server ticks, 19,439 client frames, 21 G1GC pauses / 481 ms, 167 safepoints, 34,212 active 1 ms JFR samples) preserved in `fixtures/dropin-map/atm10-truth.json.gz`. Maps **99.99%** of active CPU/native (**100.00%** server, **100.00%** client, **98.05%** alloc) into 13 named families ([docs/dropin-map.md](docs/dropin-map.md)). Offline replay (`bun tools/dropin-map.ts --family <id>`) runs in **~0.19 s** from a clean checkout (2026-12-25) | Swap each mapped family into the Blood engine via the drop-in and measure before/after against the truth map |

Missing natives and JDK stand-ins, by pack: [docs/jvm-gaps.md](docs/jvm-gaps.md). The dated sections below are measurement history; where they disagree with this table, the table is newer.

## Active pure-Blood (`v0.0.19`) stack status

All active engineering happens in Blood (`v0.0.19`). The legacy Rust server (`crates/`) and Horizon Rust client fork are **stopped / reference-only**.

| Component | Proof class | Exact real input tested | Latest verified result (Linux build host / RTX 3070) | First remaining gap |
| --- | --- | --- | --- | --- |
| `blood-anvil/` (`.mca` + NBT + `NbtArena` + SIMD `NbtTape`) | **Real 1:1 data parity** | Real Vanilla 1.21.1 `r.0.0.mca` (`22.94 MiB`, 1,024 chunks / 24,576 sections) & Modded ATM10 `r.0.0.mca` (`30.88 MiB`, 1,024 chunks / 24,576 sections) | Bit-for-bit 6-field checksum match (`chunks=1024`, `sumX=15872`, `sumZ=15872`, `sumDv=4049920`, `sections=24576`), `BLOOD_RT_SCRUB=1` **29/29 tests**, 0 lint findings. ATM10 `mca_tape` 8T median **9.54 ms** (**3.24 GB/s**), `raw_tape` 8T **1.94 ms** (**15.91 GB/s**); Vanilla `mca_tape` 8T **10.35 ms** (**2.22 GB/s**). Binary **605.8 KB** | Multi-era pre-1.21 chunk schema support (`1.12.2`, `1.20.1`) and block-entity round-trip audit under live modded edits |
| `blood-server/` (`mchyper-blood`, 1.21.1 protocol 767) | **Partial live slice** (real `.mca` boot + `blood-client/` + protocol bots; **not yet stock desktop client**) | Real Vanilla 1.21.1 `r.0.0.mca` (`--world`, 9–25 disk chunks, 236,044 non-air blocks, 45 Vanilla states); synthetic procedural chunks for multi-region streaming & bot stress | `BLOOD_RT_SCRUB=1 blood test --release` **26/26 passed** (incl. `pkg/verify` DPOR region-lock proofs), 0 lint findings. Real `r.0.0.mca` boot **22 ms** load / **98 ms** boot-to-join (`tools/client-probe.ts`), atomic `.mca` save **0–1 ms** per dirty region across `SIGTERM` restart. Binary **1.16 MiB**. *(Note: 50-bot / 1,000-mob 20 TPS `2.47 ms` MSPT run is a protocol-bot + simplified SoA mob slice, not stock Minecraft AI/physics parity.)* **Drop-in folder slice (`--pack` / run inside the folder, disposable copies, protocol bot):** real Vanilla 1.21.1 folder ready in **<1 s** (289 chunks, 70 mobs, ~69 MiB peak RSS); 7 real plugin JARs (EssentialsX + Spawn 2.22.1, LuckPerms 5.5.95, Chunky 1.4.40, ViaVersion, FancyNpcs, FancyHolograms) listed and ordered, **no plugin code runs**; real Forge 1.20.1 folder refused by world version, unchanged; a folder with mods is refused at once (compiling ATM10's mods for a server that does not run them took 242 s and 27 GB, then failed with `arena_out_of_memory`). | Real unmodified Vanilla 1.21.1 desktop client join + block break/place + stock world reopen; wiring `blood-jvm/` + `blood-mod-aot/` into the live tick loop; plugin bytecode execution; running mods (only `blood-jvm run-pack` does) |
| `blood-mixin/` (JVMS §4 classfile writer + SpongePowered `@Mixin` / MixinExtras / refmap / AW / AT weaver + tolerant JAR reader + Quilt `quilt.mod.json` + JarJar `META-INF/jarjar/*.jar`) | **Real 1:1 classfile round-trip & verified woven bytecode (`javap -v` + `java -Xverify:all`)** | Real MC 26.3 `26.3-client.jar` + unmodified `sodium-fabric-0.9.3+mc26.3.jar` + `nvidium-0.4.4-beta8-26.3.jar`; real **468/468-mod ATM10 (`atm10-8.7`, incl. duplicate-entry `ars_nouveau-1.21.1-5.14.0.jar` and 54 `META-INF/jarjar/*.jar` mods)** -> MC 1.21.1 SRG server JAR; real `ferritecore` / `lithium` / `waystones` refmaps; real `javac 25` Phase 2/3 MixinExtras + `@Expression` + `@Local` + MC 26.3 `Mth` suites | `BLOOD_RT_SCRUB=1 blood test -k "mixin." --release` **12/12 passed** (incl. `quilt_mod_json_and_jarjar_mixin_discovery`), 0 lint findings. **23,649/23,649** lossless byte-exact round-trip (`diff=0`). Tolerant `JarArchive` (strict `pkg/zip` fast path + bounded central-directory fallback with last-entry-wins dedup, ZIP64, and CRC-32 checks) loads **468/468 (100%)** ATM10 JARs, and now recurses into both `META-INF/jars/*.jar` and NeoForge/Forge `META-INF/jarjar/*.jar` plus Quilt `quilt.mod.json`. Full refmap JSON remapping, `@Inject` (`HEAD`/`RETURN`/`TAIL`/`INVOKE`/`FIELD`), `@Redirect`, `@ModifyVariable`, `@ModifyArg`, `@ModifyArgs`, `@ModifyConstant`, `@ModifyReturnValue`, `@WrapOperation` (`INVOKE`/`FIELD`/`NEW` nested-stack/`INSTANCEOF`/`CONSTANT`), `@ModifyExpressionValue` (`INVOKE`/`FIELD`/`CONSTANT`/`NEW`/`MIXINEXTRAS:EXPRESSION` with `@Expression`+`@Definition`), `@WrapWithCondition`, `@WrapMethod`, `@ModifyReceiver`, `@Local`/`LocalCapture`, `@Overwrite`, `@Accessor`, `@Invoker`, AW/AT, and frame-safe `StackMapTable` synthesis. Sodium + Nvidium -> MC 26.3: **383/383 `javap -v` pass (`0` fails, `334.2 ms`, 261 mixins applied: `wrap_op=53`, `modify_expr=10`, `wrap_cond=12`, `wrap_method=4`, `locals_captured=43`, MixinExtras queue `78 -> 3 -> 0`)**. 468/468 ATM10 -> MC 1.21.1 SRG server (with `META-INF/jarjar/*.jar` recursion): **1,098 emitted classes (`+15`, `errors=0`, `2.50 s` total: `mod_load=1.64 s`, `weave_and_emit=851 ms`), `1,720` mixins applied (`+94`: `wrap_op=232`, `modify_expr=63`, `wrap_cond=6`, `wrap_method=38`, `modify_recv=6`, `modify_const=24`, `locals_captured=194`, `569` `StackMapTable`s, `3,264` AT/AW rules applied, `311` refmap remaps, MixinExtras queue `433 -> 12 -> 0`)**. *(Prior `1,083/1,083` passed `javap -v` 100%; new JarJar classes pass self-reparse with `0` errors.)* Phase 2 + Phase 3 MixinExtras woven bytecode passes **`java -Xverify:all` 100%**. Binary **1.7 MiB** | Rare non-MixinExtras `@At` targets (`inject_other_at=24`, `redirect=11` on ATM10) |
| `blood-jvm/` (JVMS §4 loader, lazy JAR/JMOD `ClassPathIndex` + nested `META-INF/jars/*.jar` & `META-INF/jarjar/*.jar` + bundler `versions.list`/`libraries.list` + Multi-Release JAR `<=21` + `module-info.class` `provides` + lazy resource index, cross-loader `loader_bootstrap.blood` for NeoForge/Forge/Fabric/Quilt/Vanilla, version-agnostic `--pack` runner with `--trace-exceptions` / `--profile-ops`, `<clinit>`, `invokedynamic`, full `java.lang.invoke` `MethodHandles`/`Lookup`/`MethodHandle`/`VarHandle`/`MethodType`/`LambdaMetafactory`, O(1) hash-bucketed `HashMapData` with virtual `hashCode()`/`equals(Object)` dispatch, POSIX NIO/IO/Net + special-device `/dev/*` + `/proc/mounts` `mntent` + off-heap/atomic `Unsafe` + reflection `jdk_reflect.blood` + manifest-backed `Class.getPackage()` + `Atomic*` callback ops + `VMManagementImpl` + JPMS `Module` VM boundaries, live hybrid `dlopen`/`VmHostCtx` AOT + cached in-process `blood-mixin` weaving) | **Real 1:1 bytecode, live woven hybrid AOT & multi-pack real bootstrap** | Real **468-mod ATM10 (`NeoForge 21.1.268 / MC 1.21.1`)**, **31-mod Forge 1.20.1 (`Forge 47.4.28`)**, and **Vanilla 1.21.1** read-only server packs + real OpenJDK 21 `.jmod`s (`69` modules); real MC 26.3 server + nested `joml`; real `sodium`/`lithium`/`ferritecore`/`waystones` composite `.so` | `blood test -k "jvm."` **22/22 passed** (incl. new `batch_c_hashmap_virtual_keys_string_ci_and_getbytes`; `derived-audit.ts` ratchet: **2825 <= 2825**, `0` concrete smells, **144** `@derived` units). **Batch C version-agnostic `run-pack --pack <DIR>` (`--release --no-weave`, zero hardcoded MC versions/mod names/game stubs):** **Vanilla 1.21.1 (`--entry net/minecraft/server/Main`)** fixed the inner `NullPointerException` root cause (`HashMap` missed virtual `Provider$ServiceKey` `hashCode`/`equals`, so `MessageDigest.getInstance("MD5")` failed and aborted `ad.<clinit>()` before setting `ad.c`); now runs **976 classes** (`352` server + `624` `.jmod`), **355 `<clinit>`s**, **4,934,822 ops (-46% vs Batch A's 9.12M)**, `451` indy, `2,350` lambdas, `122,329` natives in **492.0 ms exec (812.7 ms total)** — clearing `MD5`, `Hashing$Md5Holder`, `dzn`, `ayo`, `ad.<clinit>()` (`Util.<clinit>()`), `VMManagementImpl.<clinit>`, and `ManagementFactoryHelper.<clinit>` to `ArrayList.trimToSize()` in `PlatformMBeanProviderImpl.init()`. **ATM10 (468 mods)** indexes **807 archives**, **214,425 classes**, **801 services** (`-42` duplicate JPMS/META-INF/services entries incl. `MixinLaunchPluginLegacy`) in **1.29 s** and executes **771 classes (`+162`, `141` lib `3.07×` + `630` `.jmod`)**, **285 `<clinit>`s (`+57`)**, **277,889,231 ops**, `5,913` indy, `19,146` lambdas (`10.08 s` exec / `11.39 s` total) — clearing `ModuleLayerHandler`, `LaunchServiceHandler`, `TransformStore`, `TransformationServicesHandler`, `SLF4JFixerLaunchPluginService`, `RuntimeDistCleaner`, `RuntimeEnumExtender`, `AccessTransformerService`, `MixinLaunchPlugin`, and `LaunchPluginHandler`'s `Collectors.toMap` to `ServiceLoaderUtils.fileNameFor` -> `Configuration.findModule(null)`. **Forge 1.20.1 (31 mods)** indexes **195 archives**, **65,965 classes**, **209 services** in **288.0 ms** and executes **806 classes (`+284`, `26` lib + `780` `.jmod`)**, **307 `<clinit>`s (`+112`)**, **38,911,355 ops** in **2.25 s exec (2.55 s total)** — clearing `SecureJar.from` step budget, `String$CaseInsensitiveComparator.compare`, `DisabledAlgorithmConstraints`, `SimpleConsoleLogger`, `Enum.valueOf`, `SHA384`, `Signature.Delegate`, `ICU4J NormalizerImpl`, and `String.getBytes([BIB)V` to `String.<init>([BB)V` in `X500Name.getRFC2253CanonicalName()`. Synthetic Quilt pack, `META-INF/jarjar/*.jar` + `metadata.json`, bundler lists, and Multi-Release JAR (`<=21`) verified by unit tests. Woven AOT `hotWovenLoop(5M)` **19.55–21.03 ms** vs C2 `20.27 ms` (cold `26.29 ms` vs HotSpot `1,057.72 ms`, **40.2× faster**). | Vanilla 1.21.1 (2026-12-24, OVH load 8–14, `run-pack` on a world made by stock HotSpot): port open and `Preparing level "world"` after about 10 minutes; **no `Done`** after about 10 more, and a status ping got no answer in 90 s (stock: `Done` in 29 s, probe joins in 16 s); ATM10: `ServiceLoaderUtils.fileNameFor` (`Module.getName()` null) & `ZipFileSystem.initCEN()` (`218.3M / 276.5M` = `79%` of ops); Forge 1.20.1: `String.<init>([BB)V` in `X500Name.getRFC2253CanonicalName()`; live Fabric/Quilt server pack boot unverified end-to-end |
| `blood-mod-aot/` (composite-modpack-hash `weave-and-aot` pipeline: in-memory `blood-mixin` -> sharded native Blood AOT + `VmHostCtx`/`ObjRef` + `try/catch` + `synchronized`) | **Real 1:1 woven bytecode parity & multi-mod `.so` build** | Real unmodified MC 26.3 `minecraft-extracted_server.jar` & `26.3-client.jar` (woven with Sodium+Nvidium, plus 3-mod pack `ferritecore`+`lithium`+`waystones`) and 5 real unmodified Fabric mods (`ferritecore`, `lithium`, `waystones`, `sodium`, `fabric-api`) | `BLOOD_RT_SCRUB=1 blood test --release` **6/6 passed** (30/30 workspace), 0 lint findings. Unified `weave-and-aot` (`blood-mod-aot-v4.1`, unified static-field host bridge + tolerant `mixin.JarArchive` reader) runs `blood-mixin` in-memory, persists `<cache>/<key>/woven/*.class`, and lowers+compiles sharded `libmod_native.so`: Sodium+Nvidium -> MC 26.3 `net/minecraft/util/` **13,017/13,951 (93.3%, 99.57% concrete, 534 shards, `1.35 s` emit)** and full `26.3-client.jar` **101,574/105,854 (96.0%, 2,117 shards, 383 woven classes)**; 3-mod (`ferritecore`+`lithium`+`waystones`) + MC 26.3 **3,479/3,739 (93.0%, 99.46% concrete, 144 shards, 4.4 MB `.so`, 18.68 s cold / `3.28 ms` warm hit)**; Phase 3 MixinExtras+Stream+Reflect target **26 syms, `0.471 ms` warm hit**. Binary **3.5 MiB** | Expanding live modpack AOT execution coverage inside `blood-server/` |
| `mc-client-hyper/blood-client/` (pure Blood + thin `wgpu-native` C shim) | **Partial live slice** (real 1.21.1 `.mca` + real `1.21.1/client.jar` textures + live `mchyper-blood` multiplayer; **not yet stock server cross-join**) | Real Vanilla 1.21.1 `client.jar` (`31/31` block/Steve PNG tiles) + live 25-chunk real Vanilla 1.21.1 Overworld served by `mchyper-blood --world` | `BLOOD_RT_SCRUB=1 blood test` **16/16 passed**, 0 lint findings. Live 25-chunk real Vanilla world meshed in **19.98 ms** (`46,024` greedy quads), live DDA break/place synced to remote peer, **0.255 ms/frame** (1080p, RTX 3070, 60-frame bench, 12/25 frustum-culled chunks). Binary **1.96 MiB** Win / **1.89 MiB** Linux | Joining a real unmodified Vanilla 1.21.1 server, full block-model/item/GUI parity, and modded client asset/code loading |

## Door two: the pack's mods on the Blood server (2026-12-25)

**Unchecked builder's self-test: 50 of 140** (`bun door-two/score.ts`: Fabric 50 of 71, NeoForge 0 of 69, refused). On the Fabric pack all 50 mods start inside the Blood server, their 44 blocks and 55 items are in the Blood world, and the recorded packet player joins through the mods' own code, then places, opens, uses and removes a Waystone. The mods' recipes are in the Blood engine's own book, and a player's recipe and command lists match Java's byte for byte. **The locked recording, one round of it** (`bun truth-pack/server/score.ts --door-two fabric-few`, a quick check and not the score): the small Fabric pack matches 10 of 16, and while it plays 0.4% of the processor time is the Blood server's own; 14.2% is compiled Java and 85.4% the Blood JVM working for it. Since that run (2026-12-26, not yet scored again: the build machine was too busy to finish a run in time) mods' blocks tick, their own item data is kept, and, with stock's limit on how far a player may move at once, which is not in yet (the old clients' recordings answer a respawn from another world's spawn, a jump the limit refuses), by hand (18 of 19 features, the builder's own run, not a score) the same comparison finds one difference left, a chest lid told open once too often. Its times are stock's five ticks; the scorer lets the four it allows be used up by the step before. Starting costs 55 processor seconds (Java: 81), nearly all in that layer. No stock client has joined. [What is missing](door-two/README.md#what-works-and-what-is-missing).

## The fallback: Mojang's server on `blood-jvm`, a Fabric pack (2026-12-25)

Not door two: this is Minecraft's own Java server code run by our VM with a JDK's class files. None of the Blood server is in it. The session is one scripted packet player, compared only where three Java runs agree.

Input: Minecraft 1.21.1, Fabric Loader 0.20.1 and seven unmodified mod jars from the pack folder: Fabric API 0.116.18, Waystones 21.1.47, Balm 21.0.67, Clumps 19.0.0.1, FerriteCore 7.0.3, Let Me Despawn 1.26.11.1 and Almanac 1.26.11.1.

| Check | Result |
| --- | --- |
| Woven at install | 287 mixin classes into 414 game and mod classes, no hook left unwoven and none given an empty argument; Java's verifier accepts all 414 |
| Compiled at install | 313,355 methods to x86-64 code, 3 left to the interpreter; 627 MB, 13-30 s |
| Processes | one, the VM; no `java`, no child, no Java library mapped |
| What ran | 25,968 methods from the installed code, 3,993 of them in woven classes, 270 of them mod hooks; 111 of the image's methods started in the interpreter |
| Recorded session | 66 of 71 recorded features match (`bun door-two/score.ts fabric --fallback`); not: 104 methods start interpreted, a start costs 136 processor seconds against 81 for Java, two of 84 chunks differ, one stray player packet, image over 200 MB |
| Stop | clean, every chunk saved, exit code 0 |

The session was recorded three times on real Java 21; what the three agree on is what the replay has to match. The steps give, place, use and break a waystone, merge experience orbs and hand them out, let a zombie pick up a sword and stay able to despawn, ask for Fabric API's tags, and run water, sand and a chest. Left out: the clock, wandering animals, and terrain away from the platform the script works on, because Java's own runs differ there. A chunk that was never sent need not be taken back. Java ran with its flight recorder off, since the `/jfr` command only exists with it on.

What it is not: the server code is the pack's own Minecraft, not `blood-server/`; the compiler is `blood-jvm`'s, run at install, not `blood-mod-aot`. Only Fabric 1.21.1 on x86-64 Linux has been tried. No stock client has joined and the saved world has not been reopened by stock. It is slow: about 2.5 minutes from start to playable on a busy 12-core machine, most of it block shapes and the biome search for strongholds, and one replay fell 33 s behind. The game's hardware report for crash logs is incomplete, because the VM loads no native libraries.

## Graphical client on `blood-jvm` (2026-12-25, shared Linux host, Xvfb, software rendering)

Run by [mc-client-hyper](https://github.com/Noisemaker111/mc-client-hyper/blob/main/blood-client-runtime/README.md) with the unmodified 1.21.1 and 26.3 `client.jar`. On Windows (RTX 3070) the 1.21.1 client joins `mchyper-blood`; placing, breaking, walking and the F3 readout match real Java on the same server, at 1-2 fps against 60 and about 3.0 GB of process memory against 1.1 GB (2026-12-24). UDP and multicast work on Windows. It does not stay joined to the stock server, which allows 15 s after finish-configuration: `Blocks.rebuildCache` alone takes about 18 s in the client. On Windows 26.3 reaches its title screen with the panorama on the RTX 3070 (2026-12-24); it has not entered a world (2026-12-25: its integrated server reached 38% of spawn preparation, then the client quit). The VM now reads archive entries on demand instead of keeping whole JARs (190-230 MB in a 26.3 client); total memory in a world has not been re-measured. Boot is CPU-bound on one core: in the first 45-55 s of a 1.21.1 or 26.3 boot, compiled Java code is 26-30% of main-thread samples, calls into and out of it 17-19%, native dispatch 8-11%, the interpreter 8%, garbage collection 3-5%, class and JAR parsing under 1% (2026-12-25, `--opt 2` build). Neither version boots in under 2 minutes. Binding `Objects.hashCode`, `Record.<init>`, `Short.reverseBytes` and `Unsafe.getByte`/`getShort` at their call sites took a 100M-bytecode slice of the 1.21.1 boot from 16.31 s to 15.96 s (three runs each, about 2%).

- **Reached:** the real title screen and Create New World on both, and the integrated server starts. No world was generated: 26.3 was still placing stronghold rings after about 30 minutes; the 1.21.1 run was stopped after about 6.
- **Boot:** first menu about 700 s (1.21.1) and 376 s (26.3) at `5d5c6e311`, two clients side by side under load. Upper bounds, not a benchmark.
- **VM gaps it shows:** every Java thread shares one OS thread, so world generation runs on one core; `Class.getSigners()` does not return the client jar's signers, so the title screen reads "(Modded)".
- **Fixed:** `String(ascii, hibyte[, offset, count])` returned an empty string, which emptied LWJGL's `memASCII`. Multicast sockets (`Net.getInterface6` and its family), which the server list uses to find LAN games, stopped the client; they now match HotSpot on Linux (Windows: compiled, not run).

## Refract and workstation windows (2026-12-24, headless bots, no graphical client)

| What | Exact real input | Result | First remaining gap |
| --- | --- | --- | --- |
| Client releases on one port | 1.8.9–26.4.1 protocol bots (2026-12-24, Contabo) | 50 / 50 releases pass `mchyper.cjs` (join, blocks, 897+ placements, windows, crafting), `parity.cjs` (entity, sound, recipe ids) and `items.cjs` | no graphical client run |
| Item data, books, villager trading, anvil naming | MC Hyper server, `items.cjs` on all 50 releases | 50 / 50; before this, trading failed for every client but 1.21.1's format, a patterned shield was lost on 1.21.3 and pot sherds on 26.3 | trades carrying item data are not exercised |
| Block windows and crafting | stock 1.21.1 server, same clicks | 3,265 / 3,265 window cases | written books |
| Cartography on saved maps | stock 1.21.1 server, same world maps | 27 / 27 uses, 17 / 17 saved files | exploring paints no map |
| Enchanting table | stock 1.21.1 server, same seeds (2026-12-24, not rerun since item components) | 2,504 / 2,504 offers and results | — |

## Blood JVM edit loop (2026-12-24, OVH 8-core, load 11–18 with live ARK servers)

| What | Exact input | Before | After |
|---|---|---:|---:|
| First 300M bytecode ops of a Vanilla 1.21.1 boot (`--max-steps 300000000`), CPU seconds, 2 runs each | Mojang 1.21.1 server, OpenJDK 21 `.jmod`s | 26.7 / 25.8 s | 13.3 / 13.2 s |
| Whole Vanilla 1.21.1 boot to its blocker, CPU seconds (same class count and blocker) | same, one run after; "before" is two earlier runs | 604 / 622 s | 469 s |
| `conformance/run.sh` wall time | 12 cases against HotSpot | over 25 min, killed (old every-safepoint script, one case at a time) | 27.6 s at load 38 |

Subtype checks are cached per class and target. Before, they were 45% of early boot. `run-pack` that stops on a missing JDK native now also lists every native on that class.

`cd blood-jvm && blood test` runs 141 tests in about 2 minutes after a one-line edit. A run that goes far past that is usually not running tests: `blood` 0.0.19 loops forever, instead of reporting, when `blood-jvm` has a type error. `blood check` reports the same error in about 35 s.

A cold boot still interprets from op 0. There is no VM checkpoint: Java frames live on the native stack, so a snapshot cannot be resumed by a rebuilt binary.

Compiled methods now call each other without returning to the interpreter (2026-12-25, OVH, load 18-21, one run each, ns per iteration; "loops only" is the commit before):

| Loop | Interpreter only | Loops only | With compiled calls |
|---|---|---|---|
| static call | 450 | 355 | 48 |
| virtual call | 492 | 418 | 44 |
| interface call | 736 | 658 | 53 |
| instance field | 198 | 33 | 19 |
| array element | 296 | 81 | 30 |

The host was heavily loaded, so compare within a row only.

Hot loops are compiled to x86-64 (2026-12-24, OVH, load 9-11, Java loops of 2M iterations, ns per iteration, two alternating runs each; "off" is the same build with compiling switched off):

| Loop | Off | Compiled |
|---|---|---|
| int/long arithmetic | 98 / 101 | 15 / 14 |
| instance field `+=` | 67 / 79 | 13 / 12 |
| array element `+=` | 99 / 96 | 48 / 48 |
| static call | 220 / 203 | 179 / 214 |
| virtual call | 237 / 235 | 153 / 235 |
| interface call | 339 / 318 | 391 / 351 |
| `new` | 309 / 295 | 433 / 282 |

Calls and `new` still run in the interpreter; their differences are host noise. HotSpot `-Xint` took 8-12 ns for the arithmetic, field and array loops.

Vanilla 1.21.1 boot, one run each: compiled loops reached 4,509 loaded classes in 32 CPU seconds; with compiling off the same point is about 40 (interpolated from runs that stopped at 4,406 and 4,588 classes). The boot still does not reach `Done` in minutes.

Vanilla 1.21.1 full boot on `6c7d826` (2026-12-24/25, OVH, load 9-13, one run, world made by stock HotSpot): port open and `Preparing level "world"` 4 min 9 s after launch (before: about 10 minutes). **No `Done`**: stopped at 17 minutes, with worker threads still searching biomes from `MultiNoiseBiomeSource` while the main thread waited in the `ServerLevel` constructor (thread dumps; very likely stronghold placement). That work is deep chains of small interface calls, which compiled loops do not speed up. Stock HotSpot reaches `Done` in 29 s.

Compiling DataFixerUpper with `blood-mod-aot` during boot was tried and is not wired in: 3,739 methods loaded, the same 2,703 classes, and 21.8 CPU seconds against 15.6 without it (one run each). All but 49 of the compiled methods call back into the VM.

Object creation and `Object.<init>` are looked up once per call site (2026-12-24, OVH, load 15, one run each): `new` in a loop 1,558 → 357 ns, first 400M ops of the boot 17.4 → 16.0 CPU seconds.

The boot cannot reach `Done` fast enough by interpreting. Stock HotSpot with `-Xint` (its interpreter, no compiler) on the same world and host was still at `Preparing level` when the 280 s run ended, and `blood-jvm` costs several times more per operation than `-Xint` (static calls about 8x, `new` 8x). Getting a cold boot under 5 minutes needs compiled code in `blood-jvm`. A profile-guided build without link-time optimisation gave 7%; with both, not measured here.

Known gap: a class in the default package named like a primitive descriptor (`B`, `I`, `J`…) is taken for that primitive. No 1.21.1 server class has such a name.

Bytecode is no longer copied on every call (2026-12-24, OVH, load 13+): the first 400M ops of the same boot took 16.5 / 15.3 CPU seconds against 17.6 / 17.3 before, two alternating runs each.

Compiled type checks (`checkcast`/`instanceof`) followed: 13/13 conformance and 23/23 unit tests compiling from the first call.

Vanilla 1.21.1 boot, compiled calls and type checks against compiled code off, side by side on one host (load 15–20), CPU seconds: advancements loaded 171 vs 281; `Preparing level` 226 vs 391 (8m14 vs 13m06 wall). The compiled run was stopped at 20 minutes (648 CPU s) still preparing the world, with no `Done`. Sampling that phase, 81% of exits from compiled code were one `Math.max(long, long)` call in the biome search; `Math` `max`/`min`/`abs`/`sqrt` now run in place (13/13, 23/23). The next boot (another load, 9–15) reached `Preparing level` at 3m05 (158 CPU s) and, for the first time, `Preparing start region` at 18m47 (702 CPU s), then 2% of spawn when stopped at 20 minutes. No `Done`.

Fix after that boot: compiled code that paused for a reference or link could not resume at an instruction whose native run was short, so every such pause threw the whole compiled stack back to the interpreter (every call of the biome search's distance lambda did). Those entries are now resume-only instead of dropped (13/13, 23/23). Its boot (load 12–14, one run) reached `Preparing level` at 188 CPU s and `Preparing start region` at 678 CPU s (16m10), against 158 and 702 for the boot before the fix: 490 vs 544 CPU s in world preparation, within what load differences can explain. Still no `Done` in 20 minutes.

A sampled profile of world preparation after these fixes (bj with symbols, one boot, about 26,600 samples): 80% in compiled code itself, 5.5% filling the reference table, about 14% in the rest of the VM. Exits are no longer the main cost; the code the templates emit is.

First change for that: compiled code copies a 16-byte value as two 8-byte halves, so it no longer stalls reading what it just wrote in two pieces. `Bench`, five alternating rounds, median ns/op before → after: static call 26 → 22, virtual 25 → 26, interface 39 → 36, field 13 → 11, static field 12 → 9, array 16 → 13. 13/13 conformance, 23/23 unit tests. Its boot (one run, load ~10–14) reached `Preparing level` at 190 CPU s and `Preparing start region` at 605 CPU s (15m11): 415 CPU s of world preparation against 490 for the previous build. Still no `Done` in 20 minutes.

Then arithmetic reads locals directly (`load; load; op` no longer copies both onto the operand stack first): a double-math loop with small calls (five alternating rounds) went from a median 144 to 133 ns per iteration; `Bench` showed no change beyond its noise. 13/13 conformance (with a new case over every type and operation), 23/23 unit tests. Peephole steps like this are worth percents; getting near HotSpot needs values kept in registers across instructions and inlined calls, which is not started.

How far threads alone can go: stock HotSpot on the same server and host (load ~15, one run each) took 49.6 s from launch to `Done` on 8 CPUs (72 CPU s) and 95.9 s pinned to 1 CPU (62.5 CPU s), about 2x from cores. The busy host may understate it.

Register compiler, first wave (2026-12-25, OVH 8-core, load 8-12 with other jobs): hot methods now compile with values kept in registers (`jit_types.blood`, `jit_regs.blood`, `jit_regs_ops.blood`) instead of one template per instruction; calls, fields, arrays and type checks still run the baseline's templates on the interpreter's slots, and every exit writes registers back with their tags. Three alternating rounds against the trunk build before it:

| What | Trunk | Register compiler |
|---|---|---|
| double-math loop with small static calls, ns per iteration | 215 / 179 / 109 | 110 / 82 / 65 |
| `Bench` arith, ns/op | 14 / 12 / 12 | 1 / 2 / 1 |
| `Bench` static / virtual / interface call | 17-21 / 18-23 / 24-35 | 10-11 / 13-18 / 18-27 |
| `Bench` field / static field / array | 9-13 / 6-7 / 13 | 5-8 / 5 / 5-9 |
| `Blocks.rebuildCache` (real 1.21.1 server jar, after `Bootstrap.bootStrap`), seconds per pass, one run each side by side | 41.4 / 37.2 / 45.2 | 43.6 / 43.4 / 46.8 |

Second wave, inlining (same day, load 15-22): small hot callees with no calls of their own are compiled into their callers, and a method compiled before its callees were hot is compiled again. Three alternating rounds against the same trunk build: double-math loop 118-153 → 22-29 ns per iteration; `Bench` static call 22-25 → 3-6 ns, virtual 20-44 → 6-9 ns; interface calls through a lambda are not inlined (27-37 ns); field, static field and array as in the first wave. 14/14 conformance runs and 23/23 unit tests with compiling forced on the first call.

Then inlining goes up to three levels (a callee's own calls are inlined when all of them can be), and only a callee whose calls are all inlinable in turn makes its caller compile again; without that check, cold calls such as `StringBuilder.append` after a loop used up both recompiles and `Bench`'s virtual call fell back to 15-21 ns. Minimum of five alternating runs, load 12-21: `Bench` interface call through a lambda 20-25 ns against 25-27 before, which is within this host's noise; other rows unchanged. 14/14 conformance runs and 23/23 unit tests with compiling forced on the first call.

Counting every exit from compiled code in `Blocks.rebuildCache` shows where its 36-45 s go: about 130 million exits to the interpreter per pass, mostly returns to interpreted callers, calls that are not linked, and allocation (`new`). Cutting those is the next step; register code alone does not move it.

Third wave, staying in compiled code (load 8-12, one run each side by side, `Blocks.rebuildCache` probe with two passes): allocation, object array stores, string constants, type checks a site has answered and host-answered calls run on compiled code's slots without taking its frames apart; sites with more than four receiver classes use ways all sites share; a site that has seen a second receiver class is called instead of inlined, and a method whose inlined code keeps leaving is compiled again.

| What | Second wave | Third wave |
|---|---|---|
| `Bootstrap.bootStrap`, s | 156 | 137 |
| `Blocks.rebuildCache`, s per pass | 61.6 / 50.5 | 50.3 / 45.4 |
| whole run, CPU s | 204 | 173 |
| `Bench` new, ns (minimum of five) | 274 (load ~20) | 147 |

`Bench` otherwise: arith 1, static 3, virtual 6, interface 19, field 5, static field 5, array 5 ns. 14/14 conformance runs (a new case calls seven receiver classes through one virtual and one interface site) and 23/23 unit tests with compiling forced on the first call. HotSpot's 0.43-0.74 s per pass is still about 100 times away: the exits left are calls through method handles and lambdas, natives, and calls on the VM's own string, map and box objects.

HotSpot runs the same `rebuildCache` in 0.43-0.74 s per pass. That routine is not bound by arithmetic: the register compiler does not speed it up. 13/13 conformance programs (14 runs, a new case over NaN compares, long and double stack shuffles, saturating casts and division edges) and 23/23 unit tests match with compiling forced on the first call.

## Blood JVM: compiled frames stay through calls, lambdas made at their sites (2026-12-25, OVH 8-core, load 7-14)

Fourth wave. A call compiled code cannot make itself (a native, a call site the VM resolves, `invokedynamic`, a field, static, allocation or type check that has to load or initialize a class) no longer turns every compiled frame under it back into an interpreted one: the interpreter's own step runs it on the compiled slots, a compiled callee is entered with a call record (its return is a jump back), and the code goes on at the next instruction. A `LambdaMetafactory` site makes its lambda itself after its first run, instead of four method handle frames and `Unsafe.allocateInstance`. `Integer`/`Long` `numberOfTrailingZeros`, `numberOfLeadingZeros` and `bitCount` are single instructions.

The probe is now `blood-jvm/bench/blocks-cache.sh` (real 1.21.1 jar, under two minutes): it initializes only `Blocks`, which registers every block and builds the cache of all 26,684 states (the work `rebuildCache` repeats), and reports CPU seconds per window of states. The old probe ran all of `Bootstrap.bootStrap` first, over two minutes on its own. Both builds ran at once on one host, three rounds, trunk `2ced661` against this wave:

| CPU seconds | Trunk | This wave |
|---|---:|---:|
| `Blocks` init, all 26,684 states cached | 79.6 / 82.8 / 78.1 | 64.6 / 66.2 / 63.0 |
| states 3k-11k | 17.0 / 18.8 / 17.1 | 13.4 / 15.3 / 13.5 |
| states 11k-15k | 6.7 / 6.6 / 7.4 | 5.8 / 5.3 / 5.2 |
| states 15k-21k | 11.2 / 10.9 / 11.4 | 8.4 / 9.0 / 8.3 |

HotSpot on the same probe: all states cached by 16.5 CPU seconds (with its compiler threads; 7-9 s wall), states 15k-21k in 0.6 CPU s, `rebuildCache` 0.5-1.1 s per pass. One `rebuildCache` pass after `Blocks` on this wave took 30.9 s at load 7 (no trunk pass fitted under two minutes). The first step alone, interpreter steps for every leftover call without entering compiled callees, measured no faster: each call still ended in a frame of its own whose return left compiled code. 14/14 conformance runs (new cases: calls left to the VM three compiled frames deep, with stack traces, caller-sensitive lookups and exceptions caught at each depth; lambdas capturing every kind of value and the one object a lambda without captures is; bit counts at their edges) and 22/23 unit tests with compiling forced on the first call; the one failure, `batch_c_hashmap_virtual_keys_string_ci_and_getbytes`, fails on trunk too.

Still leaving compiled code most: returns into frames the interpreter runs (callers that are cold, natives' callbacks), `checkcast` and calls on the VM's own objects (classes, strings, host collections are not in the compiled code's reference table), virtual sites bound to a host body whose receiver overrides it (`HashMap.hash` on enum keys), var handle guards, and natives answered by name matching. In a sampled profile of trunk, compiled code itself was about a third of `rebuildCache`'s time and the VM handling exits the rest.

## Blood JVM: field and array access on registers (2026-12-25, OVH 8-core, load 3-6)

First step of the object layout ([docs/object-layout.md](docs/object-layout.md)): `getfield`, `putfield`, array loads, stores and `arraylength` no longer go through the interpreter's slots. Two alternating rounds of `bench/operations.sh`, ns, before / after: field read 3.87, 3.50 / 2.07, 2.05 (HotSpot 0.65); field write 2.24, 2.65 / 1.46, 1.43; array read 4.30, 4.25 / 2.18, 2.19. The Blocks probe, one round with both builds at once: 37.3 / 33.8 CPU s to the end, 1,047 / 1,032 MB. 14/14 conformance compiling on the first call, 23/23 unit tests.

## Blood JVM: native calls with arguments in registers (2026-12-25, OVH 8-core, load 6-8)

Compiled code spent 57% of its time in the calls it could not inline (36.8 ns each, 457 million on the probe). They are now real `call`/`ret` with arguments in registers ([docs/compiled-calls.md](docs/compiled-calls.md), with the per-operation costs measured before choosing). Trunk `28273af` against this change, both at once on the `Blocks` probe:

| Round | `Blocks` init, CPU s | one `rebuildCache` pass, wall s |
|---:|---:|---:|
| 1 | 36.8 → 26.5 | 15.1 → 10.4 |
| 2 (profiled) | 36.4 → 25.4 | 18.5 → 11.2 |
| 3 | 38.1 → 26.7 | over 18 (cut off) → 11.9 |

In the profiled round compiled code took 28.3 → 13.2 CPU s of 53.5 → 36.0, and the code compiled shrank from 48.8 to 22.4 MB. A static call went from 10.9 to 3.2 ns (HotSpot 1.2), an interface call from 12.5 to 4.6 (1.5). That is 1.5x on the whole probe, not the 3x aimed at: HotSpot still does it in about 17 CPU s and a `rebuildCache` pass in 0.5 s. What is left: compiled code 37% (field access first), handling exits, allocation and GC.

14/14 conformance runs match with every method compiled on its first call, with new cases for arguments past the registers, recursion past the depth limit and throws through compiled calls. They also found a fault: a `VarHandle` call used as a statement (`v.getAndAdd(1);`) left its result on the stack.

## Blood JVM: where the gap to HotSpot is (2026-12-25, OVH 8-core, load 6-10)

Second side-by-side round of the whole wave (`55a6586` against trunk `94107d6` at `--opt 1`): all 26,684 block states cached by 51.6 → 38.4 CPU s (`Blocks` init 60.2 → 42.6 s wall), HotSpot 6.8 s wall. One `rebuildCache` pass stays 14-28 s across rounds under this load (HotSpot 0.5 s), far from the 1-2 s target.

One profile of that build over the probe (50,185 samples, exit census on, which adds about 5%), each sample charged to the innermost frame a group names:

| Share | Where |
|---:|---|
| 53% | compiled Java code (no method above 1%) |
| 12% | handling exits from compiled code (31.6 million exits in the last census) |
| 10% | host natives and leaf methods |
| 8% | interpreter (method lookup by name among it) |
| 8% | allocation and directory entries |
| 7% | GC |
| 2% | class loading, the JIT compiler and the rest |

Compiled code alone (about 19 of 38 CPU s) is more than HotSpot's whole run, so exits are no longer the main gap: the code shape is. From the emitters (not measured apart): every call that is not inlined spills all registers, writes a frame record, copies its arguments and checks budget, depth and both arenas; every field and array access looks its object up in the directory; values live in 16-byte tagged slots.

## Blood JVM: release builds at `--opt 1` (2026-12-25, OVH 8-core, load 9-10)

A release build after adding a `VmState` field, which recompiles nearly every unit: 110 s at the default `-O3`, 51 s at `--opt 1` (check 21 s of it), one build each. The two binaries side by side on the `Blocks` probe: 33.3 (`-O3`) vs 34.3 (`--opt 1`) CPU seconds to all cached states. 14/14 conformance runs on the `--opt 1` binary. blood-jvm is built with `--release --opt 1`.

## Blood JVM: VarHandle access, `linkToStatic` and `Class.cast` in compiled code (2026-12-25, OVH 8-core, load 9-12)

A linked `VarHandle` access site calls its guard method straight from compiled code, `linkToStatic` has a way per `MemberName`, `Class.cast` answers from a shared table of pairs that passed, and reference arrays have their array class in the object directory. The exit census on the full `Blocks` probe fell from 56.7 to under 40 million exits and no `linkToStatic` or `VarHandle` call site is left among the busiest. One round side by side, the build before this wave (`55a6586`) against it:

| CPU seconds | `55a6586` | Now | HotSpot |
|---|---:|---:|---:|
| `Blocks` init, all 26,684 states cached | 50.8 | 41.8 | 17 |
| states 3k-11k | 11.4 | 9.0 | 4 |
| states 11k-15k | 3.9 | 2.7 | 0.7-1.1 |
| states 15k-21k | 6.3 | 4.4 | 0.7-1.1 |

14/14 conformance runs (`Handles` now drives warm `VarHandle` sites over several handles and `Class.cast` over every kind of object, passing and failing) and 23/23 unit tests with `JIT_AFTER_CALLS` at 1.

## Blood JVM: compiled array allocation from per-site pools (2026-12-25, OVH 8-core, load 7-12)

`newarray` and `anewarray` take a blank array from their site's pool when it asks for the same length again, as `new` does. No measurable speed change: one round side by side against the build before the string text change, CPU seconds to all 26,684 cached states 46.0 (before) vs 46.2 (both changes), `Blocks` init 48.8 vs 49.2 s. 14/14 conformance runs (`Gc` now allocates every array kind at warm sites, steady and changing lengths, negative ones, through forced collections) and 23/23 unit tests with `JIT_AFTER_CALLS` at 1.

## Blood JVM: ASCII string text in compiled code (2026-12-25, OVH 8-core, load 7-14)

ASCII strings' directory entries now hold their bytes, and `length`, `charAt`, `isEmpty` and `hashCode` on them answer without leaving compiled code. The `String.length`/`charAt` sites (about 3 of 57 million exits on the full `Blocks` census) are gone from it. No measurable speed change: one round side by side, both builds cached all 26,684 states by 48.4 CPU s. 14/14 conformance runs (a new `Dispatch` case runs one warm site over ASCII, non-ASCII and freshly constructed strings, another `CharSequence`, boxes and rejected indexes) and 23/23 unit tests with `JIT_AFTER_CALLS` at 1.

## Blood JVM: boxes and strings in the object directory (2026-12-25, OVH 8-core, load 13)

Boxes and strings now have directory entries under classes of their own, a box with its value: casts and `instanceof` on them link in compiled code, and `intValue`/`hashCode`/`longValue`/`booleanValue`/`floatValue`/`doubleValue` on a box answer from its entry without leaving ([docs/object-layout.md](docs/object-layout.md) slice 2). The interpreter's type cache now also keys `Boolean`, `Short`, `Byte`, `Character`, `Float` and `Double`. No measurable speed change: one round side by side, both builds reached 21,000 cached states at 54.4 CPU s (windows 3k-11k 15.6 vs 15.5, 11k-15k 6.3 vs 6.2, 15k-21k 8.8 vs 8.8). The census at 10,368 states is flat (25.6 vs 26.1 million exits): the box-receiver exits are gone from the top, but `String.length`/`charAt` (brigadier's `StringReader`, ASM's `ByteVector`) lead now, and strings carry no text in the directory because `String.<init>` rewrites strings in place. 14/14 conformance runs (a new case runs every box class through one warm site); a deliberately broken value handler fails 10 of them, so the path is exercised. 23/23 unit tests with `JIT_AFTER_CALLS` at 1. `conformance/run.sh` now fails a case still running after 60 s instead of hanging the suite.

## Blood JVM: compiled `new` from per-site pools (2026-12-25, OVH 8-core, load 13-24)

`new` no longer leaves compiled code: each site takes a blank object from its own pool, which the VM refills (4, then doubling up to 64) when it runs dry; unclaimed pool objects are collector roots ([docs/object-layout.md](docs/object-layout.md) slice 3). The exit census at the same point (10,368 states cached) fell from 35.5 to 25.6 million exits, plain exits from 20.4 to 10.2 million, and no `new` is left among the busiest sites. Two rounds side by side, `Blocks` probe cut off at 100 s wall (neither build reached all 26,684 states under this load):

| `Blocks` probe, both builds at once | Directory `acad444` | Pools |
|---|---:|---:|
| round 1 (load 24): states cached at 54.4 CPU s | 17,939 | 19,275 |
| round 2 (load 13): CPU s until 21,000 states | 58.3 | 55.2 |
| round 2: CPU s until the first states (end of `Blocks` init) | 23.0 | 20.2 |

The gain is in `Blocks` init, where most allocation is; the later windows (states 3k-21k) are within noise. HotSpot: about 16 CPU s for all of it. The busiest exits now are box and string receivers (`Integer.intValue`, `hashCode` of box keys, `String.length`/`charAt`, casts to `Integer`/`Comparable`), then array allocation. 14/14 conformance runs (a new `Gc` case allocates thousands of objects at one site through forced collections and checks each starts zeroed) with every method compiled on first call; 23/23 unit tests with `JIT_AFTER_CALLS` at 1.

Build loop: adding the pools to `VmState` made the release build recompile 142 of 145 LLVM units; at load 19-25 the first attempt was killed at 2 minutes and the second finished in 90 s (77 s of it LLVM, the package check cached by the killed run).

## Blood JVM: object directory (2026-12-25, OVH 8-core, load 11-17)

Compiled code now finds objects in a directory indexed by id (16 bytes an id, never moved, entries cleared as the collector frees ids; [docs/object-layout.md](docs/object-layout.md) slice 1) instead of a 4096-slot table emptied at every collection. One round side by side, `Blocks` init until all 26,684 states are cached: 58.0 CPU s for the build before, 57.0 with the directory; states 15k-21k 8.7 → 8.4 CPU s. The gain is small on its own: misses left are mostly strings and boxes, which the directory does not hold yet. A profile of this build: compiled code 40% (call-heavy: spills, receiver ways, call records and argument copies), the VM handling exits about 15-19%, allocation in `libc` 5%, the collector about 4%. 14/14 conformance runs (89 forced collections under `--gc-stress`) and 23/23 unit tests with `JIT_AFTER_CALLS` at 1.

## Blood JVM: leaf calls, object array stores and literals in compiled code (2026-12-25, OVH 8-core, load 9-11)

Profiled first (`BLOOD_JVM_PROFILE`, `tools/jvm-profile.ts`, new): in the Blocks probe 39% of CPU was compiled code itself, spread over thousands of methods with none above 1%, and most of the rest the VM handling exits from it. The exit census (`PACK_JIT_EXITS`, new) counted 60.8 million exits in the first 58 CPU seconds: allocation (`new`), `aastore` (compiled code always left there), calls the interpreter answers with a leaf body (`Object.hashCode`/`equals`, `Objects.equals`, `System.identityHashCode`, `Integer.rotateLeft`, `requireNonNull`), string literals and `Math.round`. Those leaf sites are now ordinary compiled calls (identity `hashCode` answered in the code), `aastore` and resolved literals are compiled, and `Math.round(double)` runs in place. A later census counted 21.4 million exits in the first 34 CPU seconds; allocation is now the largest group, then strings and boxes, which compiled code cannot see.

| `Blocks` init, CPU s until all 26,684 states are cached | Trunk `d0998c2` | This change |
|---|---:|---:|
| round 1 (both at once) | 69.5 | 62.5 |
| round 2 (both at once) | over 67 (24,576 states at 64.7 s, cut off at 100 s wall) | 64.2 |

HotSpot on the same probe: about 16 CPU s. The interpreter's own `Math.round` was `floor(x + 0.5)`, which is wrong for 0.49999999999999994 and 2^52 + 1; it now matches HotSpot. 14/14 conformance runs (a new case calls these leaf methods, rounds edge values and stores into object arrays at warm sites) with every method compiled on its first call, which `conformance/run.sh` now does itself (`BLOOD_JVM_JIT_AFTER=1`). 23/23 unit tests with `JIT_AFTER_CALLS` at 1; `batch_c_hashmap_virtual_keys_and_getbytes` passes.

Build loop: a release build after changing `VmState` or an `extern service` rechecks the whole package, 40-100 s on this host; body-only changes rebuild in 4-8 s and C-only changes relink in about 2 s.

## Blood JVM call-site JDK methods (2026-12-25, Contabo 12-core, release builds, one run each)

| What | Exact input | Before | After |
|---|---|---:|---:|
| Vanilla 1.21.1 server boot, 1G bytecode budget, exec seconds | Mojang 1.21.1 server, Temurin 21 `.jmod`s | 14.7 s | 13.2 s and further into the boot |
| ATM10 8.7 boot, 1G bytecode budget, exec seconds | 468 mods, cached weave | 16.2 s | 13.8 s and further into the boot |
| Fixed work, same answers as HotSpot: codecs / names / maps / arrays / zips (ms) | DataFixerUpper 8.0.16, fastutil, gson, zipfs | 3829 / 1625 / 2081 / 164 / 507 | 3914 / 1454 / 1967 / 64 / 522 |
| The same on HotSpot `-Xint` (ms) | | | 1141 / 1428 / 323 / 465 / 179 |

Type-test and literal sites (same host, Java microbenchmark matching HotSpot, ms): 1M `instanceof` + `checkcast` pairs 130-183 → 51-72; 1M small-object pairs in an array 367-453 → 296-330; Vanilla boot to 2G bytecodes 25.8 → 23.1 s. Calls (2M static / virtual / interface) are unchanged at 160-230 against HotSpot `-Xint`'s 23-46.

A warm ATM10 launch up to the first bytecode (468 mods, weave and index cached): 1.44 → 0.39-0.45 s. Every launch re-hashed all mod jars to find its cached weave; unchanged jars are now recognised by their file stamps.

`Unsafe` reference access and `Class` queries moved to the same path (same host, microbenchmark matching HotSpot, before → after, HotSpot `-Xint` in brackets): 300k `isPrimitive` 140 → 19 ms (19); 300k `getClass` 71 → 14 ms (21); 60k `ConcurrentHashMap` put and get 226 → 92 ms (32). A 500M-bytecode Vanilla boot loads the same 4276 classes in 5.8 → 5.6 s, inside this host's noise.

Array comparisons at the call site (same method, before → after, HotSpot `-Xint` in brackets): 50k 64-byte `Arrays.equals` 21 → 4 ms (46); 50k ranged `equals` 30 → 3 ms (289). These are about 2% of an ATM10 boot's bytecodes.

Copies, allocations and range checks at the call site, with compiled loops on (same host, ms for 100k calls, before → after, HotSpot `-Xint` in brackets): `byte[].clone` 58 → 16 (7); `Arrays.copyOf` 41 → 22 (14); `Objects.checkFromIndexSize` 15 → 4 (4); `getComponentType` + `Array.newInstance` 121 → 30 (13). `new String(bytes)`, `replace` and `Optional` still go through name matching (60 / 34 / 45 ms, against 45 / 28 / 4). Negative array sizes now throw `NegativeArraySizeException`, and bad ranges `IndexOutOfBoundsException`, as HotSpot does. Known gap: `Array.newInstance(boolean.class, n)` reports class `byte[]`.

Mod scan with compiled loops on (59 of the 468 ATM10 jars, each mounted, manifest and mod file read, tree walked; same answers as HotSpot): 4.8 s, HotSpot `-Xint` 3.1 s, HotSpot 0.35 s. The time is in interpreted and compiled `zipfs` Java and frame entry; host-answered calls are about 3% of it. The per-call gains above do not show at this scale: the same scan took 5.2-5.8 s before and 5.0-5.7 s after (three rounds each), and a 500M-bytecode Vanilla boot slice loaded the same 4,592 classes in 16.2 → 16.6 s. The five `blood-worldgen` failures on this host were a missing Mojang server JAR; all 142 workspace tests pass with it (`MC_1211_SERVER_JAR` or `~/.mmt/mc-hyper/vanilla/1.21.1/server.jar`).

A boot now needs fewer bytecodes for the same work, so the two boot rows understate the gain. Codecs, maps and zips did not move: they are frame entry, field access and dispatch, which is next.

## Headless JVM startup — 1.21.1 and 1.20.1

Release Blood JVM, OpenJDK 21 `.jmod`s, disposable server directories. Wall time and peak RSS are for the whole process up to its blocker; the packs did not reach a common runnable endpoint.

| Real input | Before: classes / wall / peak RSS | After: classes / wall / peak RSS | Furthest stage and next blocker |
|---|---:|---:|---|
| Mojang Vanilla 1.21.1, `net.minecraft.server.Main` | 1,821 / 113.76 s / 2,517,248 KiB | 2,068 / 122.56 s / 2,626,064 KiB | Completes `OctahedralGroup` and runs the real DataFixerUpper codecs and schema builder; stops at `Stream.reduce(BinaryOperator)` in schema construction. |
| ATM10 8.7, 468 mods, NeoForge 21.1.268 | 1,371 / 49.17 s / 4,277,476 KiB | 1,418 / 48.87 s / 4,277,940 KiB | Passes Mixin environment startup and reaches NeoForge mod discovery; missing `Stream.isParallel` on a host stream. 3,609 mixins woven, zero woven classes loaded at the blocker. Both runs hit the weave cache; the cold baseline was 65.84 s / 4,289,516 KiB, including 21.50 s weaving. Interpreter time was 42.40 → 44.47 s. |
| Forge 47.4.28, Minecraft 1.20.1, loader-only install | 1,050 / 53.58 s / 1,700,124 KiB | 1,062 / 53.61 s / 1,699,492 KiB | Passes both loaded-class lookup and bootstrap delegation in ModLauncher; Log4j stops at `Class.newInstance()`. |
| Fabric Loader 0.16.14, Minecraft 1.21.1, installer 1.0.3 launcher | 233 / 0.37 s / 87,808 KiB | 370 / 0.64 s / 106,880 KiB | Reads `install.properties` from its real JAR and passes the date formatter's UTF-16 copy; loader validation stops when `ResourceBundle` sees its caller as a named module. |

HotSpot conformance matches and the original Mojang 1.21.1 `OctahedralGroup` passes all 48 inverse checks on both runtimes. Blood JVM tests: 23/23. No garbage collector or live pack tick demonstrated in this run.

### Batch G, module split and cooperative threads (2026-12-24)

Same four inputs, one run each, at host load about 17-27, so wall times are not a speed comparison. Packs run further, so wall time and RSS rose. There is still no garbage collector, no woven class is loaded, and no pack reaches a server tick. Java threads run to completion cooperatively; they are not preempted.

| Real input | Before: classes / woven / wall / peak RSS | After: classes / woven / wall / peak RSS | Next blocker |
|---|---:|---:|---|
| Vanilla 1.21.1 | 2,068 / 0 / 267 s / 2,637,948 KiB | 3,938 / 0 / 524.05 s / 3,925,264 KiB | `Class.getResource` in `Main.main` data loading |
| ATM10 8.7 | 1,418 (mod 8) / 0 / 120 s / 4,278,184 KiB | 1,614 (mod 17) / 0 / 202.76 s / 4,600,968 KiB | `NoCode(UnionPathFilter.test)` while NeoForge discovers mods |
| Forge 47.4.28, 1.20.1 | 1,062 / 0 / 128.7 s / 1,715,556 KiB | 1,342 / 0 / 238.84 s / 3,013,072 KiB | `ClassCastException` in ModLauncher `TypesafeMap.get` |
| Fabric Loader 0.16.14, 1.21.1 | 425 / 0 / 1.2 s / 87,504 KiB | 578 / 0 / 4.96 s / 311,212 KiB | The server jar the bundler extracts is not visible to the NIO read path |

Cached classpath index, same binary: Fabric 798 ms scanned to 28 ms cached; Vanilla 287 ms to 40 ms. A rebuilt VM rescans once. A one-line rebuild took 10.0 s after the module split and 36.3 s before it (one sample each). HotSpot conformance matches; Blood JVM tests 23/23.

## Cross-version & loader matrix (honest end-to-end status)

**Refract / embedded MC Hyper, headless:** 1.12.2, 1.20.1, 1.21.1 and 1.21.4 each received all
1,332 giveable 1.21.1 stacks (693 and 80 custom models for the older clients respectively) on
a copy of the ATM10 8.7 base `.mca` world with one section populated from the real 1.21.1 block
registry. All **1,060 default block states** were present in the same native wire column, with
65,536 cell comparisons for 1.12.2 and 98,304 per modern version. The generated table covers all
26,684 block states; the full-state table and default-state stream are not placement parity.
The 1.21.4 login matches the unmodified Mojang server JAR's 325 synced
entries in 12 registries and 546 tags in 13 registries. Recipe/gameplay parity remains open.
With the unmodified Mojang 1.21.1 client JAR, the same MC Hyper port also served both packs:
693/693 item models for 1.12.2 and 80/80 for 1.20.1, downloaded headlessly with matching hashes.
All four bots sent the dimension command and received MC Hyper's Ender Dragon boss bar. Each
also crafted **10 of the 11 outputs advertised by MC Hyper's `/craft`** using vanilla inputs;
the existing native bricks recipe takes the wrong inputs. Wire tests cover translated scoreboard
set/reset, positional sound IDs, particle layouts, and 1.20.1 recipe declaration conversion;
this is not live recipe-book or advancement parity.

Component probes (region decoding, wire handshakes, static JAR scans, or protocol-bot runs) never count as playable modpack support.

| Version / loader | Pure-Blood server (`mc-hyper`) | Pure-Blood client (`blood-client/`) | MMT data & oracle (`modding-accelerator`) | Distance to drop-in play |
| --- | --- | --- | --- | --- |
| **1.21.1 Vanilla** | Real `r.0.0.mca` load/save + live TCP server (`blood-server/`) verified with `blood-client/` and protocol bots; **stock desktop client join unverified** | Real `1.21.1/client.jar` textures + live 25-chunk `mchyper-blood` play verified; **stock Vanilla server join unverified** | Pinned 1.21.1 registries & Java oracle wired | Close stock-client <-> `mchyper-blood` and `blood-client/` <-> stock-server 1:1 round-trip |
| **1.21.1 Fabric** | `blood-jvm/` scans real `fabric-api` Jar-in-Jar (48 nested JARs) and runs Fabric test mod `onInitialize`; **not yet wired into `blood-server/`** | Modded client assets/code not yet wired | Pinned version maps & registry oracle wired | Wire `blood-jvm/` + `blood-mod-aot/` into `blood-server/` and prove a real Fabric mod end-to-end |
| **1.21.1 NeoForge** | `blood-anvil/` verified bit-for-bit on real ATM10 `r.0.0.mca` (`9.54 ms` 8T); `blood-jvm run-pack --pack <ATM10>` indexes **807** archives (incl. nested JarJar/JiJ), **214,425** classes, and **801** services (after JPMS `module-info` dedup) in `1.29 s` and executes **771** real classes (`141` lib, `285` `<clinit>`s, **277,889,231** ops in `10.08 s`) completing `BootstrapLauncher` -> `ModuleLayerHandler` -> `LaunchServiceHandler` -> `TransformationServicesHandler` -> `AccessTransformerService` -> `MixinLaunchPlugin` -> `LaunchPluginHandler.<init>()` (`Collectors.toMap`); `blood-mixin` weaves **1,098** classes / **1,720** mixins (`0` errors, `2.50 s`) | Not started | Pinned NeoForge 21.1.268 / 21.1.233 censuses recorded | Wire named module metadata for `ServiceLoaderUtils.fileNameFor` (`Module.getName()`), optimize `ZipFileSystem.initCEN()` (`79%` of ops), and drive `ModLauncher` -> `FML` -> `net.minecraft.server.Main` listen |
| **1.21.1 Forge / 1.20.1 / 1.12.2 / 1.7.10 / Quilt / Paper** | `blood-jvm run-pack --pack <Forge 1.20.1>` dynamically discovers Forge 47.4.28 (**195** archives, **65,965** classes, **209** services) and executes **806** real classes (`307` `<clinit>`s, **38,911,355** ops in `2.25 s`) clearing `SecureJar.from`, `DisabledAlgorithmConstraints`, `SimpleConsoleLogger`, `Enum.valueOf`, `SHA384`, `ICU4J NormalizerImpl`, and `String.getBytes([BIB)V`; Quilt (`quilt-server-launch.jar`, folded manifest `Class-Path`, `quilt-server-launch.properties`, `quilt.mod.json`) + JarJar + bundler + Multi-Release (`<=21`) verified by unit tests; live Quilt/Paper packs unverified end-to-end | Unverified end-to-end | Partial data (`SCOPE.md`) | Implement `String.<init>([BB)V` and remaining JDK/VM boundaries to unlock Forge 1.20.1 and Quilt alongside NeoForge 1.21.1 and Vanilla 1.21.1 |
| **26.x** (latest) | `blood-jvm/` runs unmodified MC 26.3 server math/pos classes bit-for-bit vs JDK 25; live 26.x server unverified | Unverified | Port/data checks exist for Fabric/NeoForge | Wire 26.x protocol & mod execution after 1.21.1 proves end-to-end |

## Active plan (pure Blood `v0.0.19`)

1. **Prove real 1:1 Vanilla 1.21.1 round-trip.** Join a real unmodified Vanilla 1.21.1 desktop client to `mchyper-blood --world <real-1.21.1-world>`, break and place blocks, restart, reconnect, and reopen the saved world in stock Vanilla 1.21.1 with zero chunk/NBT corruption. In parallel, join `blood-client/` to a real unmodified Vanilla 1.21.1 server.
2. **Land `blood-mixin/` -> `blood-mod-aot/` -> `blood-jvm/` end-to-end woven AOT runtime.** *(Phases 1–3 landed: tolerant `JarArchive` loads **468/468 (100%)** ATM10 JARs including duplicate-entry `ars_nouveau`; `blood-mixin/` covers full SpongePowered injectors + MixinExtras `@WrapOperation` (`INVOKE`/`FIELD`/`NEW`/`INSTANCEOF`/`CONSTANT`) + `@ModifyExpressionValue` (`MIXINEXTRAS:EXPRESSION` with `@Expression`+`@Definition`) + `@WrapWithCondition`/`@WrapMethod`/`@ModifyReceiver`/`@ModifyArgs`/`@ModifyConstant`/`@Local` + frame-safe `StackMapTable`, clearing the MixinExtras queue to **`0`** on both Sodium+Nvidium (`383/383 javap -v`) and 468-mod ATM10 (`1,083/1,083 javap -v`); `blood-mod-aot weave-and-aot` `v4.1`; and `blood-jvm run-woven` live `dlopen` execution with MixinExtras + `java.base` + `java.util.stream`/`Collectors` + `java.lang.reflect` shims matching HotSpot 25 `-Xverify:all` bit-for-bit.)*
3. **Wire `blood-jvm/` + `blood-mod-aot/` into `blood-server/`.** Execute unmodified 1.21.1 Fabric and NeoForge mod JARs inside `mchyper-blood` with zero JVM, starting from one real block-registering mod and proving stock-client placement, persistence, and reopen before scaling to full packs (ATM10).
4. **Measure real 1:1 gameplay speed.** Once stock-client parity passes on a real world and modpack, run interleaved A/B benchmarks against stock HotSpot on the same real world, pack, and hardware (cold boot, warm cached boot, steady-state MSPT p50/p95, peak RSS).

---

## Archived reference: legacy Rust server (`crates/`) — stopped

> The Rust server (`crates/mchyper-*`) and Horizon Rust client fork are **stopped / reference-only**. No new features are built there.
### Final legacy Rust snapshot (2026-12-20, frozen)

- **1.21.1 Fabric (1 small mod):** `Disenchanting Table 5.0.2` (3 original JARs) placed across two Horizon clients on `mchyper-server`, recovered after restart, and reopened in stock Fabric 1.21.1 (`dt-two-0fb68fa7`, `dt-stock-to-rust-13vnyl_q`).
- **1.21.1 NeoForge (ATM10 partial startup):** Discovery matched `580/580` stock files; isolated constructor runs reached `267/456` clean in ATM10 (`52/99` in second pack, `308/539` distinct archives clean, `231` failing) and `194/288` in session order before stopping short of listen (`wave-gsvJBR`, `neoforge-lifecycle/atm10-2`).
- **Shared Java oracle:** `327/327` calls matched JDK 21 across the Rust interpreter, native-first path, and Horizon (`compiled-tZW17l`).
- **Why stopped:** Hand-maintained Rust shims (`2,130` methods + `5,433` static fields) and split-brain Rust server/client codebases could not reach clean drop-in modpack parity or our performance ceiling; active work moved to the unified pure-Blood (`v0.0.19`) server, client, JVM loader, and per-mod-hash AOT compiler above.

### blood-jvm garbage collector (2026-12-24)

Each pair is the same commit with and without `gc.blood`, same inputs, one run each on the build host (8 threads) at load 10-22, so wall times are not a speed comparison. Vanilla is at 46f60fe; ATM10 is at fa56945, the last commit where it reached mod discovery (at 46f60fe it stops at 677 classes on `FindException: Module org.objectweb.asm not found`, with or without the collector).

| Real input | Without: classes / wall / peak RSS | With: classes / wall / peak RSS | Collections, pause total / worst | Blocker (both) |
|---|---:|---:|---:|---|
| Vanilla 1.21.1 | 3,750 / 655 s / 3,778,728 KiB | 3,750 / 635 s / 944,988 KiB | 16, 7.4 s / 0.91 s | data load fails with `JsonParseException` |
| ATM10 8.7, cached weave | 1,619 / 194 s / 1,455,036 KiB | 1,619 / 249 s / 546,060 KiB | 7, 1.4 s / 0.30 s | `NoCode(UnionPathFilter.test)` |

Before the collector, a Vanilla boot held tens of millions of dead objects: the object table and instance array alone were 1.5 GB of 3.1 GB live allocations.

### blood-jvm real class loaders (2026-12-24, `eed3b883`)

Real server packs, one run each, both packs booting in parallel except the last Forge run, on a shared 8-thread host; wall times are not a speed comparison.

| Real input | Classes (defined by Java loaders) | Wall | Peak RSS | Stops at |
|---|---:|---:|---:|---|
| Forge 47.4.28, 1.20.1 (`eed3b883`) | 2,185 (863) | 158 s | 584,512 KiB | server startup catches `ClassNotFoundException: net.minecraftforge.gametest.ForgeGameTestHooks` |
| ATM10 8.7 (`f2b6e5e4`) | 1,946 (498) | 196 s | 1,047,028 KiB | a second loader defines `com.google.gson.reflect.TypeToken`; the VM holds one class per name |

The `PACK_PROGRESS` `woven=` counter reads only classes the VM loaded from its own pre-woven directory: it read 2 for Forge at `785af948` and 0 once the pack's ModLauncher defines classes itself. No pack reaches a server tick.

### blood-jvm class identity (2026-12-24)

Real server packs copied, one run each, both booting in parallel on a shared 8-thread host (load 9-20), so wall times are not a speed comparison. Before is `f7a7898`; after is the commit that adds this table.

| Real input | Before: classes (defined) / wall / peak RSS | After: classes (defined) / wall / peak RSS | After stops at |
|---|---:|---:|---|
| Forge 47.4.28, 1.20.1 | 2,185 (863) / 304 s / 586,596 KiB | 1,980 (724) / 293 s / 546,924 KiB | coremod loading |
| ATM10 8.7 | 1,946 (498) / 315 s / 1,611,996 KiB | 2,413 (1,019) / 595 s / 2,021,984 KiB | coremod loading |

Forge loads fewer classes because it used to skip every mod (16 false "Missing language" errors) and reach a server startup failure without them; it now loads them and stops in coremods. Both packs stop because Nashorn's `Timing.<clinit>` reads a class annotation and `Class.getAnnotation` answers null. `PACK_WOVEN` reads `transformed=0 generated=0 mixin_classes=0 mixin_handler_calls=0` for both: no woven code has executed yet, and no pack reaches a server tick.

### blood-jvm runtime annotations (2026-12-24)

Same pack copies, one run each on a shared 8-thread host, both on JDK 21 jmods, so wall times are not a speed comparison. Before is the class identity row above. Forge ran `980d898e8`; ATM10 ran `a5ebaa3cd`.

| Real input | Before: classes (defined) / wall / peak RSS | After: classes (defined) / wall / peak RSS | After stops at |
|---|---:|---:|---|
| Forge 47.4.28, 1.20.1 | 1,980 (724) / 293 s / 546,924 KiB | 2,128 (775) / 255 s / 649,544 KiB | `MethodHandle.rebind` in Nashorn start-up |
| ATM10 8.7 | 2,413 (1,019) / 595 s / 2,021,984 KiB | 2,561 (1,070) / 540 s / 2,022,888 KiB | `MethodHandle.rebind` in Nashorn start-up |

Both report `transformed=0 generated=2 mixin_handler_calls=0`: no woven class or coremod has run yet. On JDK 17 jmods Forge stops much earlier, at `UnixNativeDispatcher.stat1`.

### blood-jvm lambda plans and green threads (2026-12-24)

One run each on a shared 8-thread build host at load 9-17, server packs copied, `--no-weave` for Vanilla and the client, so wall times are not a controlled speed comparison. "Before" is `f7a7898`.

| Real input | Before: classes / wall / peak RSS | After: classes / wall / peak RSS | Stops at now |
|---|---:|---:|---|
| Vanilla 1.21.1 server | 4,329 / 1,681 s to a 6.5 G step limit / not recorded | 4,763 / 420 s / 1,049,576 KiB (`caf2d22` + `1d4857c`) | `sun/nio/ch/UnixDispatcher.init()V` (the NIO socket layer is missing) |
| Fabric 1.21.1 server | 822 / 95 s / 571,296 KiB (deadlock) | 1,350 / 281 s / 753,996 KiB (`980d898`) | the VM's stand-in logger has no `Logger.isEnabled(Level)` |
| 1.21.1 client | 4,029 / 829 s / 1.8 GB (`Thread.sleep0`) | 4,029 / 402 s / 890,176 KiB (`980d898`) | `kg.a(String)`: `TypeMismatch(UUID method on non-UUID)` |

A comparator-chain sort over 700 records went from 37 s to 1.0 s: `Arrays.sort` was a host insertion sort, and each lambda call parsed descriptors. In the Vanilla boot, comparator lambda calls fell from 105 M to 4 M.

Removing the stand-in logger was tried and not landed: Fabric then reaches 1,588 classes (stops reading `fabric-biome-api-v1`'s classTweaker file), but Mojang's `LogUtils` needs `StackWalker` natives and Vanilla falls to 355 classes.

### blood-jvm runs the JDK's java.lang.invoke (2026-12-24)

Same Mojang 1.21.1 server copy, OpenJDK 21 `.jmod`s, both release builds run side by side on a loaded host before the merge with the subtype cache; both stop at `ProcessHandleImpl.initNative`.

| Vanilla 1.21.1 | classes | transformed / woven | bytecode ops | processor time | wall | peak RSS |
|---|---:|---:|---:|---:|---:|---:|
| trunk `000e0cf`, VM stand-ins | 5,965 | 0 / 0 | 11.12 G | 604 s | 912 s | 1,281,004 KiB |
| JDK method handles and lambdas | 13,432 (7,022 generated) | 0 / 0 | 10.82 G | 534 s | 771 s | 1,305,828 KiB |

Before the class lookup used the handle map, the same change took 927 s against trunk's 622 s of processor time: hidden classes doubled a list every type check scanned.

Forge 47.4.28 / 1.20.1 now passes Mixin config creation and applies mixins: 6,657 classes, 3 transformed, 1 mixin class, 997,232 KiB, then `TypeMismatch(expected ref, got JvmVal.Long)` in Mixin's `CallbackInjector.injectCancellationCode`.

That stop is fixed: a host stand-in for `CallbackInfo` wrote its own field slots into the real class from `mixin.jar`. The callback classes now run their own bytecode, and a program on the real `mixin-0.8.5.jar` prints HotSpot's line (it crashed the old build). The first Forge boot with the fix passed "Launching target 'forgeserver'" after about 6.5 minutes and MixinExtras start-up after 9, on a shared 8-core host; no `Done` yet. That boot ran 16 minutes into Minecraft's `Bootstrap` (12,945 classes, 315 transformed, 145 mixin classes, 1.6 GB peak seen) and stopped at `ConstantPool.getSize0`, under TypeTools in Forge's event bus. The member, class and string reads are now served, and TypeTools 0.6.3 resolves the same lambda types as HotSpot.

### ATM10 past coremods (2026-12-24)

ATM10 8.7 (468 mods), release build, cached weave and class index, 12-core build host, one run each. Probes are capped at 5 minutes, so the later rows end on a step budget, not on a failure.

| Build | Classes (defined by Java loaders) | Wall | Ends at |
|---|---:|---:|---|
| Trunk at the start of the day's push | 1,867 (573) | 31 s | log4j start-up: `HashMap.enumerateStringProperties` |
| `7e72cbd`, 8 billion steps | 3,937 (1,902) | 129 s | step budget, in the coremod script engine |
| With the zip intrinsics, 2 billion steps | 3,933 (1,898) | 55 s | step budget, same point |
| `7e72cbd` plus the loader fix, 16 billion steps | 5,514 (3,345) | 288 s | step budget, in mod discovery (`JarContentsImpl.getPackagesExcluding`) |

No woven class is loaded and there is no server tick. The application class loader is now created before `main`: without it Nashorn's message bundle was missing. The `jdk.zipfs` name loops and `BigInteger.implMulAdd` run as intrinsics, because listing jar directories was about 60% of the first 4 billion steps.

### ATM10 into Minecraft (2026-12-24, later)

Same host and pack. The "cut" rows run the ATM10 server directory with only some of its mods in `mods/`, so they are not ATM10 results. One run each.

| Build and input | Classes (defined by Java loaders) | Wall | Ends at |
|---|---:|---:|---|
| Full 468 mods, 4 billion steps, before the `Inflater` fix | 4,168 (2,101) | 179 s | step budget |
| Full 468 mods, 4 billion steps, after it | 4,171 (2,101) | 124 s | step budget |
| Full 468 mods, 60 billion steps | 5,616 (3,345) | 1,688 s | step budget, in `java.lang.module.Resolver.checkExportSuppliers` |
| Cut to 4 mods (FerriteCore, AppleSkin, Architectury, Clumps) | 9,379 (7,142), 15 mixin classes, 62,320 mixin handler calls | 135 s | `MethodNotFound CallbackInjector$Callback.add` while Mixin weaves |

With one mod (FerriteCore) on `372c271`, which runs the real Mixin callback classes, the same boot passed that stop: 14,785 classes, 207 transformed, 100,894 mixin handler calls, 169 s, into NeoForge loading mod configs, and stopped at `LinuxWatchService.inotifyInit`. File watching now runs on inotify (`conformance/Files.java`).

The next boot (file watching in place) started the dedicated server, which **listens on its port and reaches `Preparing level "world"`** 252 s after launch: 19,565 classes, 12.8 billion steps, 279 s to the stop at `Array.multiNewArray`, now implemented. No world tick yet, and no client has connected.

On `c7aa63b` the one-mod server logged **`Done (46.014s)!`** about 271 s after launch (19,636 classes, 13.9 billion steps) and died at once on `NativeSocketAddress.AFINET`, the first of the UDP channel natives. Those are now implemented (`conformance/Net.java` sends and receives datagrams as HotSpot does). No world tick is confirmed yet.

**First ticking boot (`e6fdb6e`, same one-mod pack, one run, shared 9-core host, load about 12, cached weave):** `Done` about 225 s after launch. `neoforge tps` idle: **20.000 TPS, 5.5 ms/tick** (overworld 4.6 ms); after a player had joined and left: 20.000 TPS, 25.3 ms/tick. `time query gametime` 447, 1,168, 3,289. A NeoForge protocol bot (`tools/bot/join-check.ts --attach`) joined, received 45 chunks and stayed 40 s. `stop` saved all three dimensions and `run-pack` ended `PACK_RESULT OK`. 22,124 classes, 10.4 billion bytecode steps, 45 collections (19.1 s paused in total, 913 ms longest).

Seen in the same run: `tools/client-probe.ts --mode play` logged in and was then kicked for timeout after 35 s (not explained); the server logged one `Can't keep up` (63 ticks) as the first player joined; saving at `stop` took 20 s; the server icon and two system-report groups fail because no native library code runs.

**Four mods (FerriteCore, AppleSkin, Architectury, Clumps), build from `620578a73`, one run:** `Done` about 4.3 minutes after launch, the bot joined, received 45 chunks and stayed 40 s, `stop` ended `PACK_RESULT OK`. 23 mixin classes, 283,127 mixin handler calls. Idle-tick cost read 30.7 ms after the bot left; the server logged `Can't keep up` three times around the join, the longest 10.5 s behind, so joining is far from smooth.

**Sixteen mods (the four above plus JEI, Jade, Curios, Iron Furnaces, Balm, Waystones, Controlling, Lootr, Trash Cans and their libraries), build from `02f70aa01`, one run:** `Done` about 5.7 minutes after launch; 72 mixin classes, 25,294 classes, 10.0 billion steps; `stop` ended `PACK_RESULT OK`. The bot received 45 chunks only after declaring Jade's and other optional channels itself (`join-check --channels-in`); a bot that does not declare them is refused by Jade's join handler, as its server code requires a Jade client. Tick rate after the join read **7.8 TPS (128 ms/tick)**; idle tick rate was not measured. `Class.getEnclosingMethod0` was the one native this width added.

**43 mod jars (the sixteen plus Create, Mekanism, Applied Energistics 2, Sophisticated Backpacks and Storage, Farmer's Delight, Supplementaries, Ender IO, Powah, Mystical Agriculture and others with their libraries), build from `83d0a1a18`, one run:** `Done` about 14 minutes after launch; 204 mixin classes, 49,320 classes, 11.4 million mixin handler calls; idle **20.000 TPS, 9.4 ms/tick**; `stop` ended `PACK_RESULT OK`. **The bot does not stay joined:** it spawns and receives 9 chunks, then the server stalls for 12-15 s and drops it for timeout (twice of two tries). 91 collections paused the VM for 97 s in total (3.0 s longest, 6.6 million live objects). The natives and VM faults this width added: `Method.getParameters`, `new` on a box class, `ldc` of an absent class, and `findLoadedClass` of a class made by `Lookup.defineClass` (fixed on trunk meanwhile).

**What every mod calls, not one pack at a time:** `bun tools/mod-calls.ts` reads 1,717 distinct mod jars (the popular Modrinth mods per loader and version, and ATM10) in under 15 s (ATM10 from the pinned pack) and ranks the 1,765 JDK methods they call that `blood-jvm` answers with its own code ([docs/mod-calls.md](docs/mod-calls.md)). `bun tools/jdk-diff.ts` then asks real Java and `blood-jvm` 2,900 such calls in 22 s and ranks every differing answer by how many mods make the call ([docs/jdk-diff.md](docs/jdk-diff.md)); first run: 156 methods differed, 30 of them stopping the VM; fixing the formatter (classes, members, decimals), class loading for class queries and reflective argument errors left 45; handing bad string and array inputs back to the JDK bytecode left 30, none stopping the VM. Written cases for `Unsafe`, method and var handles, proxies, sealed types, generics, modules and text ([tools/probe/jdk-cases.txt](tools/probe/jdk-cases.txt)) then found `String.CASE_INSENSITIVE_ORDER` and string ordering folding and comparing ASCII only, and `isSealed` always false; 3,317 calls now compare and 16 differ (more sample values exposed, and this fixed, primitive arrays printing as `Ref@n` and `getConstructors` listing private ones; 506 methods are still not generated, most of them internal or deliberately skipped) (`arraycopy` and `Array` type errors, `int.class`'s package and `newInstance` on an enum match since). `Unsafe` and method and var handles matched on every case written. Across the 1,717 mods `invokedynamic` links through `LambdaMetafactory` (1,655 mods), `StringConcatFactory` (1,443), record `ObjectMethods` (948) and `SwitchBootstraps` (169); a case for each matches Java. `arraycopy` still does not check each element of an object array (no `ArrayStoreException` for a wrong element).

**A test player joining (2026-12-25):** a NeoForge server with no mods takes the player and sends 35 chunks, with stalls of 5 s and 2 s. The 43-jar ATM10 cut lets the player log in once the test player declares Jade's optional channel, then stalls about 25 s at a time and the player times out; the cause is not found yet.

**Built-in call cost (2026-12-25, Contabo, one run each):** a loop of common JDK calls runs in 4.6 s on trunk after compiled frames were kept through host calls, against 8.1 s before (`Object.hashCode` 192 → 63 ns; HotSpot about 3). Still slow: returning a built-in call's result directly (`return o.getClass()` 150 ns against 44 ns when the value is used first), `Class.isInstance` 775 ns, `Optional.map` 1.8 µs, a short `StringBuilder` chain 1.5 µs. The 43-jar login has not been rerun since.

**Boot cost outside compiled code (2026-12-25, one run each, small probes of a few seconds):** on six ATM10 jars, listing 6,833 entries takes 47 ms (HotSpot 59), inflating 1,500 classes 181 ms (106) and SHA-256 101 ms (78), so zip and hashing are not where a boot goes; the same classes' constant pools walked in Java take 1,272 ms against 74, so mod scanning is execution speed. The collector is the largest cost outside execution (124 s of a 1,367 s run with the 43-jar pack, 93 collections, 6 s the longest). Collecting half as often did not help a 3-million-object probe (1,032 → 1,073 ms in total, longest 178 → 324 ms, 50% more memory): a generational collector is what would, and is not built.

**Fabric 1.21.1 mixins (2026-12-25, first scan, `mixin-scan --fabric`, 150 mods):** the vanilla server is renamed to intermediary (`tools/probe/Intermediary.java`). 2,393 mixins applied; Java's verifier accepts 1,019 woven classes and rejects 2, both because one mod's interface is Java 25 bytecode. 13 injector targets not found (3 mods). Other Minecraft versions and Forge are not scanned.

**Mixin injectors, same scan (2026-12-25, later):** only the running loader's configs are read, `@At` `CONSTANT`, `JUMP`, `INVOKE_STRING` and other-case names, `@Redirect` of `NEW`, and `@ModifyVariable` on the live local at any point. 5,490 mixins applied, Java's verifier accepts 1,422 woven classes and rejects 0, weaver tests 12/12. Left: 55 targets not found (15 mods), `LocalRef` parameters (11 mods).

**Woven bytecode Java accepts (2026-12-25, `mixin-scan`, 618 NeoForge 1.21.1 mods):** stack maps are now computed by data flow (`blood-mixin/frames.blood`), `@ModifyVariable` picks a local of its own type, and `@Redirect`, `@ModifyArg`, `@ModifyVariable` and `@ModifyReturnValue` handlers get their `@Local` parameters. The earlier scan wove onto the unpatched SRG jar; on the jar NeoForge runs, mixins applied are 5,453 (3,547 on the wrong jar) and missing targets 55 in 15 mods (92 in 41). Woven all together, Java's verifier accepts 1,418 classes and rejects 0 (it rejected 611 of 1,342 once the right jar and nested mod jars were loaded); 167 client classes cannot be loaded on a server. Verifying says the bytecode is well formed, not that it behaves like Sponge Mixin's.

**Mixin weaving across mods (2026-12-25, one run each):** `bun tools/mixin-scan.ts` weaves 618 NeoForge 1.21.1 mods, one at a time, onto the server jar in 4-6 s. Injectors whose member was not found went from 193 (49 mods) to 92 (41): other loaders' refmaps are no longer borrowed, and `name*` selects every overload. `@At("INVOKE_ASSIGN")` and `@At("NEW")` are now woven, so unsupported `@At` values went from 31 mods to 3. Java's verifier still rejects 96 of the 404 woven classes it can load (121 of 430 before): frames are not computed by data flow. Weaver tests 12/12. Not compared injector by injector with Sponge Mixin itself.

**JDK answers, 4 → 3 methods differing (2026-12-25, `jdk-diff`, 3,339 calls):** 22 written cases cover what the generator cannot call among the most used (off-heap and array `Unsafe`, `Set.of`/`Map.of`/`copyOf`, collection `toString`, key sets, `RandomAccessFile.setLength`, field updaters, stack traces, clones); all already matched. `getNestMembers` now answers from the class file. Left: the app loader's protection domain permissions, `toGenericString` of generic methods, `Constructor.getAnnotatedReturnType`. 506 methods are still not generated (most are skipped by name or are `sun.misc.Unsafe` and protected members). Conformance 14/14, unit 23/23.

**JDK answers, 16 → 4 methods differing (2026-12-25, `jdk-diff`, 3,317 calls):** fixed `getMethods` missing `Object`'s methods (and empty for arrays), a `Proxy` class reporting the boot loader (so `Proxy.isProxyClass` and `invokeDefault` failed), `Optional.flatMap`/`or`/`orElseThrow` not type-checking the callback's answer, `Package.getAnnotation` throwing, `Method.toString` without `throws`, `Class.getModule`/`Module.toString` without a hash, `Object.toString` printing slashed class names and a JDK class's protection domain without permissions. 10 calls are now left out because Java itself answers differently between two runs. Left: the app loader's protection domain permissions, `getNestMembers`, `toGenericString` of generic methods, `Constructor.getAnnotatedReturnType`. Conformance 14/14, unit 23/23. The 506 methods the generator cannot call are still unchecked.

**All 468 mods, one run each on a private copy of the server folder:** mod discovery, module setup, Mixin preparation, Minecraft `Bootstrap` and mod construction run; about 28 minutes after launch (112,360 classes, 16 billion steps) NeoForge stopped with three mods failing to construct: XyCraft Core (`Class.getClasses` answered empty, since fixed), MemorySettings (`sun.arch.data.model` unset) and IntegratedScripting (its GraalVM engine saw two `Module`s for one class loader, then built Java strings through `Unsafe`). All three are fixed and reach `Done` together in a six-jar pack. A rerun on the next build reached `RegisterEvent`, where `java.awt.Color` failed to load (a headless-AWT change on trunk since answers it). The next, after about 55 minutes and 152,106 classes, reached `FMLCommonSetupEvent` with one mod failing: MineColonies asked for a nested class's outer class, which the VM looked up with the caller's class loader instead of the nested class's (fixed, checked with a small two-loader program that now matches Java). No full-pack world yet; no full run since that fix. `PACK_AT` lines on stderr now name the method and its callers every five seconds or so while a server boots or lags. The longest stretch is the JDK's module resolver (`Resolver.makeGraph` and `checkExportSuppliers`), from about 3 to 12 billion steps and roughly minute 6 to minute 15: every mod is an automatic module that reads every other one, so its work grows with the square of the pack, on HotSpot too. Zip central directories are read once per archive (no rescanning found). Fixed on the way: `Enum.valueOf` looked constants up by any field called `name`, so `Rarity`'s serialized name hid its real one and Aether's added rarity was not found.

Fixed to get there: an interned string handed to host code a second time was not rooted, so a collection during method-handle linking freed a lambda's method name; a background thread reading an empty standard input was parked for good, so the console read nothing.

`Inflater` had been a stand-in that decompressed the whole stream again on every refill; it is now zlib, fed as `Inflater.c` feeds it. Fixed on the way into Minecraft: `invokevirtual` of a private method selected a subclass's method of the same name; method-handle calls added loading constraints of their own; and a reflected field's type was loaded by the application loader when its owner's loader had not loaded it yet.

### Forge hang in mod construction (2026-12-24, later)

Forge 47.4.28 / 1.20.1 on `372c271db`, shared 8-core host: past both earlier stops and into mod construction after about 10 minutes, then silent for over 6 minutes with memory flat (after `FMLModContainer` for CristelLib; reproduced under a debugger in the same place). One sample was in the interpreter's `getfield`. Likely cause, not proven for Forge: green threads are not preempted. Proven on `0731e9d`: a main thread looping on `while (!field.done) {}` while a second thread sets the flag never finishes, where HotSpot exits at once; the loop's frame never reaches `loop_safepoint`, and that safepoint does not switch threads either. Fixed since: a thread that only spins now gives way at a loop checkpoint after 10 ms (checkpoints are no longer reset by calls and field accesses); the spin cases are in `conformance/Threads.java` and match HotSpot. Forge has not been booted again with the fix.

### A method handle could run another method (2026-12-25)

Forge 47.4.28 / 1.20.1 with 31 mods (8-core build host, one run) got through mod construction and registry events and stopped after 740 s in common setup: Quark's `setup` handler had run its `register` method. The VM's cache for `linkToVirtual` / `linkToInterface` kept the member index in bits that the link kind also used, so two members could share an entry and one method handle called the other's method. The index now sits above the kind; `conformance/Handles.java` calls eight handles of one shape and matches HotSpot. Also fixed: `getResourceAsStream` on a loader Java code made (every plugin's) read the class path instead of the loader's own jar, which left TAB without its default configs. Forge has not been booted again with the fixes.

Two more from running published plugins the same day. `HashSet` and `HashMap` keyed by a reflected `Method`, `Field` or `Constructor` missed equal members (equal, but hashed by identity), so Paper registered a public `@EventHandler` twice. And a host call into the plugin VM waited for every non-daemon thread, so a plugin with bStats metrics (most of them) hung the server at start; a call now returns when its own thread does and logs each thread it stops. SkinsRestorer then reached `Class.getDeclaredMethods0` through a method handle, which now answers for fields, methods and constructors, and `Constructor.getName` gives the class name; it still stops at an unimplemented `Server` call and a cast to Paper's `SimplePluginManager`.

### Forge 1.20.1 reaches level preparation (2026-12-25)

With the method handle and member hashing fixes, the same 31-mod Forge 47.4.28 server ran past the common setup stop, loaded recipes and data packs, started the server thread and reached `Preparing level "world"` at about 1,466 s and 18 billion bytecode steps (12-core build host, one run, cut off by its 1,500 s limit). A second run was stopped at about 2,600 s, still inside world preparation (biome climate and terrain noise math, one thread), so `Done` has not been seen. HotSpot on JDK 17 boots the same folder to `Done` in 37 s and logs the same four recipe parse errors.

## Blood JVM: the modded mod scan boots again (2026-12-25, Contabo 12-core)

The 43-mod NeoForge server (`run-pack`, ATM10 mod jars) had stopped about 19 s into boot, in mod scanning, since `keep compiled frames through allocation and host calls`: compiled code resolved an `anewarray` element class on top of its own live frames, which can run a Java class loader over them. It now takes only a site the interpreter's step has resolved. The same boot runs the whole 108 s it was given without a failure, to Minecraft's bootstrap with MixinExtras initialised; it has not been run to `Done` since. All conformance programs match.

On a NeoForge server `blood-mixin` is not what weaves: every logged run loaded `woven=0` classes, while the pack's own Sponge Mixin changed up to 2,549 (`PACK_WOVEN`). `run-pack` no longer pre-weaves NeoForge packs (3-4 s of each first boot). The [mixin scan](docs/mixin-scan.md) therefore measures the weaver on the `run-woven`/AOT path only, not what a modded server runs.

## Blood JVM: where a modded boot goes, and the block-shape probe (2026-12-25, Contabo 12-core)

In the saved 43-mod boot-and-join log (198 stack samples over 1,369 s) **42% of samples are block collision shapes and the block state cache**, then datapack codecs 14%, jar and path reads 10%, Mixin and ASM 7%, world generation 6%. `tools/probe/ShapeJoin.java` runs the game's own `Shapes.or` and `Shapes.joinIsNotEmpty`, 60,000 joins after warm-up:

| HotSpot | HotSpot `-Xint` | `blood-jvm` |
| ---: | ---: | ---: |
| 0.40 s | 6.4 s | 4.9 s |

`BLOOD_JVM_PROFILE=1` shows compiled code leaving at `invokedynamic` in `BitSetDiscreteVoxelShape.lambda$join$1` (956,000 times) and `lambda$join$2` (478,000), capturing lambdas made inside the join loops, and at `newarray` in `IndirectMerger.<init>` (267,000 at each of three sites), arrays whose length changes from call to call so the site's pool misses. Those two are the next compiler work.
