#!/usr/bin/env python3
"""Where a server tick's time goes, adding up to 100%: `python3 tools/tick-map.py RESULT.jsonl...` (profiled bench.ts results; several are averaged).

A tick's wall time = what the main thread computes, split over exclusive families by its profile, + garbage-collection pauses + time it
stood ready or waiting without a core. Each stack is counted once, in the first family below that one of its frames names.
"""
import collections, json, os, sys

FAMILIES = [  # innermost purpose first: a sweep called from packet handling is tracking
    ("entity tracking: who sees whom, updates sent", ("ChunkMap$TrackedEntity", "ChunkMap.move", "ServerEntity.", "ChunkMap.tick;")),
    ("pathfinding", ("PathFinder.", "PathNavigation.createPath", "NodeEvaluator")),
    ("block collision and movement", ("Entity.move;", "Entity.collide", "BlockCollisions", "Entity.travel", "LivingEntity.travel")),
    ("fluid and inside-block checks", ("updateFluidHeight", "updateInWater", "checkInsideBlocks", "isInWall", "$fluidCollision")),
    ("searches for nearby entities", ("EntitySectionStorage", "Level.getEntities", "getNearest", "pushEntities")),
    ("villager and animal brains", ("Brain.",)),
    ("goals and targeting", ("GoalSelector", "Sensing.", "hasLineOfSight")),
    ("mods' entity events", ("EventBus.post", "EventHooks")),
    ("rest of entity ticking", ("guardEntityTick", "tickNonPassenger")),
    ("spawning and random block ticks", ("NaturalSpawner", "ServerLevel.tickChunk", "ServerChunkCache.tickChunks")),
    ("chunks: load, unload, send, save, light", ("ChunkMap", "ServerChunkCache", "PlayerChunkSender", "ChunkSerializer", "Light", "ChunkHolder", "DistanceManager")),
    ("players: packets and own tick", ("PacketUtils", "ServerGamePacketListenerImpl", "ServerPlayer.", "ServerConnectionListener", "Connection.")),
]

def one(path):
    rows = [json.loads(l) for l in open(path) if l.strip()]
    s = next(r for r in rows if r["type"] == "summary")
    run = os.path.join(".runs/runs", os.path.basename(path)[:-6], "profile.deobf.collapsed")
    work, mods, total = collections.Counter(), collections.Counter(), 0
    for line in open(run):
        stack, n = line.rsplit(" ", 1)
        n = int(n)
        if "[Server thread]" not in stack.split(";", 1)[0]:
            continue
        total += n
        stack += ";"
        work[next((f for f, keys in FAMILIES if any(k in stack for k in keys)), "everything else on the main thread")] += n
    wall, cpu, gc = s["wallMsPerTick"], s["mainCpuMsPerTick"], s["gc"]["totalMs"] / s["ticks"]
    out = {f: cpu * n / total for f, n in work.items()}
    out["garbage-collection pauses"] = gc
    out["waiting: no free core, locks, disk"] = max(0.0, wall - cpu - gc)
    return wall, out

runs = [one(p) for p in sys.argv[1:]]
wall = sum(w for w, _ in runs) / len(runs)
names = {k for _, o in runs for k in o}
print(f"{len(runs)} run(s), {wall:.1f} ms a tick")
print(f"{'ms':>7} {'share':>6} {'of work':>8} {'range':>13}  family")
mean = {k: sum(o.get(k, 0) for _, o in runs) / len(runs) for k in names}
work = sum(v for k, v in mean.items() if not k.startswith(("waiting", "garbage")))
for k in sorted(names, key=lambda k: -mean[k]):
    shares = [100 * o.get(k, 0) / w for w, o in runs]
    mine = f"{100 * mean[k] / work:7.1f}%" if not k.startswith(("waiting", "garbage")) else "        "
    print(f"{mean[k]:7.1f} {100 * mean[k] / wall:5.1f}% {mine} {min(shares):5.1f}-{max(shares):4.1f}%  {k}")
print(f"{sum(mean.values()):7.1f} {100 * sum(mean.values()) / wall:5.1f}%  total")
