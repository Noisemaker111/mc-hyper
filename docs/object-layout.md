# blood-jvm object layout: where it is going

What compiled code and the collector pay for today, the layout to replace it, and the slices that get there. Each
slice lands on its own and keeps every conformance program matching HotSpot.

## Today

- An object is a `u32` id. `heap.kinds[id - 1]` (a Blood `Vec<HeapKind>`) says what it is and where its payload
  lives: `instances[idx]` (`HeapInstance { class_id, at, count }`, a place in shared pages of values that never move,
  `field_pages.blood`; 16 bytes per field: a tag and a payload), one `Vec` per primitive array kind, `ref_arrays` (`Vec<u32>`), and about twenty VM-owned kinds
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

What did pay there the same day (release builds, one side-by-side pair each): fields in shared pages, 68.7 s to 65.0 s;
exits that do less (strings made in one pass and known to be ASCII, uncontended monitors in place, a record's layout
worked out once, call sites that cannot be linked seldom tried again), 71.3 s to 66.3 s; arrays filled and copied
whole and zlib working on the arrays themselves (each 512-byte write used to copy all the input left), 74.8 s to
72.8 s. The development build, which the scorer uses, also compiled the C bridges without optimizing: with `-O2` for
them and all of the above, 87.1 s to 69.8 s. To see where exits cost: count them with `BLOOD_JVM_PROFILE`
(`PACK_JIT_FAMILIES`), then time a family before working on it; the most frequent were not the dearest.

Later the same day, in processor seconds of side-by-side first starts on a busy host: short primitive arrays of any
length from shared shelves, ordered reference reads and writes in stubs, `Arrays.copyOf` of bytes as a compiled call,
and instances made and swept in one pass each, 89.5 s to 86.4 s; the C heap and the directory in huge pages, 104.0 s
to 98.8 s. The heap gets them from glibc, which reads its setting before the program starts, so a server with a
`plugins` or `mods` folder starts itself again once (`jvm_posix_huge_heap`). The directory's first touch has to be a
write: a huge page read first is split at its first write.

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
   objects are roots. `newarray`/`anewarray` sites pool arrays of the length they last saw, the same way (landed);
   primitive arrays under 128 elements come from shelves by type and length that every site shares (landed).
   Blocks (below) replace the pools' payloads, not the way compiled code takes them.
4. **Instances in blocks**: field access behind accessors and values in shared pages (landed, `field_pages.blood`);
   left: the header and directory entry written at allocation; compiled `new` bumps the current page and leaves only when
   it is full.
5. **Arrays in blocks**, reference arrays with their class in the header: compiled `newarray`/`anewarray`, and
   `aastore` raising `ArrayStoreException` as HotSpot does.
6. **Packed fields** (8 bytes, class reference maps) and the collector on reference maps.
   Field access is now the largest piece of compiled time ([compiled-calls.md](compiled-calls.md)): 8.6 ns each on the
   Blocks probe through the directory.
7. Then the persistent compiled-code cache, and real OS threads on top of the directory and per-thread pages.
