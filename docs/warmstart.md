# Warm start: ATM10 from a checkpoint (Stage 7.0)

Why: ATM10 takes 151–206 s to reach "Done" on a quiet machine (PERF.md), and its first player join costs another 45–105 s of one-off mod work. Its first 1,024 chunks spend 21% of CPU in the JIT compilers (docs/limits.md, census step 1). Calcite starts in 1.1 s. The JDK's AOT cache (JEP 483/515) cannot help: it skips classes from custom class loaders, and NeoForge loads every mod through its own (PERF.md experiments, 2026-12-13: 2,837 classes skipped).

The fix here does not care which loader defined a class. It checkpoints the whole server process after it is warm (mods loaded, a player has joined, the JIT has compiled the terrain generator) and starts it again from that checkpoint. It uses CRIU (Checkpoint/Restore In Userspace) on the pack's own JDK, with no code in the server and none per mod.

## Result (dev-box, busy: not timing evidence)

ATM10 8.7 (NeoForge 21.1.268, 468 mods, its own `user_jvm_args.txt`), cold boot and restore interleaved, 2 rounds, `measure` job `20261214-073854-s0xp`, rows in [results/warmstart-2026-12-14.jsonl](../results/warmstart-2026-12-14.jsonl). The box ran ARK servers and other workers at load 13–28 throughout, so read only the size of the gap here. Quiet-VM timing is pending (see "Not done").

| | cold boot | restore |
| --- | --- | --- |
| a protocol client joined and in the world, from `docker run` | **470 s / 318 s** ("Done" at 376 / 272 s, then 92 / 45 s for the first join) | **17.6 s / 17.4 s** |
| of which CRIU restoring the 8.7 GB image | — | 11.2 / 8.5 s |
| RSS of the server JVM once joined | 7.9 / 8.3 GB | 8.7 / 8.7 GB |
| first 1,024 new chunks (32 × 32 at the origin), wall | 141.9 / 105.3 s | 136.4 / 140.8 s |
| same, server CPU | 269 / 258 s | 219 / 232 s (−12 to −18%) |

Checkpoint (one-off, job `20261214-072256-u9xd`): boot 474 s, a warm-up player join 106 s, a 32 × 32 warm generation pass 224 s, then a dump of 18 s. Image: 8.7 GB of memory pages (= RSS: the pack pre-touches its heap) plus 173 MB of files the server wrote. 116 threads and 724 open fds at the checkpoint.

Reading:
- Restore to a joined client is ~20× faster than cold here. About two thirds of it is CRIU reading 8.7 GB of pages; the rest is a normal (second) join on ATM10 (~6 s on this box). On vanilla 1.21.1's 1.9 GB image, the restored server answers its console 1.3–1.5 s after `docker run`.
- RSS after restore is the checkpoint's RSS. ATM10's 8 GB pre-touched heap is resident from the first second, as it is on a cold boot once warm.
- Generation after a restore uses 12–18% less CPU on the same chunks, because the JIT is already warm. Wall time on this box is inside its noise (cold 105–142 s).
- The container's memory peak during a restore reaches 12–14 GB. That is page cache from reading the image, charged to the container's cgroup. The JVM's own memory is the RSS above.

## How it works

```
docker run --privileged mchyper-warmstart:criu-4.3   (only the checkout is mounted, no port published)
  /mc  = overlay:  upper (this run's writes)
                   fs/     the checkpoint's writes (world, logs, rewritten configs)   <- restore only
                   lower/  the pack, hard-linked, read-only
  /ws  = ctl/: console.in (FIFO, the server's stdin), console.log (stdout+stderr), tmp/ (bind-mounted as /tmp)
  boot:    unshare --time  (own clock namespace)  ->  setpriv (your uid)  ->  setsid  ->  java <the pack's args>
  restore: criu restore -D criu/ --file-locks --tcp-close
```

1. `checkpoint` boots the pack exactly as its `run.sh` does. One protocol player joins and leaves: mods do one-off work on the first join (ATM10: JEIStuff walks 2,597 loot tables in 21 s; Modonomicon builds its books). It then generates N × N chunks far from spawn (default 32 × 32 at chunk 4096) so the JIT compiles the generator. It releases them, saves and waits for the server to idle. It lists every open fd and file mapping, refusing if one could not be reopened. Then `criu dump` writes the image, and the overlay's upper dir becomes the image's file layer `fs/`.
2. `restore` mounts a fresh upper dir over `fs/` and `lower/`, copies the console log and `/tmp` (CRIU checks the size of every open file), and runs `criu restore`. The listening socket comes back with the process, so clients can connect from the moment CRIU has restored it.
3. Every restore of one image starts from the same bytes. Each run writes only to its own upper dir, so the image never changes.

## What blocks a checkpoint, and how each class is handled

