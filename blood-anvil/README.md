# blood-anvil

This package reads and writes Minecraft's NBT data and Anvil region files (`.mca`), in Blood with no C. [`blood-server`](../blood-server/README.md) uses it for player, chunk and region files. A command-line tool, `mchyper-anvil`, checks, compacts, trims and searches worlds.

This is hand-written code, not derived from Minecraft's classes, and `reference.json` leaves it out of the port audit for that reason.

## Files

- `nbt.blood`: NBT as a tree you can read, change and write. All 13 tag types, Java's modified UTF-8, disk NBT with a named root, and the nameless root used on the network since 1.20.2. Writing back what was read gives the same bytes.
- `arena.blood` and `tape.blood`: two read-mostly forms for going through many chunks. The arena copies names and values into one buffer that is reused. The tape only points into the decompressed bytes, so those bytes must outlive it. Lists and compounds can be skipped through `end_idx`.
- `mca.blood`: region files. It reads GZip, Zlib and uncompressed chunks. It can write a whole compacted region, or patch one chunk into the first free space. Files are replaced in one step.
- `chunk.blood`: a 1.21.1 chunk as sections, palettes, biomes, height maps, light and block entities, either from the tree or straight from bytes.
- `world_tools.blood`: what the tool does. It looks through the Overworld, `DIM-1`, `DIM1` and `dimensions/<namespace>/<name>`, and their `region`, `entities` and `poi` folders.
- `cli.blood` has the tool's commands and `bench/` the program they are built into.

LZ4 chunks and chunks kept in a separate `.mcc` file cannot be decompressed here. `scan` counts such a chunk as corrupt although the game can read it.

## The tool

From the repository root:

```sh
blood build anvil_bench.main --release -o mchyper-anvil

./mchyper-anvil scan <world> [--top N] [--no-blocks]
./mchyper-anvil defrag <world> [--dry-run] [--remove-empty]
./mchyper-anvil trim <world> --min-inhabited <ticks> [--keep-spawn-radius <chunks>] [--keep-siblings] [--keep-empty-files] [--dry-run]
./mchyper-anvil find-block <world> <block id> [--contains] [--limit N]
./mchyper-anvil find-entity <world> <entity id> [--contains] [--limit N]
./mchyper-anvil find-nbt-key <world> <key> [--contains] [--limit N]
```

`<world>` is a world folder or one `.mca` file. Any other first argument, or none, runs a benchmark instead.

`defrag` and `trim` change the world in place. Stop the server, keep a copy, and look at `--dry-run` first.

- `defrag` packs chunks together without decompressing them. It keeps a chunk it cannot decompress, but drops one whose place or length in the file makes no sense.
- `trim` removes chunks that players spent fewer than `--min-inhabited` ticks near, and the matching entries in `entities` and `poi`. It keeps any chunk it cannot read and any with no `InhabitedTime`, so worlds from before 1.18 are not trimmed.
- `--keep-spawn-radius` is measured from chunk 0, 0, not from the world's spawn point. Without it nothing around spawn is protected.

## Tests

`blood test anvil` from the repository root. Most tests use data they make. The one that round-trips real region files looks for them under `~/.mmt/mc-hyper/worlds/` and checks nothing when they are not there.
