# Refract phase 7 handoff (2026-12-24)

**Not finished:**

- **26.2, 26.3, 26.4 and 26.4.1 cannot join** (26.4.1 is Mojang's latest). minecraft-data's released
  data stops at 26.1 (26.2 and later exist only on unmerged draft branches) and the headless client
  speaks none of them.
- **Maps cannot be locked or scaled** (MC Hyper keeps no map data), **armour trims** make nothing and
  **book copying** is not built.
- **Older clients see plain items.** Dye, banner, shield, map, firework and stew components reach
  1.21.1–26.1 clients; before 1.20.5 none are written as NBT. Pot sherds reach only 1.21/1.21.1.
  1.20.5/1.20.6 is unchecked: minecraft-data's 1.20.6 recipe list has one serializer stock does not,
  so the test client cannot finish reading the join (stock's own ids match what is sent).
- No graphical client was run.

## Done

- Releases 1.8.9 through 1.21.11, 26.1, 26.1.1 and 26.1.2 join the one server port (46 headless).
- Items carry wear, repair cost, potion, dye colour, banner layers, shield colour, map id, stew
  effect, fireworks and pot sherds, saved in playerdata and containers.
- Anvil repair and combine, grindstone and grid mending, tool wear, the brewing stand's stock mixes,
  the loom, cartography-table map copying, and the coded recipes: armour and shulker dyeing, banner
  copying, shield patterns, map copying, suspicious stew, tipped arrows, firework stars, fades and
  rockets, decorated pots.
- Fixed on the way: placing or splitting a stack dropped its components, and a shift-taken craft
  filled the wrong end of the inventory.

## Proof

| Check | Result |
| --- | --- |
| `blood-server/oracle/menus.cjs` against stock 1.21.1 | 3,235 / 3,235 window cases (154 decorations, 280 anvil, 7 brews) |
| `blood-refract/e2e/mchyper.cjs`, 46 releases, final binary | pass; 897 block items, 0 wrong cells, 0 server craft mismatches |
| Save, rejoin as 1.21.3–26.1 with eight decorated items | seven components kept; dye colour read back on 1.21.4, 1.21.5, 1.21.11, 26.1 |
| `door` | changed-package `blood test`, Refract wire tests, lint; landed |
| `blood-refract/e2e/parity.cjs` | run for 1.21.1–26.1 when 1.21.5+ landed; not rerun since the item changes |
| `blood-server/oracle/enchant.cjs` | not rerun this phase |

## Also not done

- Armour and bow/crossbow wear, anvil damage, drinking, splash and lingering effects.
- A crafting grid drops an ingredient's enchantments and custom name (dyeing enchanted armour loses
  them). A dropped item forgets its components after a restart.
- A loom button pressed on a six-layer banner adds nothing; stock adds a seventh (only a modified
  client can press it).
- `a_real_plugin_enables_and_runs_its_command_on_the_blood_vm` fails in `blood-server/mc-proto`
  `blood test` (Java on `blood-jvm`); untouched by this work.

## Next

1. 26.2+ once minecraft-data releases them or the generator reads Mojang's data alone.
2. Old-NBT and cross-version forms of the new components; map data.
