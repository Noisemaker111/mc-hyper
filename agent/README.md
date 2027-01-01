# The Java drop-in's agent (`agent/`)

**Paused.** Work on the Java drop-in is on hold. The code is kept, and nothing here is a claim that it works today or that it makes a server faster.

This is the Java half of the drop-in. Minecraft and every mod keep running on real Java, and this agent replaces chosen pieces of the game's code: some with kernels written in Blood ([`blood-dropin/`](../blood-dropin/README.md)), some with other Java. `bun agent/build.ts` makes one file, `build/mc-hyper.jar`. Anything it cannot prove safe to replace stays the game's own code.

## Starting it

Put `mc-hyper.jar` in `mods/`, or pass `-javaagent:mc-hyper.jar[=options]`. The ways in are in `src/launch`:

| Loader | How it starts |
| --- | --- |
| Fabric, Quilt | `FabricStart`, a `preLaunch` entry point, loads the same jar as an agent into the running JVM |
| NeoForge, Forge on ModLauncher | `ModLauncherStart`, the same way |
| Forge 1.12.2 | `ForgeLegacyStart` and `ForgeLegacyTransformer` register a class transformer with LaunchWrapper. There is no agent, so whatever needs Java's `Instrumentation` is off |
| Anything else | `-javaagent` |

- The Fabric and ModLauncher classes are compiled for Java 17, so older Java needs `-javaagent`.
- On Linux the jar attaches to its own JVM through HotSpot's socket. Windows has no such socket, so a short-lived second JVM attaches with the JDK's `jdk.attach` module; a runtime without that module prints `NOT RUNNING`.
- It prints `[mc-hyper] started from ...` when it runs, `NOT RUNNING` when it could not start, and `ENGINE OFF` when the Blood library did not load. In the last two cases the game is untouched.
- The jar holds the Blood library for x86-64 Linux and Windows, built for x86-64-v3. An older processor, macOS and ARM leave the game stock. The Windows library is cross-built on Linux, and no workflow runs it on Windows.

## Commands

LIBRARIES is an installed NeoForge server's `libraries` folder and REGION a saved `.mca` file.

