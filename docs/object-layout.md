# How `blood-jvm` lays out objects

What compiled code and the collector rely on, for anyone who changes `heap*.blood`, `field_pages.blood`, `gc.blood`, `jit_access.blood`, `jit_heap_ops.blood` or `jit_bridge.c`. The rest of the VM is in [blood-jvm/README.md](../blood-jvm/README.md).

## Objects

An object is a `u32` id; 0 is null. `heap.kinds[id - 1]` says what it is and where its payload lives:

- **Instances** are `HeapInstance { class_id, at, count }`: a place in shared pages of values (`field_pages.blood`). A value is 16 bytes, a tag and a payload, so the collector can tell a reference from a number. Pages never move or shrink, and a dead object's place goes to the next object with as many fields.
- **Primitive arrays** are one `Vec` for each array, by element type. **Reference arrays** are a `Vec<u32>` of ids with the class the array was made with.
- **Objects the VM holds itself** (strings as Blood `str`, boxes with their value in the kind, some collections and iterators) have no fields in the pages. Their real Java class is known, so type checks on them work like any other.

The collector moves nothing: ids and payloads stay where they are while an object lives, and freed ids are used again.

## The object directory

Compiled code does not read Blood's containers. It finds a reference in the directory (`jit_bridge.c`), which has 16 bytes for every `u32` id:

| Bytes | Holds |
| --- | --- |
| 0 to 7 | Address of the payload |
| 8 to 11 | Length |
| 12 to 15 | Kind in the top byte, class below it |

- It reserves 64 GiB of address space and never moves, so compiled code keeps its address. Linux and macOS give it memory as it is touched; Windows commits it as ids are handed out.
- An entry is filled when compiled code first misses on it. It is emptied when the collector frees the id, which is the only time a payload is freed or an id used again. Anything else that replaces a payload in place has to empty the entry too.
- A box's entry carries its value. An ASCII string's entry has a copy of its text, so its length, characters and hash can be answered in compiled code; whatever rewrites a string in place drops that copy before compiled code runs again.
- On Linux the first touch of each 2 MB step is a write. A huge page that is read first is the kernel's shared zero page, and is split at its first write.

Fields and array elements are read through the directory on every access: one check of the entry's kind, and of the length for an array, then the load.

## Not built

The layout was meant to go further, and the code does not do it: each object as one block with a header, 8-byte fields without tags with a map of references for each class, compiled `new` that only moves a pointer, and a store check for `aastore`. The reasons were fewer exits from compiled code, half the memory an object takes for its tags, and a heap that several OS threads could read at once. The directory is the part of that design that exists.
