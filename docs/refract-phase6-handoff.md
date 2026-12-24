# Refract phase 6 handoff (2026-12-24)

**Not finished:** loom, cartography, armour trims, dyeing/firework/repair and other coded recipes,
real brewing (potion types) and durability are still missing. All need item components, which
`ItemStack` does not carry. No graphical client was run.

## Done

- Every release from 1.8.9 to 1.21.4 joins the one server port (40 tested with a headless client;
  list and aliases in `blood-refract/README.md`). 1.21.5+ cannot join.
- The anvil (combine, rename, level costs) and the enchanting table (offers, payment, result) run
  stock's rules. Dragging a stack across slots works in block windows. Enchanted books keep their
  enchantments, creative placement keeps names and enchantments, XP levels and the enchanting seed
  persist, furnaces tick in the Nether and End, and `/xp set|add` sets levels.

## Proof

| Check | Result |
| --- | --- |
| `blood-server/oracle/enchant.cjs` against stock, 8 seeds | 2,504 / 2,504 (84 items × 0, 3, 8, 15 bookshelves, plus 8 paid enchants) |
| `blood-server/oracle/menus.cjs` against stock | 3,030 / 3,030 window cases (248 anvil, 9 drag) |
| `blood test` in `blood-server/mc-proto` | 133 / 133 |
| `blood-refract/e2e/mchyper.cjs`, all 40 releases, before the window changes | each: 897 block items placed, 0 wrong cells; 1,332 item stacks; 1,060 blocks; 11 crafts, 0 mismatches; 17 windows (1.8–1.13) or 20 |
| Same, after the window changes: 1.8.9, 1.12.2, 1.13.2, 1.16.5, 1.19.4, 1.20.6, 1.21.4 | same counts, all pass |
| `blood-refract/e2e/parity.cjs`, 40 releases | no wrong entity, sound or recipe id |

## Also not done

- Anvil: no repair, prior-work penalty or anvil wear (no durability).
- Dragging in the inventory and crafting-table grid.
- Crafter auto-crafting, lectern, beacon effects, grindstone XP, shulker box keeping its contents
  when broken, custom names on container items.
- Stalactites and scaffolding break in place instead of falling.
- Before 1.13 no recipe packets and no villager screen; before 1.14 no stonecutter, loom or
  cartography screen. What older clients do with MC Hyper's recipe list is not checked.
- Saved players load only with `--pack`, not with `--world` alone.
- `blood-server/test_phase8_live.ts` (not a gate) stops at its exit-portal check, before and after
  this change, so its updated enchanting assertions have not run.

## Next

1. Item components on `ItemStack` (durability, potion contents, banner patterns, map id, trims),
   then brewing, loom, cartography and the coded recipes against `oracle/menus.cjs`.
2. Run a graphical client on 1.8.9, 1.12.2 and 1.21.4.