| class | ATM10 at the checkpoint | handled by |
| --- | --- | --- |
| open files in the server folder (mod and library jars, region files, logs) | 619 fds | the overlay: on restore the same paths have the same contents (`fs/` over `lower/`). CRIU checks each file's size |
| console stdin/stdout | FIFO + log file | `/ws`: a new FIFO at the same path, and a copy of the log at its checkpoint size |
| files in /tmp (natives a mod unpacks and maps) | none in ATM10 | `/tmp` is the run's `ctl/tmp` and travels with the image |
| files anywhere else | none | listed by the fd/mapping scan and refused, with the path named |
| deleted-but-open files | none | CRIU keeps their contents in the image (ghost files, up to 1 GB) |
| the world's `session.lock` (a POSIX lock) | 1 | `--file-locks` restores the lock |
| listening sockets | 1 TCP (game port), 1 UDP | restored listening, in the new container's network namespace |
| established TCP connections | none (no player and no RCON at the checkpoint) | `--tcp-close`: they come back closed, like a dropped connection. The scan lists them |
| unix/netlink sockets, epoll, eventfd, timerfd | 25, 22, 22, 16 | CRIU restores them natively |
| inotify watches (config file watchers) | 12 | CRIU re-adds them by file handle. This worked through the overlay |
| threads and their timers | 116 | CRIU restores them natively |
| clocks | — | the server runs in its own time namespace. On restore CRIU sets its offsets, so `System.nanoTime` continues from the checkpoint (plus the dump and restore seconds) instead of jumping by hours or going backwards on another machine. A jump would trip the server's watchdog or stall its tick loop. Wall time (`currentTimeMillis`) is real time, as after a suspend |
| pids and thread ids | — | restored as they were. The server's pids start at 5000 (`ns_last_pid`), so a fresh container never collides |
| host name | — | fixed (`mchyper-ws`): the JVM reads it at start |
| CPU features | AVX2, BMI2 ... | code the JIT compiled for them would fault on a CPU without them. The restore refuses (below) |
| first-join work, warm JIT | — | part of the warm pass, so a warm server already has it behind it |

The JDK's CRaC (Azul and Liberica builds) was not used. Its checkpoint refuses open files and sockets that no registered `Resource` closes, and NeoForge holds 619 jar fds and Netty its sockets at this point. Making those close and reopen is code per library: in NeoForge, in Netty and in mods. That is exactly what this stage avoids. Not tried here; this follows from CRaC's documented behaviour.

## When a restore refuses

`restoreChecks` (tools/warmstart/image.ts) runs before every restore and names every reason. `check --name <n>` runs it alone. Tests: `bun test tools/warmstart`.
- The pack's files changed since the checkpoint: a stat fingerprint (path, size, mtime, mode) over every file except the run's own (world, logs, properties, usercache, ops and lists). An edited config, an added or updated mod, or a changed datapack or KubeJS script means the registries, configs and recipes in memory would not match a fresh boot. Boot cold and take a new checkpoint.
- The JDK changed, or is gone (its libraries are mapped into the process).
- The container image changed (its libc and loader are mapped too).
- The CPU lacks any feature flag the checkpoint's CPU had. More features are fine. A different model, core count or kernel only produces a note: the JVM keeps the thread pools it sized at boot.

## Parity

The bar from the brief: a restore gives a server identical to a fresh boot of the same pack and world (registries, config, recipes), or refuses. Two checks, run by `parity` (no per-mod code in either):

