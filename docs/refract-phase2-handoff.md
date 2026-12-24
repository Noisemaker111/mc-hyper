# Refract phase 2 handoff (2026-12-24)

Landed on `hyper-v1`: `08d0c5f94` (1.19.4 joins the shared port) and `f0c18a707` (placement).

## Proven headlessly

| Check | Result |
| --- | --- |
| `blood-server/oracle/placement.cjs check` (916 block items x 120 click contexts vs stock 1.21.1) | 109,920 / 109,920; one earlier run had 1 differing cell that did not repeat |
| `blood-refract/e2e/mchyper.cjs`, clients 1.12.2 / 1.19.4 / 1.20.1 / 1.21.1 / 1.21.4 | per client: 897 block items placed with 0 wrong cells, 1,332 item stacks, 1,060 blocks in a live chunk, 11 vanilla crafts with 0 mismatches |
| `mc-proto/proto_tests.blood`, `refract_tests.blood` | 20/20, 10/10 |

No graphical client was run.

The "Bricks mismatch" seen on all five versions in the e2e output was `/craft bricks` using
cobblestone; it now uses brick.

## Not done

- Placement ignores neighbours: fences, panes and walls don't connect, stairs don't form corners,
  and support rules are only checked for the top face.
- Blocks a client version lacks still show as a stand-in block.
- No new protocol hops beyond 1.19.4: 1.8.9, 1.13-1.19.3, 1.20.2-1.20.6, 1.21.3 and 1.21.5+ can't join.
- Entity, recipe and sound translation are unchanged (1.12.2 and 1.21.4 recipe books still dropped).
- `gameplay.blood` is outside the port audit (`reference.json` `notYetPorted`).

## Next

1. Neighbour-driven block states, recorded and checked the same way as placement.
2. Protocol hops, nearest first: 1.21.3, 1.20.6, 1.20.4, then 1.8.9.
3. A per-version parity check over every entity, sound and recipe id.
