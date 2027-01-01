# What slows down player-built modded bases

**Paused.** This is about modpacks on real Java, which is on hold.

A fresh world with bots and summoned mobs does not slow down the way a real modded server does, because players build. This page says what to build instead, and describes the base that the tools can build. The causes come from public issue reports and profiles read in December 2026. The mods have changed since, so check a cause again before working on it.

## Causes

- **A storage bus on a large container of another mod** (AE2 on a Functional Storage or Sophisticated Storage controller). Each look at a slot searched a list, or each linked chest announced a change of its own, so the work grew with the square of the size.
- **Long pipe networks** (Pipez). Placing or breaking one pipe walked the whole network and searched a list at each step. Every extracting pipe then walked it again.
- **Full containers at the end of a pipe or funnel.** Every try checked every slot.
- **Item stacks that look for a path again each tick** while they wait (Mekanism's transporters).
- **Many creatures and dropped items.**
- **Single acts that stop the server**, such as placing that one pipe, or a bulk craft in an AE2 terminal on a very large store.

Most of this is one shape: a search through a list, or a walk over everything, repeated for each element. The [server map's finders](server-map.md#finders) look for it.

## Lived-in base

```sh
bun tools/bench.ts run --target pack:atm10-8.7 --scenario lived-in [--base pipes=4000,drawers=1700]
bun tools/base/console.ts --build [--base pipes=500]      # build it on a server you keep open for looking things up
```

The first command builds the base once into a template world, checks it, and runs it with bots above it and scripted acts. It needs the ATM10 8.7 server pack. Every size can be set with `--base`; the names and defaults are in `tools/targets.ts`. The code is in `tools/base/`: `plan.ts` (positions and commands, with no server), `build.ts` (types them on the console and checks the result), `actions.ts` (the scripted acts) and `ids.ts` (makes sure the pack has every block first).

- **A, pipes:** one long Pipez network that takes from full barrels and fills nearly full ones.
- **B, storage:** a Functional Storage controller with its drawers, an AE2 storage bus on it, and an import bus holding an item that fits nowhere.
- **E, creatures:** pens of animals, villagers, monsters and dropped items.
- **Acts,** in turn: a pipe is placed at the far end and later broken, a stack goes into the import bus, a player clicks the controller.

Not built: AE2 at scale with many buses (C), a Sophisticated Storage controller (D), Mekanism transporters (F) and idle multiblocks (G).

Three things to know when adding a part:

- Pipez walks its network on every neighbour update. Put barrels down before pipes, then each row by itself, then the joins.
- An AE2 import bus made from NBT alone moves only fluids. Set `enabledKeyTypes` as a bus placed by a player has it.
- `BlockPos` numbers in NBT are signed. An unsigned one links nothing and gives no error.
