# The drop-in's map of work families

**Paused.** The Java drop-in is on hold.

`tools/dropin-map.ts` sorts the samples of one profile of a modded Java client and server into named families of work, so that each can be looked at alone. [`agent/`](../agent/README.md#replaced-families) uses the same names: `worldgen-chunks.aquifer` is the aquifer part of `worldgen-chunks`.

| Family | What belongs to it |
| --- | --- |
| `worldgen-chunks` | Making and loading chunks: noise, biomes, features, structures |
| `lighting` | Block and sky light |
| `entity-tick` | Creatures: their minds, paths, movement, collisions, and who sees them |
| `block-entity-tick` | Blocks that tick, mods' machines among them |
| `fluid-random-tick` | Random and scheduled block ticks, water, neighbour updates |
| `world-io-nbt` | Region files, chunk data, NBT, compression |
| `net-protocol` | Packets and their encoding |
| `mod-loader-events` | Event buses, mixin hooks, loader code |
| `client-tick-input`, `chunk-meshing`, `render-draw` | The client's tick, building chunk models, drawing |
| `gc-memory`, `jvm-runtime` | Java's own work |

```sh
bun tools/dropin-map.ts --list-families
bun tools/dropin-map.ts --family entity-tick
bun tools/dropin-map.ts --json
```

The profile is `fixtures/dropin-map/atm10-truth.json.gz`, taken once from part of a modpack on one computer. It shows where that Java game spent its time, and nothing about the Blood server or client. The rules that sort samples are in `tools/lib/dropin-map.ts`.
