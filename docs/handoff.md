# Handoff, 2026-12-24 (Contabo, headless only)

Landed on `hyper-v1`: `f51e4acab` (boot report and #22) and `9f8f47bab` (Refract Phase 10).

## Vanilla boot

`run-pack` printed `PACK_RESULT OK` after about 20 s because a reference array of a one-letter class (`n`)
was typed as the primitive array `[n`. The server caught the `ClassCastException` and returned normally.
That is fixed, and a server pack that never listens, loses a thread or writes a crash report is now a
`PACK_BLOCKER` (checked on the real server with no EULA accepted).

Vanilla 1.21.1 still does not boot. It reaches `Starting Minecraft server on <port>` after about
6.5 minutes and stops at the native `java/lang/ProcessHandleImpl.initNative` (seven natives on that class).

## Refract, all 50 releases

`items.cjs`, `parity.cjs` and `mchyper.cjs` pass on all 50, about 80 s side by side
([commands](../blood-refract/README.md)). Fixed on the way: villager trading (broken for every client
but 1.21.1's format), anvil naming before 1.14, 1.13 mobs and objects, patterned shields on 1.21.3, pot
sherds on 26.3. No graphical client has been run.

Not exercised: trades that carry item data (enchanted books), beacon effect choice, command blocks.

## Open

- `conformance/run.sh`: `Net` differs from HotSpot (a localhost address comes back as `::1`), also on
  trunk before this work. The other 11 match.
- Issues #15 to #19 (`mc_proto` server test failures on trunk) predate this work and were not looked at.
- `generate.ts` from an empty cache takes several minutes; warm it takes about 80 s.
