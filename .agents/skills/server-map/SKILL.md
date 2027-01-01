---
name: server-map
description: Paused mod work. Scans mod jars for slow bytecode shapes, checks the finders, and plans structural fixes that the Java drop-in can apply. Use only when asked to work on tools/map/ or map/.
---

# Server map

**Paused.** Mods, modpacks and the Java drop-in are on hold. Do not start work here unless the owner asks for it.

What the map is, its commands, its finders and what they cannot tell are in [`docs/server-map.md`](../../../docs/server-map.md).

When you change `tools/map/`:

- Match bytecode shapes, loops and JDK calls only. Never name a mod, a game class or a version in a finder or a fix.
- Run `bun test tools/lib/map.test.ts` after every edit. After editing `tools/map/fixtures/src/**`, compile the fixtures again with `bun tools/map/fixtures.ts`.
- A fix has to check the jar's hash and the method's shape after every mixin, and leave the method alone when either differs.
- Change the algorithm or the shape of the data. Never put a cache that can go stale in front of slow code.
- A row is `proven` only after the fix ran beside the original on the real jar and agreed.
- Only the drop-in applies map rows today. `blood-mod-aot` and the Blood server do not read them.
