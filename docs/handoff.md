# Handoff, 2026-12-24 (OVH, headless only)

Landed on `hyper-v1`: `7c1d5714b` (process natives), `09b22fad7` (thread dumps, probe fix), `74bd073bc` (`new` and
`Object.<init>` cached per site, Rust landing gates removed).

## Vanilla boot

Not reached: `Done`, a status ping, a login. On a world made by stock HotSpot, `run-pack` opens the port and logs
`Preparing level "world"` after about 10 minutes (load 8-14). About 10 minutes later it had logged nothing more,
and a status ping got no answer in 90 s. The process was running, not sleeping. Whether it is only slow or stuck
is not known.

Fixed on the way: the `ProcessHandle` / `ProcessImpl` / `Runtime` / management natives are real (conformance
matches HotSpot), and the world no longer crashes on `jdk.jfr` (the module is left out of the boot layer).

A new world (no `world/` directory) was not run to the end this time.

## Blocker

A boot cannot be run from an agent session any more: the shell kills every command at 2 minutes (it was 30 and
then 5 earlier the same day), and a boot takes over 10. Nothing past `Preparing level` can be checked until a
long run is allowed for it, or the VM is fast enough.

## Next

1. Compiled code in `blood-jvm`. Interpreting cannot meet the target: stock HotSpot `-Xint` was still at
   `Preparing level` after 280 s on this world and host, and `blood-jvm` is several times slower per operation than
   `-Xint` (per-loop times: static call 305 ns against 37, field 126 against 19, `new` 357 against 43).
2. With a long run: `kill -3 <pid>` at `Preparing level`, then
   `bun tools/client-probe.ts --mode status|play --port <p> --timeout-ms 90000` (joins a stock 1.21.1 server,
   checked 2026-12-24).

## Speed

Over the first 400M ops of the boot: 9% less CPU from reusing method code copies, then 8% from the `new` sites.
Another thread is working on the same interpreter (`ff7c56c`, client build with link-time and profile-guided
optimisation); coordinate before changing call dispatch. Still on top of the profile:
the interpreter loop (32%), frame setup (7%), `getfield` (5%), invoke (5%).

## Open

- Windows: the new process answers in `windows_files.c` cross-compile with mingw but were not run on Windows.
- `tools/jvm-gaps.ts` report was regenerated; issues #15 to #19 were not looked at.
- `hq handoff write` is not installed on this host, so this file is the handoff.
