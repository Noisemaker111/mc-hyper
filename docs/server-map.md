# The server map

> **Reference (design written for the legacy stack).** The fix-loading described here targets the stopped Java/Rust server. The finders in `tools/map/` are still used, now aimed at the pure-Blood AOT pipeline: follow the [server-map skill](../.agents/skills/server-map/SKILL.md). Loader and oracle tooling lives in MMT (`modding-accelerator`).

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

MC Hyper's per-mod-hash AOT pipeline (`blood-mod-aot/` atop `blood-jvm/`) hashes each unmodified mod `.jar` at load and looks up proven structural optimization rows from the Server Map. For every proven row whose post-Mixin bytecode shape hash matches, the AOT compiler applies the structural rewrite while lowering bytecode to cached native Blood code, keeping every mod's hooks intact and leaving files in `mods/` untouched. If the bytecode shape no longer matches (for example because another pack's Mixin altered the method), the row is skipped and the method lowers stock. A jar not on the map runs stock. Unsure means unpatched. *(Earlier prototype tooling also applied Server Map rows via the archived `-javaagent:mc-hyper.jar` baseline.)*

## Why this isn't per-mod code

Every finder and every fix family is structural. They match bytecode shapes and JDK collection calls, never mod or class names (rejected-fixes #7). The map is their output over a corpus, the way the Porting Map is JarPort's output. A new mod gets onto the map when someone runs the same commands on it, with no new code. Fixes change algorithms and data shapes (a hash set for a list used as one, incremental updates instead of whole rescans). They are never a cache in front of the slow code (rejected-fixes #16).

## Commands

Four commands, built in this order (M1 to M4) in a new tools folder named map. This doc names each one by its file once that file exists.

1. `bun tools/map/scan.ts <mods dir | jar>... --out map/<corpus>.jsonl [--expect map/<corpus>.expect.json]` reads bytecode only, with no server. It writes a `found` row for every match of every finder (see Finders below). `bun tools/map/inspect.ts <rows> --mods <dir> [--finder F1] [--random N --seed S | --top N | --class <text>]` prints rows with an annotated disassembly for hand-checking.
2. `bun tools/map/exercise.ts map/<corpus>.jsonl --target <target> [--scenario lived-in] [--out map/<corpus>.jsonl]` (or offline `--profile <collapsed> --bench <result.jsonl>`): runs the lived-in base scenario (`docs/real-lag.md`) on a pack with the profiler, attaches measured `ms/tick` to each matching `found` row, ranks them, and surfaces unmapped hot methods.
3. `bun tools/map/fix.ts map/<corpus>.jsonl --mods <mods-dir> [--finder F1] [--out map/<corpus>.jsonl]`: plans structural fixes (starting with `F1-indexed-list` allocation-site specs carrying `pc` + `shapeHash`) for MC Hyper (`-javaagent:mc-hyper.jar=map=<file>`) to apply with post-mixin shape checks and runtime shadow verification.
4. `bun tools/map/show.ts map/<corpus>.jsonl [--html <file.html>]`: prints the map breakdown (by status, finder, measured hotspots, planned/proven fixes, and top mods) and optionally writes a standalone HTML report.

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

## Finders (M1)

`tools/map/` holds the scan: `tools/lib/jar.ts` reads zips and class files (shared with `tools/mixins.ts`), `bytecode.ts` builds each method's control-flow graph, natural loops and a value-provenance dataflow, `finders.ts` matches F1–F4 per jar on worker threads, and `corpus.ts` settles each candidate against every mod jar, the pack's `libraries/` folder and the JDK's `java.base` (type hierarchy, `equals`/`hashCode`, which callers loop). Nested `META-INF/jarjar` jars are scanned as their own mods. Rows carry the jar's sha256, mod id and version from its metadata, class, method, descriptor, pc, a shape hash (sha256 of the normalized instruction stream) and the finder's facts. The finder logic names only JDK types; `tools/lib/map.test.ts` fails on any mod, package or game name in it and checks one positive and one negative fixture per finder (`tools/map/fixtures/src`, compiled by `bun tools/map/fixtures.ts`).

What each finder matches:

- F1 `linear-membership-in-loop`: `contains`, `indexOf`, `lastIndexOf` or `remove(Object)` on a receiver whose type is a `List`, `Queue` or `Deque` and not a `Set` or `Map`. Two variants. visited-list: the call runs in a loop (here, in a lambda run by a JDK iterating call, or in a callee of a loop in the same jar), and the same list is added to in that loop or its call tree. held-list-per-call: the list is a field or a stable getter chain of the object (not a local, not per element), and the method is called in a loop of a caller, in this jar or another (Functional Storage's `contains` has no loop and no growth of its own; the loop is every other mod's per-slot `getStackInSlot`). Facts: the call, the list's key, kind and static type, the loop (self, caller with the path, or other-jar), the growth sites, the element's static type with its `equals`/`hashCode` verdict (both, neither, equals-only and hashCode-only block the fix, unknown for interfaces and unresolved types), and whether the list escapes (returned, stored elsewhere, passed out). Score = loop depth × max(1, growth sites).
- F2 `whole-network-walk-per-change`: a loop takes from a collection (`poll`, `pop`, `remove`, `next`) that the same loop adds to, i.e. a worklist walk, and its method is reached (within 4 calls) from an overridable instance method that another class can call back. The entry callbacks are listed; neighbour-change and tick callbacks are not told apart yet.
- F3 `notify-per-member`: a no-argument `void` call on a receiver that does not change across the loop (or on `this` inside a per-element chain), whose callee is repeat-safe: within 3 calls it never adds to or takes from a collection, never stores a field from its own value, a counter or a new object, and never writes an array. That is the "marks dirty, notifies" shape; `push`/`pop`-like callees (3,414 candidates on ATM10) are dropped.
- F4 `full-slot-scan-per-attempt`: a loop whose counter is compared against `R.m()I` on a non-JDK object, calls `R.n(i, …)` per index, compares or passes a value that is fixed across the loop (the attempt: an item, a predicate) against each slot's value, exits early on success, and itself runs per attempt (a nested loop, a caller's loop, or a loop in another jar). Containers that are `Iterable` or `CharSequence` are dropped (lists, NBT lists, strings).

ATM10 8.7 census (`bun tools/map/scan.ts ~/.mmt/packs/atm10-8.7/server/mods --out map/atm10-8.7.jsonl --expect map/atm10-8.7.expect.json`, 2026-12-14): 468 jars (94 nested, 15 duplicate copies skipped), 141,477 classes, 1,146,337 methods, 0 analysis errors, 2,149 rows.

| finder | rows | methods | mods | split |
| --- | ---: | ---: | ---: | --- |
| F1 | 714 | 578 | 151 | held-list-per-call 477, visited-list 237; element equality both 411, neither 174, unknown 127, equals-only 2; escapes 441 |
| F2 | 71 | 66 | 34 | |
| F3 | 1,049 | 845 | 154 | callee declared in this jar 776, library 163, JDK 59, another mod 51 |
| F4 | 315 | 290 | 92 | per attempt: caller loop 175, nested loop 106, other jar 34 |

All seven expected cases in `map/atm10-8.7.expect.json` match (the scan exits 1 on a miss): Functional Storage `ControllerInventoryHandler.getStackInSlot`/`insertItem`/`extractItem` (F1 held-list, loop in other jars, element `IItemHandler`: unknown, an interface, so the fix needs the runtime class), Pipez `PipeTileEntity.addToDirtyList` (F1 visited-list, `ArrayList` and `LinkedList` of `BlockPos`, equality both) and `markPipesDirty` (F2), Sophisticated Core `ControllerBlockEntityBase` setting `setChanged()` per storage through `onLoad` → `forEach` → `Optional.ifPresent` (F3), Create `ItemHelper.extract` (F4, nested loop).

Time: 144.6 s wall, 89.7 s user + 9.7 s system CPU, 8.3 GB peak RSS on the build host at load 41 on 8 threads (ARK servers, other builds). That is not a timing claim. The slowest jars alone take 3.2 s (minecolonies) and 5.4 s (ars_nouveau) of CPU, so a quiet 8-core machine should finish in roughly 15 s; it needs a `compute --need quiet` run to say so.

F1 hand-check (`bun tools/map/inspect.ts map/atm10-8.7.jsonl --mods <mods> --finder F1 --random 20 --seed 7` and `--top 10`), each row judged from its disassembly as a real O(n²) risk on a running server, the real shape with small n or off the tick path (load, GUI build, datagen), or a false positive (the list is bounded and tiny, or GUI-only):

| sample | real risk | real shape, small n or off-tick | false positive |
| --- | ---: | ---: | ---: |
| random 20 | 3: Functional Storage `extractItem`; Eternal Starlight `StarlightGolemSmashPhase.tick` (a `BlockPos` visited list in an entity tick); Flywheel `Storage.remove` per removed visual (client) | 6: Bouldershroom growth, MineColonies recipe inputs and concrete-mixer load, SecurityCraft linked blocks on load, Astral Sorcery datagen, Copycats creative-tab ordering | 11: slot-index lists, tooltip and GUI lists, shaded Lucene segment lists, config tiers, bounded state history, small blacklists |
| top 10 by depth × growth | 3: MineColonies `BlueprintFrameIterator.<init>` ×2 (dedupe list in triple loop, per blueprint); RFTools Storage `StorageScannerTileEntity.inventoryAddNew` | 1: SFM `CodeCompletionCore.collectFollowSets` (editor, small) | 6: `Direction` list (≤6), LaserIO filter-tag lists ×5 |

So 15% of random F1 rows and 30% of the top 10 are real risks; 45% and 40% have the real shape. The main false-positive source is a list that is bounded by construction (6 directions, a filter card's tags, a few config entries), which bytecode alone cannot tell from an unbounded one. M2's measured ms/tick is what ranks them; the static score is not a ranking.

Known gaps:

- Receivers typed only as a mod's own `List` subclass (e.g. a fastutil or game list) count only when the hierarchy resolves to `java/util/List`; elements typed as interfaces get `unknown` equality.
- F2 finds worklist walks, not recursive ones (a walk by recursion has no loop to match).
- F3 and F4 were not hand-checked to an FP rate in M1; their counts are candidates for M2 to rank.
- Held-list size is unknown statically; the bounded-list false positives above need M2's measurement or a size fact.
