# MC Hyper agent on ATM10 8.7 (NeoForge 21.1.268, 468 mods)

Agent at commit f6c1366, `mode=patch,shadow=all`, under `bun tools/bench.ts run --target pack:~/.mmt/packs/atm10-8.7/server --scenario load|heavy` on the shared linux-box (load 5 to 27): these runs prove behaviour only, their timings are not evidence.

- `verdict.txt`: shadow mismatches 0 on Load (deflate 15,951 calls checked, inflate 84) and Super-Heavy (deflate 61,383, inflate 496).
- `check.txt`: every found class graded `ok` against runtime (Mojang) names. `phys.vec3` and `phys.aabb` are `not-found` at run time though the jar has them: a mod's `@Mutable` accessor strips `final` from Vec3's x/y/z and AABB's six doubles, and the rules require final doubles. Discover-only rules, so nothing changes; tracking pass 2 now refuses a position type whose coordinates are not final as loaded.
- Entity tracking stays stock (`patches`: `skipped` on `ChunkMap$TrackedEntity`): `ChunkMap.move` was proved on the tracker's jar bytes, then the proof reran on the bytes the JVM was handed (after every mixin) and failed. Two mods' hooks rewrite the in-range flag after the squared-distance compare (a camera view can add a pair at any distance, a mod entity type is always tracked), so a pair outside the player's range can be added and the range mask must not skip it. No sweep was masked; the watcher set was not wrapped.
- Patched: network compression (`CompressionEncoder`/`CompressionDecoder` to libdeflate).
- Shutdown: ATM10 never finishes `stop` on this box, stock or with the agent: after "Saving worlds" the server thread spins in `ChunkMap.processUnloads` -> `scheduleUnload` (re-queues itself) at 100% CPU. Seen on stock Load 20261214-072610 as on every agent run; the runs were ended with SIGKILL after the measurement.
