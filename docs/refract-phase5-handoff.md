# Refract phase 5 handoff (2026-12-24)

Twenty client releases from 1.8.9 to 1.21.4 are tested on the one server port, and every block
window opens. No graphical client was run; every client is a headless protocol bot.

Cannot join: 1.9–1.9.2, 1.11, 1.13.x, 1.14.x, 1.15.x, 1.16–1.16.1, 1.17.x, 1.19–1.19.3, 1.21.5+.
These need hand-written adapter work, not just another generator entry. 1.8–1.8.8, 1.16.4, 1.18,
1.20, 1.20.3, 1.20.5, 1.21 and 1.21.2 share a protocol number with a tested release and were not run.

## Proof

| Check | Result |
| --- | --- |
| `blood-refract/e2e/mchyper.cjs`, 20 clients | each: 897 block items placed, 0 wrong cells; 1,332 item stacks; 1,060 blocks; 11 crafts, 0 mismatches; 17 windows (1.8–1.12) or 20 |
| `blood-refract/e2e/parity.cjs`, 20 clients | no wrong entity, sound or recipe id; table in `blood-refract/README.md` |
| `blood-server/oracle/menus.cjs` against stock | 2,773 / 2,773 window cases |
| `REACH=1 oracle/support.cjs` 400 seed 1 | 29,994 / 30,000 cells |

## Two bugs found by adding releases

- Every client before 1.13 lost the top half of a right-hinged door (generator state matching).
- 1.9 and 1.10 click points reached the server unscaled.

## Not done

- Loom, cartography and armour-trim results; dyeing, firework, repair and other coded recipes.
- Crafter auto-crafting, lectern, beacon effects, grindstone XP, shulker box keeping its contents
  when broken, furnaces ticking in the Nether and End, drag-painting stacks, custom names on
  container items.
- Stalactites and scaffolding break in place instead of falling.
- Before 1.13 no recipe packets; no villager screen; before 1.14 no stonecutter, loom or
  cartography screen.
- What older clients do with MC Hyper's own recipe list is not checked (`parity.cjs` judges the
  adapter in front of a stand-in server).

## Next

1. Run a graphical client on 1.8.9, 1.12.2 and 1.21.4.
2. 1.13–1.15 and 1.17 adapters.
3. Item components, so loom, cartography, trims and container names can be real.
