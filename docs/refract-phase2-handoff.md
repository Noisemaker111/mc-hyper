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
- Versions that still can't join: 1.8.9, 1.13–1.17.1, 1.19–1.19.3, 1.20, 1.20.3, 1.20.5, 1.21,
  1.21.2 and 1.21.5+.
- The 1.12.2 and 1.21.3+ recipe books are still not translated.
- `gameplay.blood` is outside the port audit (`reference.json` `notYetPorted`).

## Next

1. Neighbour-driven block states, recorded and checked the same way as placement.
2. Protocol hops: 1.16.5 (pre-1.17 chunk, height and window-confirmation formats), then 1.8.9.
3. Recipe books for 1.21.3+ (recipe displays) and 1.12.2 (numeric ids).

Since this handoff, 1.18.2, 1.20.2, 1.20.4, 1.20.6 and 1.21.3 joined and a per-id check landed;
current coverage is in [blood-refract/README.md](../blood-refract/README.md).
