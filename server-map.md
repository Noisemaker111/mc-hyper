# The server map

**Paused.** This is work on mods, which is on hold. The code is kept, and nothing here is a claim that it makes a server faster.

The server map is a list of slow code shapes found in mods' jars. Tools read the bytecode of a folder of mods ahead of time and write one row for each place they find. A fix belongs to a shape, never to a mod, so a new mod needs no new code.

## A row

One line of JSON in `map/<corpus>.jsonl`; the type is `Row` in `tools/map/corpus.ts`.

| Field | What it holds |
| --- | --- |
| `jar` | The jar's SHA-256, its file name, and the mod's id and version |
| `where` | Class, method, descriptor, place in the bytecode, and a hash of the method's shape |
| `finder`, `shape`, `facts`, `score` | Which finder matched, what it saw, and a rough order. The score is not a measure of time |
| `status` | `found`, `measured`, `fixed`, `proven` or `rejected` |
| `cost`, `fix`, `proof` | Added by later steps |

## Commands

```sh
bun tools/map/scan.ts <mods folder | jar...> --out map/<corpus>.jsonl [--expect map/<corpus>.expect.json]
bun tools/map/inspect.ts map/<corpus>.jsonl --mods <folder> --finder F1 --random 20 --seed 1
bun tools/map/exercise.ts map/<corpus>.jsonl --target <target> --scenario lived-in --out map/<corpus>.jsonl
bun tools/map/fix.ts map/<corpus>.jsonl --mods <folder> --finder F1 --out map/<corpus>.jsonl
bun tools/map/show.ts map/<corpus>.jsonl [--html <file>]
```

1. **`scan`** reads bytecode only and starts no server. `--expect` names rows that have to be found, and the scan exits 1 when one is not.
2. **`inspect`** prints rows with their method's bytecode, for checking by hand.
3. **`exercise`** runs a modpack on real Java with a profiler ([the lived-in base](real-lag.md#lived-in-base)) and notes on each row how often its method was seen.
4. **`fix`** plans a fix for rows it can prove safe. Only F1 has one.
5. **`show`** counts rows by status, finder and mod.

Only the Java drop-in applies a planned fix: start it with `map=<file>` ([its options](../agent/README.md#agent-options)). It checks the jar's hash and the method's shape after every mixin, and leaves the method alone when either differs. It also runs the original beside the fix on a sample of calls. Nothing in `blood-mod-aot`, `blood-jvm` or the Blood server reads the map.

## Finders

The code is `tools/map/finders.ts`, on top of the control-flow and value analysis in `bytecode.ts`. `corpus.ts` settles each match against the other mods, the pack's libraries and the JDK. Finders name only JDK types; `tools/lib/map.test.ts` fails when one names a mod or a game class, and has one good and one bad example for each (`tools/map/fixtures/src`, compiled by `bun tools/map/fixtures.ts`).

- **F1, `linear-membership-in-loop`:** `contains`, `indexOf`, `lastIndexOf` or `remove(Object)` on a list or queue, in one of two situations. Either the same list grows inside the same loop or what it calls (a "visited" list), or the list is held by the object and the method is called from a loop elsewhere. The planned fix keeps a hash index beside the list, with order and duplicates unchanged. It is allowed only when the elements' `equals` and `hashCode` agree and the list never leaves its owner.
- **F2, `whole-network-walk-per-change`:** a loop that takes from a collection it also adds to, reached from a method other classes can call back, such as a neighbour's change.
- **F3, `notify-per-member`:** the same `void` method called on the same object for every element of a loop, where calling it again changes nothing.
- **F4, `full-slot-scan-per-attempt`:** a loop over all slots of a container that compares each with one fixed thing, run again for each attempt.

What they cannot tell:

- A list that is always short (six directions, a few settings) looks the same as one that grows without limit. Many F1 matches are like that, which is why rows have to be measured.
- Elements known only by an interface have unknown equality.
- F2 does not see a walk written as recursion.
- F3's and F4's matches have never been checked by hand.
