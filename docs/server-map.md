# The server map

Jon (2026-12-14), after the real-lag research showed ATM10's worst lag sitting in mod code whose fixes wait on upstream PRs for months (Functional Storage #566, Pipez #309): "we have a map for client and we should have a map for the server, and extensive commands to find the unoptimized parts and fix it so we are a mod loader that fixes it, not on compile, but because we have pre-optimized that." Any version, any loader, down to 1.7.10.

The client side already works this way: mmt's Porting Map is JarPort's verdict over 9,581 mod × version hops, produced by one universal engine and kept as data. The server map is the same idea for speed. Universal finders and fix families run ahead of time over the mods people actually run. Each slow spot they find gets measured, fixed and proven, and it lands as a row of data. On a real server, MMT loads the fixes that are already proven for those exact jars and does no analysis at start-up.

## What a row is

One slow spot in one exact jar:

| field | example |
| --- | --- |
| jar | sha256 of the mod file as shipped, plus mod id and version for people |
| where | class, method, descriptor, and the bytecode shape hash the proof was made on |
| shape | the finder that matched, e.g. `linear-membership-in-loop` |
| cost | ms/tick on a named scenario that exercises it, profiler file in `results/` |
| fix | the fix family and its parameters |
| proof | shadow mismatches, oracle verdict, A/B ms/tick, all from the same job |
| status | `found`, `measured`, `fixed`, `proven`, `rejected (why)` |

Game-side rows (vanilla and loader code: entity tracking, compression, terrain) are keyed by the game jar's hash and come from the existing agent patches.

## How a server uses it

`-javaagent:mc-hyper.jar` (later `mmt server`, which also fits mods to the server's version and loader through JarPort) hashes each mod jar at start and looks it up. For every proven row it rewrites that method in memory as the class loads, after every mixin has been applied, so other mods' hooks keep running and no file in `mods/` changes. If the method no longer has the shape the proof was made on, for example because a different pack's mixin changes it, the row is skipped and that method runs stock. A jar that isn't on the map runs stock. Unsure means unpatched, as everywhere in this repo.

## Why this isn't per-mod code

Every finder and every fix family is structural. They match bytecode shapes and JDK collection calls, never mod or class names (rejected-fixes #7). The map is their output over a corpus, the way the Porting Map is JarPort's output. A new mod gets onto the map when someone runs the same commands on it, with no new code. Fixes change algorithms and data shapes (a hash set for a list used as one, incremental updates instead of whole rescans). They are never a cache in front of the slow code (rejected-fixes #16).

## Commands

Four commands, built in this order (M1 to M4) in a new tools folder named map. This doc names each one by its file once that file exists.

1. scan: takes a mods folder or jars and reads bytecode only, with no server, in seconds. It writes a `found` row for every match of every finder.
2. exercise: runs the lived-in base scenario (`docs/real-lag.md`) on a pack with the profiler. It attaches measured ms/tick to each found row and ranks them.
3. fix: applies one row's fix family in the agent with the shadow check on. It runs the oracle and the interleaved A/B and writes the verdict.
4. show: prints the map and builds the page, as the Porting Map does.

The map data is one committed JSONL per corpus, in a top-level folder also named map. Profiles and A/B rows stay in `results/` as usual.

## Finders and fix families, seeded from real ATM10 evidence

| id | shape | where it hurt (docs/real-lag.md) | fix | proof needed |
| --- | --- | --- | --- | --- |
| F1 | `List.contains`, `indexOf` or `remove(Object)` on a list that grows inside the same loop or call tree (a visited set or dedupe set kept in a list) | Functional Storage controller 32–50% of tick, 180 s watchdog tick; Pipez network rebuild O(N²) on every pipe placed | an insertion-ordered hash index kept beside the list (order and duplicates preserved), only when the element type's `equals` and `hashCode` agree (both overridden or neither) and the list never escapes the method or the owning object | static preconditions + shadow (run both, compare) |
| F2 | a whole-network walk started by every neighbour change or placement | Pipez `markPipesDirty`, ~200 ms per pipe past 2,000 pipes | update only the changed part of the network | shadow on every rebuild |
| F3 | a change notification (`setChanged`-like: marks dirty, notifies neighbours) called once per member in a loop | Sophisticated Storage controller 77–80% of thread | one notification per tick where the callee is proven idempotent within the tick | shadow + oracle |
| F4 | a full slot scan per insert/extract attempt | Create funnel on an Inventory Access Port 47.6%; Pipez extractors checking every destination slot | skip slots ruled out by the item's type before comparing stacks | shadow |
| G1 | game side: entity tracking per player move | ATM10 Super-Heavy's top cost; the agent's patch stays off on ATM10 because SecurityCraft and Ars Nouveau mixins hook `updatePlayer` | a prefilter that keeps every mixin's hook running for the pairs it calls them for | shadow + oracle |

## Stages

- M1 (now, three workers): F1–F4 finders and `scan.ts` over ATM10's 468 jars with a census; the lived-in base scenario in `bench.ts`; G1, the tracking patch composed with mod mixins.
- M2: `exercise.ts` ranks found rows by measured ms/tick on the lived-in base (needs a quiet machine).
- M3: F1 fixed in the agent with shadow and oracle, so the first proven rows land for ATM10's jars. Then F2–F4.
- M4: `show.ts` and the map page; `mmt server` as the front door in mmt (fit mods with JarPort, then start with the map).
- M5: corpus beyond ATM10 (the same top mods per loader × version that the Porting Map covers), older versions and loaders (RLCraft 1.12.2, 1.7.10).
