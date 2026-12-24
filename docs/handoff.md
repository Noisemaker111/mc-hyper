# Handoff, 2026-12-24 (OVH, headless only)

Landed on `hyper-v1`: `7c1d5714b` (process natives) and the commit that carries this file (thread dumps, probe fix).

## Vanilla boot

Not reached: `Done`, a status ping, a login. On a world made by stock HotSpot, `run-pack` opens the port and logs
`Preparing level "world"` after about 10 minutes (load 8-14). About 10 minutes later it had logged nothing more,
and a status ping got no answer in 90 s. The process was running, not sleeping. Whether it is only slow or stuck
is not known.

Fixed on the way: the `ProcessHandle` / `ProcessImpl` / `Runtime` / management natives are real (conformance
matches HotSpot), and the world no longer crashes on `jdk.jfr` (the module is left out of the boot layer).

A new world (no `world/` directory) was not run to the end this time.

## Next

1. Run a boot with `kill -3 <pid>` once it logs `Preparing level`: the dump names what the server thread is doing and
   what every other thread waits for. Green threads have no preemption, so a long computation also starves the
   network thread; if the dump shows one, that explains the unanswered ping.
2. Then `bun tools/client-probe.ts --mode status|play --port <p> --timeout-ms 90000`. It joins a stock 1.21.1
   server (checked 2026-12-24).
3. A full boot is over the agent command limit of 5 minutes. Faster boot, or a sanctioned way to keep a server
   running, is needed before an agent can run it again.

## Speed

Method bytecode is no longer copied per call: 9% less CPU over the first 400M ops. Still on top of the profile:
the interpreter loop (32%), frame setup (7%), `getfield` (5%), invoke (5%).

## Open

- Windows: the new process answers in `windows_files.c` cross-compile with mingw but were not run on Windows.
- `tools/jvm-gaps.ts` report was regenerated; issues #15 to #19 were not looked at.
- `hq handoff write` is not installed on this host, so this file is the handoff.