| Command | What it does |
| --- | --- |
| `bun agent/build.ts` | Builds the jar. The build fetches what it lacks: JDKs, ASM and, for the Windows library, [Microsoft's import libraries](../blood-dropin/README.md#windows-library) |
| `bun agent/build.ts test` | Unit tests on Java 8, 17, 21 and 25, each once on the JDK's zlib and once on the Blood library |
| `bun agent/build.ts families LIBRARIES REGION [NAME...]` | Every bench in `bench/`: the game's own code on fixed real inputs, plain Java against the drop-in. First every class of the game is framed as Mixin does it, patched and put through Java's verifier (`WovenCheck`). Exits 1 when a class is refused, an outcome differs or a family is not faster |
| `bun agent/build.ts client CLIENT REGION [NAME...]` | The same for the client's families in `bench-client/`. CLIENT is a folder with an installed NeoForge client's libraries, the game's among them, and Sodium's jar |
| `bun agent/build.ts bench LIBRARIES REGION` | The noise and deflate kernels against the game's classes and the JDK's zlib |
| `bun agent/session.ts score` | Replays recorded player sessions with the drop-in and compares the outcome ([session/README.md](session/README.md)) |
| `bun agent/matrix.ts list` | Names the real servers that `check TARGET` starts with the jar in `mods/`: bare loaders and full packs on 1.12.2, 1.20.1 and 1.21.1 |
| `bun agent/smoke.ts --target T [--bot DIR]` | Starts a server stock, in discover mode and in patch mode, joins a bot, stops it and compares the error lines. Needs `systemd --user` |
| `bun agent/client.ts CLIENT [plain\|dropin] [--seconds N] [--options a,b]` | Starts a real modded client once on a virtual display (Linux with Xvfb) and says which families ran and why others did not |
| `bun agent/hooks.ts MODS CLASS,... METHOD,...` | Which of a pack's mods hook these methods of the game |
| `java -jar build/mc-hyper-engine.jar discover JAR... [--out F]` | Runs the rules over server jars without starting them |
| `java -jar build/mc-hyper-engine.jar track JAR` | The tracking loops the tracking patch would rewrite, and why others stay stock |
| `java -jar build/mc-hyper-engine.jar facts JAR CLASS...` | The facts the rules see for those classes (internal names) |
| `bun agent/check.ts MANIFEST...` | Grades what the rules found against Mojang's mappings. Exits 1 on a wrong class |
| `bun agent/verdict.ts OUT_DIR...` | Reads the manifests of patched runs. Exits 1 on any wrong answer |

The workflow [`dropin.yml`](../.github/workflows/dropin.yml) can be started by hand: `gh workflow run dropin.yml --ref BRANCH`, with `-f mode=` one of `check`, `matrix`, `packs`, `speed`, `all` or `sessions`. Its last published result is on the branch [`dropin-score`](https://github.com/Noisemaker111/mc-hyper/tree/dropin-score).

`prof.ts`, `stage.ts`, `absum.ts` and `speed.ts` read or make timings; each explains itself at its top.

## Replaced families

A family is one piece of the game's code and what stands in for it. The comments in `bench/` call this list FAMILIES. Each has a patch in `src/main/java/mchyper/patch`, usually a class in `bridge/` that the patched code calls, and sometimes a class in `src/game` that has to live in the game's own package. "Java" means that no Blood runs and only the Java is different.

The same rules hold for all of them:

- A family runs only when every method it stands in for is the game's own code, apart from mods' hooks that were read (see [what a pack's mods switch off](#what-a-packs-mods-switch-off)). Otherwise it stays stock and the log says why. Most were written from 1.21.1 and stay stock on other versions; those found by shape alone (`patch/Structural`) can match others.
- Most families also run the game's code on a sample of their calls and compare (`bridge/Shadow`). One wrong answer turns the family off for the rest of the run. A few cannot be checked that way, and the table says so where it matters.

### World generation

| Family | Runs in | What it replaces |
| --- | --- | --- |
| `worldgen-chunks.terrain` | Blood | Every block of a new chunk: density functions, aquifers and ore veins ([tables](../docs/bridge.md#terrain-tables)). Where the game's fill loop and block writes are its own, sections are written whole; else the game's loop places Blood's blocks, so mods' hooks in it still run. A world is taken only if each of its density functions is known and gives the game's bits at test points. Structures' pressure on the ground is asked only within their reach (`BeardPatch`) |
| `worldgen-chunks.column-height` | Blood | How high land not made yet will be, which structures ask |
| `worldgen-chunks.climate-search` | Blood | `Climate.RTree.search`, the lookup behind every multi-noise biome |
| `worldgen-chunks.biome-sampler` | Blood | `Climate.Sampler.sample`, a whole section's cells at a time |
| `worldgen-chunks.biome-corner` | Blood | Which of the eight corners around a block its biome comes from |
| `worldgen-chunks.surface` | Blood | `SurfaceSystem.buildSurface`. The rule tree becomes a flat list of questions a biome. A mod's own rule is asked of the mod |
| `worldgen-chunks.surface-lane`, `.carver-lane` | Java | The worker that made a chunk's terrain goes on with its surface and caves. The game's queue passes over the chunk later. The cave step takes one number from a shared row of seeds and never uses it; it is still taken at the chunk's old turn, or every creature born in between would change |
| `worldgen-chunks.features-beside` | Java | Ores, trees and plants of chunks three or more apart run at the same time. Only features of the game that were read do; mods' features, trees and structures take turns. Off with fewer than three processors. The recorded sessions make land on one thread, so they do not test this |
| `worldgen-chunks.land-reads`, `.ground-layers`, `.face-spread`, `.placement-walk`, `.ore-vein` | Java | The lookups of blocks and heights that features spend their time on |
| `worldgen-chunks.ready-chunk`, `.biome-list` | Java | Asking the server thread for a chunk that is already there, and TerraBlender's list of biomes |

### Creatures and players

| Family | Runs in | What it replaces |
| --- | --- | --- |
| `entity-tick.block-collision` | Blood | The scan in `BlockCollisions`. Each section used gets a small map in Blood's memory, kept current by a hook on every block write; several families below read the same maps |
| `entity-tick.movement` | Blood | `Entity.collide` and the ground check against whole blocks. Slabs, fences, mods' shapes, the world border and entities that can be bumped into are left to the game |
| `entity-tick.free-space`, `.block-maps` | Blood | "Is there room in this box?", and making the maps from a section's packed numbers |
| `entity-tick.fluid-check`, `.fire-check`, `.inside-blocks`, `.wall-check`, `.path-hazards` | Blood | What a creature asks about the blocks around it. Only "nothing there" is answered. Looking at a block also marks its chunk as used, and the order of those marks decides the order chunks are worked through, so chunks are still asked for in the game's order |
| `entity-tick.nearby-search` | Blood | Which entities are in this box, in the game's order |
| `entity-tick.line-of-sight` | Blood | Whether one creature sees another |
| `entity-tick.path-search` | Blood | The whole search of a walking creature. It pauses where only the game can judge a shape. Swimmers, fliers and mods' own evaluators stay the game's |
| `entity-tick.brain` | Blood | Which of a creature's behaviours could start, from its memories as bits |
| `entity-tick.who-sees-whom` | Blood | The question `ChunkMap.move` asks for each moving player. The game's own loop runs only for entities whose answer changed |
| `entity-tick.tracking-sweep` | Java; pass 1 calls Blood | The same sweep by another route, for when a mod changed the code above ([how](#entity-tracking)) |
| `entity-tick.flee-search`, `.target-search` | Java | A search looks only at the kinds its rule can accept, read from the rule's own bytecode |
| `entity-tick.long-jump`, `.block-search`, `.poi-search`, `.shape-overlap`, `.riders`, `.attribute-lookup`, `.advancement-sight` | Java | Repeated lookups and list building in the game's own code |
| `chunk-tick.walk` | Blood | A level's chunk tick: which chunks tick, spawn attempts that cannot succeed, and the picks of random ticks. It draws the game's own random numbers in the game's order and stops wherever the game or a mod must act |

### Blocks, items, saving, network, client

| Family | Runs in | What it replaces |
| --- | --- | --- |
| `lighting.increase` | Blood | The increase half of light propagation. Exact shapes of vanilla's or NeoForge's 1.21.1 code only |
| `lighting.lamps` | Java | Finding a chunk's lamps |
| `fluid-random-tick.water-spread` | Blood | Which way water flows. `.still-water` and `.water-next` are Java |
| `block-tick.scheduled-queue` | Java | The queue of scheduled ticks. It repeats Java's `PriorityQueue` step for step, because a save writes the ticks in the order they lie there |
| `block-tick.leaf-distance`, `.neighbour-updates` | Java | Leaves' distance to a log; updates nothing waits for run at once. Neighbour updates are not compared while they run, because an update cannot run twice |
| `block-entity.recipe-search` | Java | Only recipes that take the first item held are tried (`known-recipes.txt`) |
| `game-objects.tag-check`, `.stack-size` | Java | Answers kept beside the object that is asked |
| `world-io-nbt.section-pack` | Blood | `PalettedContainer.pack` |
| `world-io-nbt.section-tags`, `.streams` | Java | A section's tags for a save, and the game's NBT reader and writer over memory. Tags must stay the game's Java objects, so there is nothing to hand to a kernel |
| `net-protocol.batch` | Blood | Each packet is encoded once; one call frames and compresses the batch. A handler that is not the game's own keeps a connection stock. Java 9 and later |
| `net-protocol.long-arrays`, `.wake` | Java | One copy for a packet's list of long numbers; packets sent without a flush do not wake the network thread |
| Packet and chunk compression | Blood | The patches `zip-swap` and `stream-swap`, found by [rules](#rules-srcmainresourcesmchyperrulesjson) |
| `event-dispatch`, `empty-streams` | Java | NeoForge's event bus, and streams over empty lists |
| `client-frame.entity-visibility` | Blood | Which entities are surely off screen |
| `client-frame.sky-colour`, `.cache-sweep`, `section-mesh.buried-blocks` | Java | The biome blend of sky and fog, and two pieces of Sodium |

Beside the families, `agent/Compiler` keeps HotSpot's optimising compiler off code the drop-in replaces and off class loading, and `bridge/Pages` asks Linux for 2 MB memory pages for Java's heap.

Left alone on purpose, because skipping it could be seen: `LivingVisibilityEvent` and `LivingChangeTargetEvent`, which mods get for every candidate; the random numbers a goal draws; and ticks of blocks and fluids themselves, which are the game's or a mod's own code.

## Adding a family

A bench on plain game classes does not show whether a family runs in a real pack, because a mod's hook in a method you pin keeps it off. So first list the hooks with `bun agent/hooks.ts MODS CLASS,... METHOD,...`, read each one, and handle it or name it in `known-hooks.txt` with why it is harmless. Later, play the recorded sessions and read the family's line: `calls` 0 means it never ran. [docs/dropin-map.md](../docs/dropin-map.md) says where the time goes.

1. `agent/bench/<Name>Family.java` runs the game's own classes on fixed real inputs (`args`: libraries folder, region file), times them with `Meter`, and ends with `Meter.print(part, units, digest of everything the game would see)`. Get it passing on plain Java first. If it needs NeoForge's build of the game, add its name to the list in `build.ts`.
2. `patch/<Name>Patch.java` extends `FamilyPatch`; add one line to `FamilyPatch.ALL`, whose order matters. Prove the shape on the bytes given and stay stock with a reason otherwise. To call a method of the game's that is not public, use `Hooks.door`. Never change its access, because a mod may override it or have one of the same name.
3. `bridge/<Name>.java` is what patched game code calls. List it in `game-classes.txt`. Its `native` methods live in `bridge/<Name>Native.java`. Sample against stock with `Shadow`.
4. `blood-dropin/<name>.blood` is the kernel, with its `@export("Java_mchyper_bridge_<Name>Native_...")` functions. Each unit is ported from game code and cites it. A native call that answers 0 stopped inside Blood ([traps](../docs/bridge.md)); treat it as "stock does this one".

A call into Blood has a fixed cost, so cross with whole columns, chunks or batches.

## What a pack's mods switch off

`patch/Hooks` compares a pinned method with the one in the game's jar. Every original instruction must be there in order, and what a mixin added may only be a hook listed in `known-hooks.txt` by mixin, method and code hash. An unknown hook leaves the family stock, and the log prints the line to add once the hook has been read. To see what stands in the way without starting the pack for each try:

1. Start the pack once with the agent option `dump=wanted`. Every class a family looks at, with every mod's changes in it, is saved to `OUT/classes`.
2. `java -javaagent:build/mc-hyper.jar=out=DIR agent/tools/Judge.java OUT/classes FOLDER` hands those classes to the real agent again. FOLDER is a server's or a client's. `DIR/mc-hyper.log` names each hook in the way.
3. Read the hook's code. If it cannot change the answer, add it to `known-hooks.txt` with the reason.

The other lists of code that was read, all in `src/main/resources/mchyper`: `terrain-pins.txt` and `known-surface.txt` (the game's methods that kernels repeat), `known-shared.txt` (mods' code that may run off the queue), `known-recipes.txt` and `structure-terms.txt`.

## Agent options

Comma-separated after `=`:

| Option | Meaning |
| --- | --- |
| `mode=discover\|patch` | Only report what the rules find, or patch too (default) |
| `out=DIR` | Where the manifest and `mc-hyper.log` go (default `./mc-hyper`) |
| `backend=native\|java\|off`, `native=PATH` | The Blood library (default: the one in the jar), the JDK's zlib, or nothing |
| `shadow=all\|WARMUP/EVERY` | How many calls are compared with stock. Default `16/64`: the first 16, then 1 in 64 |
| `deflateMin=N` | Smaller inputs stay on zlib |
| `track=off`, `trackMin=N`, `trackPass=1\|2`, `trackFastAdd=off` | Entity tracking: off; sweeps under N entries stay stock (default 512); which pass (default 2); send every add and remove to the watcher set |
| `pages=off` | Do not ask Linux for huge pages |
| `dump=a.b.C+d.e.F\|wanted\|all` | Save classes as the JVM is handed them, after every transform and mixin |
| `fault=deflate+inflate+track+climate+trackpos` | Break the named results on purpose, to prove that the comparison catches it |
| `rules=FILE` | Other rules than the built-in ones |
| `map=FILE`, `mapMode=`, `mapVerifyJar=` | The server map ([docs/server-map.md](../docs/server-map.md)) |

## How it fits together

- `launch/Boot` puts the nested engine jar on the bootstrap class path and starts `Agent` there, so every class loader sees one copy of `mchyper.*`. Any failure prints one line and leaves the server stock.
- `Agent.transform` sees every class any loader defines. `bridge/Classes` reads its constant pool in Blood and says which checks could apply, so Java parses only those classes.
- `discovery/Discovery` keeps the candidates for each rule. Rules that depend on others are resolved when the manifest is written.
- `patch/ZipSwap` turns `new Deflater` and `new Inflater` in a proven packet codec into subclasses that run whole buffers through Blood and hand any other use to the stock code they extend. `patch/StreamSwap` does the same for a chunk's zlib streams; truncated or corrupt data is replayed through the stock stream, so the game sees the same bytes and the same error. Gzip (`level.dat`, player data) and LZ4 stay stock.
- The Java 9 and later code is in `src/java9`. It is stamped as Java 8 class files, because Forge 1.12.2 scans every jar with an ASM that rejects newer ones. ASM is shaded into the jar under another name for the same reason.

### Entity tracking

`patch/TrackSweep`, `TrackShape`, `TrackPass2`, `Sym` and `bridge/Track`, `TrackStore`, `SeenSet`. Needs Java 15 and the Blood library.

- **The proof.** `Sym` runs a method on expression trees instead of values. `TrackShape` uses it to prove that the update of one entity for one player is a squared-distance test whose bound depends only on the player, and that its out-of-range path does nothing but remove the player. `TrackSweep` then rewrites the loop that calls it. The proof is repeated on the bytes the class is defined with, after every mixin; if it fails there, the sweep stays stock before its first run.
- **Pass 1** reads every entity's position for each sweep and makes one Blood call that marks a superset of the entities in range. A pair that is not marked, and whose player is not already watching, is a proved no-op.
- **Pass 2** (the default) keeps each entity's x and z in arrays. The class that declares the position is rewritten so that every write tells `TrackStore`, and the watcher set is wrapped so that each add and remove flips one bit. A sweep then skips a pair without touching the entity. `patch/Writes` notes, as classes load, which ones write a position's coordinates from outside; a writer that appears later stops the store.
- **With mods' hooks** in the out-of-range path the strict proof fails. Then only the compare is proved, and a copy of the update (`mchyper$far`) with that compare fixed to "out of range" runs for skipped pairs, so every hook still runs in order.
- **It rests when it cannot help.** After 128 sweeps that skipped under a third of their pairs, sweeps run stock for 4,096 and then try again.
- Not proved, and said in the manifest: calls before the compare have no side effects, the position type is not subclassed with other arithmetic, and an entity's own range is not negative. The trackers of 1.12 to 1.17 do not match and stay stock.

## Rules (`src/main/resources/mchyper/rules.json`)

A rule finds a class of the server by what every version shares. It never names a Minecraft or mod class, method or field. It names JDK and library calls (`java/util/zip/Deflater.deflate`, `io/netty/...`), shapes and constants. `{rule.id}` means the class another rule found, and `$self` the class under test.

| Key | Meaning |
| --- | --- |
| `id`, `title`, `confidence`, `note` | Text for the manifest; `note` says why a found class stays stock |
| `patch` | The patch to apply (`zip-swap`, `stream-swap`); without it the rule only reports |
| `max`, `prefer` | At most `max` classes may match, or all are rejected as ambiguous. `prefer: mostReferenced` keeps one that is referenced far more often than the next |
| `anchor` | Conditions on the class alone, checked as it loads and used to skip most classes unparsed |
| `require` | Conditions that must all hold; may use `{rule.id}` |

Conditions: `extends`, `implements`, `news` (constructs), `calls` (all of `owner.name` or `owner.name(desc)`), `callsAny`, `uses`, `fields {desc, static, final, count}`, `method {...}`, `ints` and `longs` (constants used), `anyOf [...]`, `not`, `interface`. `method` matches by `desc`, `descContains`, `returns`, `params`, `paramCount`, `static`, `ctor`, `calls`, `callsAny`, `news`, `loop`, `clockCalls`, `dcmp`, `dmul`, `darith`, `ownDoubleReads`, `ints`, `longs` and `maxInstructions`; `count` says how many methods must match, and `label` and `why` go into the manifest.

A new rule is done when `discover` finds it on jars of every supported version and `check.ts` grades each result `ok`. Add the official name to `EXPECTED` in `check.ts`.