1. **Login fingerprint.** One protocol client joins and keeps a hash of everything a client is told at login: every configuration-phase packet (registries, tags, feature flags, known packs, NeoForge's frozen registry snapshots with numeric ids, its config-file sync and data maps), plus the play-phase recipes, command tree and tags. Two servers with equal fingerprints give every client the same registries, recipes, tags and synced configs. Tags are compared with their maps sorted. Each kind of packet is compared as a multiset, because ATM10 sends its registry snapshots and 294 config files in hash-map order, and two cold boots of the same pack disagree on that order in 56 keys (measure job above).
2. **Oracle course** (tools/oracle.ts), run on the server the checkpoint was taken from as it continues (checkpointed with CRIU `--leave-running`; `hook.sh` copies its files while it is frozen), and on two restores of that image. Both then get the same join and course. Two restores of one image differ only where the game reads the clock or races threads, and that is the noise mask. A restore that lost or changed state would differ from the original in the same way both times, so the mask cannot hide it.

   A fresh boot is not the reference for the course. The warm pass spawned the generated chunks' mobs, so a warm server hands out higher entity ids than a fresh one. Vanilla moves a resting item only on ticks where `(tickCount + id) % 4 == 0`, so items on a fresh boot fall in a different phase. That is a property of how long a server has run, not of the restore. Measured on vanilla: the original vs a fresh boot differs in 63 item entities under the restore noise mask, which also shows the check is sensitive.

Results:

| server | login fingerprint | oracle: original vs restores (masked) | restore noise mask | bots on the restore |
| --- | --- | --- | --- | --- |
| vanilla 1.21.1 (job `20261214-073252-s9fy`) | same (9 keys) | **SAME** ×2: 405 entities and 5,581 blocks | 8 of 413 entities (items) | 4/4 joined, 0 kicked, 652 chunks in 20 s, 16.6 ms per tick |
| ATM10 8.7 | PENDING | PENDING | PENDING | PENDING |

## Where it runs

- **Linux with root**: a dedicated server or a KVM VPS. CRIU needs `CAP_SYS_ADMIN` (or `CAP_CHECKPOINT_RESTORE`, kernel 5.9+) plus ptrace. The time namespace needs kernel 5.6+ and `CAP_SYS_TIME` at restore. Tested on Ubuntu's 6.8 kernel.
- **Docker**: a privileged container, as the tool runs it. A restore also works without `--privileged` given `--cap-add` SYS_ADMIN, SYS_PTRACE, CHECKPOINT_RESTORE, SYS_TIME, SYS_CHROOT and SETPCAP (plus the default file and uid caps), with `--security-opt apparmor=unconfined --security-opt seccomp=unconfined`. Each one was found missing in turn: SYS_TIME for the clock offsets, SYS_CHROOT, SETPCAP for securebits. The set was not minimised further. SYS_ADMIN is close to root, so a host has to trust the container as it trusts root.
- **Podman** has checkpoint and restore built in (`podman container checkpoint --export`), and Docker has an experimental `docker checkpoint`. Not tried; same CRIU underneath.
- **Shared Minecraft hosts** (Pterodactyl/Pelican Wings and similar panels) run each server in an unprivileged Docker container. A server cannot checkpoint itself there. The panel would have to do it on the host, as Podman does. Hosts that control their machines could add it.
- **OpenVZ/LXC VPS** without nested privileges: no.
- **Same CPU features** on the restoring machine (refused otherwise). Memory and disk: the image is the RSS (8.7 GB for ATM10), and a restore reads all of it unless lazy (below).

## What a restored server is

- It is the warm server resumed, as after a suspend: the same memory and threads, the world as saved at the checkpoint, and game time where it was.
- Every restore of one image starts from the same memory, the state of every random source included. What diverges is what reads the clock: vanilla seeds each new entity's random from a counter mixed with `nanoTime`, so two restores of one image differed in 8 of 413 course entities, as two cold boots differ. A host that starts many servers from one image gets the same seeded terrain, as it would anyway.
- The world is the image's. A host that plays on a restored server and wants that world next time takes a new checkpoint at stop: stop = save + checkpoint, start = restore. The tool does not do checkpoint-on-stop yet.
- An image belongs to one pack, one JDK, one container image and one CPU family, and is refused otherwise (above).

## Not done

- **Timing on a quiet machine.** `compute --need quiet` cannot place a job from the dev-box (no boat, gcloud or colab CLI here), so every number above comes from the shared dev-box at load 13–28 and is labelled so. Ready command for the Lead: `compute --need quiet,cpu:16g -- tools/job.sh warmstart` (recipe in tools/jobs.ts: checkpoint, `measure --rounds 3`, `parity`). The machine needs Docker that can run privileged containers; the image builds itself (CRIU from a pinned commit, ~1 min).
- **Lazy restore** (`--lazy`; CRIU's `lazy-pages` over userfaultfd): the server resumes after ~0.2 s of CRIU work, and its pages are served as it touches them. On vanilla's 1.9 GB image it answered in 1.4–1.5 s vs 1.3–1.4 s eager (no gain at that size). On ATM10's 8.7 GB it is the next measurement: `measure --lazy` interleaves it as a third kind.
- Checkpoint-on-stop for hosts. A smaller image: drop the free pre-touched heap (no flag does that without app cooperation; ATM10's live heap is ~3 GB of the 8.7).

## Reproduce

```sh
docker build -t mchyper-warmstart:criu-4.3 tools/warmstart        # or let the tool build it
bun tools/warmstart/warmstart.ts checkpoint --server pack:atm10-8.7 --name atm10 --oracle
bun tools/warmstart/warmstart.ts measure --name atm10 --rounds 2 [--lazy]
bun tools/warmstart/warmstart.ts parity --name atm10 [--bots 20 --seconds 60]
bun tools/warmstart/warmstart.ts restore --name atm10             # a restored server to play on; Ctrl-C saves and stops
bun tools/warmstart/warmstart.ts check --name atm10               # may this machine restore it?
bun test tools/warmstart                                           # the refusal cases
bun tools/job.ts check-warmstart                                   # vanilla end to end in ~5 min
```

Images live in `.runs/warmstart/images/<name>` (ATM10: 8.9 GB; delete it when done, the disk is shared).
