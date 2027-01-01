# `blood-dropin`: the library inside the Java drop-in

**Paused.** The Java drop-in is on hold. The code is kept, and nothing here is a claim that it works today. The layout of the terrain tables is still shared with [`blood-overworld`](../blood-overworld/README.md).

Blood kernels that a real Java Minecraft calls through [`agent/`](../agent/README.md). The package is written in Blood and exports C functions for Java's JNI; the one function of the system it calls itself is `madvise`. What those calls must keep to is in [docs/bridge.md](../docs/bridge.md).

Kernels that do not depend on Java live in [`blood-engine/`](../blood-engine/), which the Blood server uses too. The files here marked "binding" only hand Java's buffers to them.

| File | What it does |
| --- | --- |
| `jni.blood` | `mchyper.bridge.Native`, and the helpers the other exports use |
| `classes.blood` | One look at a class file as the game loads it: which of the agent's checks could apply |
| `terrain.blood` | Every block of a chunk's terrain: density functions, aquifers and ore veins ([tables](../docs/bridge.md#terrain-tables)) |
| `surface.blood` | Which block each stone of new land turns into, from the world's rules as a flat list of questions. It stops where only the game or a mod can answer |
| `path.blood` | A walking creature's whole path search, with the game's float arithmetic. It pauses where only the game can judge a shape |
| `ticks.blood` | A level's chunk tick, drawing the game's own random numbers. It stops wherever the game or a mod must act |
| `sweep.blood` | Which tracked entities one moving player starts or stops seeing |
| `minds.blood` | Which of a creature's behaviours could start, from its memories as bits |
| `visible.blood` | Which entities are surely off screen |
| `wire.blood` | Frames and compresses a batch of packets |
| `pages.blood` | Finds Java's heap and compiled code in the process's memory map and asks Linux for 2 MB pages there |
| `climate`, `collision`, `compression`, `lighting`, `movement`, `near`, `noise`, `pack`, `sight`, `spread`, `tracking`, `zoom` | Bindings to `blood-engine` |

NBT, event dispatch and ore placement have no kernel: what they work on are the game's and mods' own Java objects. [The agent's list](../agent/README.md#replaced-families) says which families run in Blood.

## Testing

```sh
blood test dropin         # from the repository root; if it hangs, `blood check` names the error that stops it compiling
bun agent/build.ts test   # the library under real Java
```

The Blood tests compare the kernels with plain scalar references. The comparison with the game's own classes is `bun agent/build.ts families`.

## Windows library

On Linux, `bun agent/build.ts` also cross-builds `mchyper.dll` with `lld-link`. It needs Microsoft's import libraries, which the build fetches once a machine with `xwin`, accepting Microsoft's license, and keeps in `~/.mmt/mc-hyper/windows-libs`. No workflow runs the result on Windows.
