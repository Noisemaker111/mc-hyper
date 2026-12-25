# blood-overworld

The overworld as Minecraft 1.21.1 generates it, exact to the last bit, from the game's own graph rather than by hand.

- `noises.blood` seeds a world's noises as the game does and lays them out for the kernels of [`blood-dropin`](../blood-dropin/README.md).
- `climate.blood` gives the biome of every 4x4x4 cell and answers `/locate biome` in the game's search order.
- `climate_1211.blood` is generated: `oracle/ClimateTables.java` compiles the game's density graph and biome search tree with the drop-in's `TerrainGraph` and prints them. Table layout: [docs/bridge.md](../docs/bridge.md), "Terrain tables".

Checked by the truth pack's `terrain/biomes`: 61 recorded chunks, 1,536 cells each. The ground itself still comes from [`blood-worldgen`](../blood-worldgen/README.md) and is not stock's yet, so an ocean biome can lie over dry land.
