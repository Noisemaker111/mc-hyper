# blood-overworld

The overworld as Minecraft 1.21.1 generates it, exact to the last bit, from the game's own graph rather than by hand.

- `noises.blood` seeds a world's noises as the game does and lays them out for the kernels of [`blood-dropin`](../blood-dropin/README.md).
- `climate.blood` gives the biome of every 4x4x4 cell and answers `/locate biome` in the game's search order.
- `ground.blood` fills a chunk with stone, deepslate's noise, ore veins, water and lava; `surface.blood` lays the biomes' top layers, badlands pillars and icebergs; `carver.blood` cuts caves and ravines. `Ground.unsettled` lists the fluids that have yet to run.
- `zoom.blood` says which biome a block has, and how warm it is.
- `ground_1211.blood` and `climate_1211.blood` are generated: `oracle/ClimateTables.java` and `GroundTables.java` compile the game's density graph, surface rules and biome search tree with the drop-in's `TerrainGraph` and print them. Table layout: [docs/bridge.md](../docs/bridge.md), "Terrain tables".

Checked by the truth pack's `terrain/biomes`: 61 recorded chunks, 1,536 cells each; and by `oracle/GroundCheck.java`, which runs the game's own fill, surface and carvers offline: 54 chunks at seed 1211, one per overworld biome and the origin, are the same block for block, fluids to run included (2026-12-25).

Not here yet: ores, plants, dungeons, geodes and structures, and the room structures make in the ground. [`blood-worldgen`](../blood-worldgen/README.md) puts its own on this ground, and they are not stock's.
