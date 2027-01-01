# The Java drop-in on ATM10 8.7: what one old run left

**Paused.** The Java drop-in is on hold. These files are the record of one run of an early version of [`agent/`](../../../agent/README.md) on ATM10 8.7 (NeoForge 21.1.268) with every patched call compared (`shadow=all`). Most of what the agent replaces today did not exist then, so they say nothing about the code as it is now.

- `load.*` and `heavy.*`: the agent's manifest and log for two bench scenarios.
- `verdict.txt`: `bun agent/verdict.ts` on both. Only packet compression was patched; no call in it differed from stock.
- `check.txt`: `bun agent/check.ts` on both manifests. `phys.vec3`, `phys.aabb` and `phys.collision-clip` were not found in the running pack. Those rules only report, so nothing is patched or left out because of it.
- Entity tracking stayed stock in this run: the proof held on the tracker's class in the jar and failed on the class as mods' hooks had changed it. The agent has since gained a way to keep such hooks ([entity tracking](../../../agent/README.md#entity-tracking)).
