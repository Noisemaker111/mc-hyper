# blood-jvm object layout: where it is going

What compiled code and the collector pay for today, the layout to replace it, and the slices that get there. Each
slice lands on its own and keeps every conformance program matching HotSpot.

## Today

- An object is a `u32` id. `heap.kinds[id - 1]` (a Blood `Vec<HeapKind>`) says what it is and where its payload
  lives: `instances[idx]` (`HeapInstance { class_id, fields: Vec<JvmVal> }`, 16 bytes per field: a tag and a
  payload), one `Vec` per primitive array kind, `ref_arrays` (`Vec<u32>`), and about twenty VM-owned kinds
  (strings as Blood `str`, boxes held in the kind itself, host maps, iterators...).
- Compiled code reaches a payload through a 4096-slot reference table (`jit_access.blood`): `(id, kind, length, data,
  class)` per slot, direct-mapped on the id, filled by the VM when code misses and emptied at every collection.
- The collector (`gc.blood`) is mark-sweep and non-moving: ids and payloads never move, freed ids are reused.

Measured on the Blocks probe (2026-12-25, `PACK_JIT_EXITS`, after the leaf-call change): of 21.4 million exits from
compiled code, about 27% were table misses (slot collisions, objects touched again after a collection, and strings and
boxes the table cannot hold) and about 45% allocation, which compiled code cannot do: a new instance is a push onto
`kinds`, one onto `instances` and a fresh field `Vec`, all Blood containers. `kinds`, `instances`, `strings` and the
class tables also reallocate as they grow, so no other OS thread could read them while one thread allocates.

Tried and dropped (2026-12-26, first start of Paper with 15 plugins, side by side): keeping dead instances and short
arrays whole, by class or length, for the next allocation to blank in place. Every conformance program matched, but it
took 117 s against 112 s and 6% more CPU. Raising the first collection's budget from 256 MB to a sixteenth of the
default heap limit changed nothing (124 s against 125 s). Marking the heap in a copy of the process, on another
core, while Java goes on: every program matched, no gain (89.6 s against 87.5 s, 91.6 s against 90.5 s).

## Where it goes

Every object becomes one block that never moves, in memory the VM maps itself, found from its id in one step:

- **Directory.** A reserved range of virtual memory indexed by id (16 bytes an id: payload address, length, kind and
  class). Committed as ids are handed out, never moved, so any thread may read it while another allocates.
- **Blocks.** A 16-byte header (class id, length or identity bits, kind and mark bits) followed by the elements, or
  the fields packed by type: 8 bytes per field (references as `u32` ids, primitives at their width), with a
  reference map per class for the collector in place of a tag on every value. Size-class pages; a sweep returns
  blocks to per-class free lists; a thread allocates by bumping a pointer in its own page.
- **VM-owned kinds** (strings, boxes, host collections) get a header and directory entry too, with their Java class,
  so type checks and their small methods run in compiled code; their Blood-side payload stays until it is ported.

What that buys: allocation, field and array access, `aastore` with its store check, and type tests on every kind
without leaving compiled code; about half the memory per object (no per-field tags, no `Vec` headers); a mark phase
that walks reference maps instead of tags; and heap reads that stay valid across threads, which real OS threads need.

## Slices

1. **Exact directory** (`jit_bridge.c`, `jit_access.blood`): the reference table becomes the directory, indexed by
   id over the whole id space, with entries cleared when the collector frees their ids instead of the whole table at
   every collection. Payloads still live in Blood containers, which do not move while their object lives.
2. **Strings and boxes in the directory**: their Java class and a box's value, so `checkcast`/`instanceof` and
   `Integer.intValue`-style calls on boxes stay in compiled code (landed). ASCII strings carry a copy of their bytes,
   dropped when `String.<init>` or a field store rewrites the string, so `length`, `charAt`, `isEmpty` and `hashCode`
   on them stay too (landed). The copy goes when strings become blocks (slice 5).
3. **Compiled `new` from pools** (landed first, before blocks): each `new` site compiled code runs has a pool of
   blank objects the VM fills when it runs dry; compiled code takes the next one without leaving. Unclaimed pool
   objects are roots. `newarray`/`anewarray` sites pool arrays of the length they last saw, the same way (landed).
   Blocks (below) replace the pools' payloads, not the way compiled code takes them.
4. **Instances in blocks**: field access behind accessors (every `.fields` use), payload allocated from VM pages with
   the header and directory entry written at allocation; compiled `new` bumps the current page and leaves only when
   it is full.
5. **Arrays in blocks**, reference arrays with their class in the header: compiled `newarray`/`anewarray`, and
   `aastore` raising `ArrayStoreException` as HotSpot does.
6. **Packed fields** (8 bytes, class reference maps) and the collector on reference maps.
   Field access is now the largest piece of compiled time ([compiled-calls.md](compiled-calls.md)): 8.6 ns each on the
   Blocks probe through the directory.
7. Then the persistent compiled-code cache, and real OS threads on top of the directory and per-thread pages.
