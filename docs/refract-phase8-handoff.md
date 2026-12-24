# Refract phase 8 handoff (2026-12-24)

**Not finished:**

- **Written book copying is not built.** MC Hyper has no books at all: no writing or signing
  (`edit_book`), no page or title content on an item, nothing saved. Copying needs that first. An
  item's data is a small copyable value (`ItemData`), so book text needs a per-world store and a
  handle threaded through every item encode, decode, save and load path.
- Maps are not painted by exploring, using an empty map makes none, and the crafting table does not
  extend one. Only maps a world already has can be copied, locked and scaled.
- No graphical client was run.

## Done

- Releases 26.2, 26.3, 26.4 and 26.4.1 join: 50 releases, 1.8.9 to 26.4.1, on the one server port.
  26.2+ packet layouts come from pinned unmerged minecraft-data commits (`gen/drafts.ts`); 26.4.1
  reuses 26.4's.
- Smithing armour trims (netherite upgrades already worked), renumbered for each client.
- Cartography locking and scaling over the world's `data/map_<id>.dat` and `idcounts.dat`. A held
  map reaches every client version with its pixels and its id in that version's form, both ways.

## Proof

| Check | Result |
| --- | --- |
| `blood-refract/e2e/mchyper.cjs`, 50 releases, final build | pass; 897 block items placed per release, 0 wrong cells, 21 windows |
| `blood-refract/oracle/check.ts`, Mojang's own decoders, 26.1 to 26.4.1 | 0 packets failing (run at the trim commit) |
| `blood-server/oracle/menus.cjs` against stock 1.21.1 | 3,265 / 3,265 window cases |
| `blood-server/oracle/maps.cjs` against stock 1.21.1 | 27 / 27 table uses, 17 / 17 saved files, same pixels for 16 maps |
| `blood-refract/e2e/maps.cjs` | 12 releases from 1.8.9 to 26.4.1 get a saved map and return its item intact |
| `blood-refract/e2e/parity.cjs` | run for 26.1 to 26.4.1 when they landed; not rerun since the map changes |
| `blood-server/oracle/enchant.cjs` | not rerun this phase |

## Also not done

- Armour and bow/crossbow wear, anvil damage, drinking, splash and lingering effects.
- A crafting grid drops an ingredient's enchantments and custom name. A dropped item forgets its
  components after a restart.
- Before 1.20.5, clients get only a map's id of the newer components; dye, banner, trim, firework
  and stew data are not written as old NBT. Pot sherds reach only 1.21/1.21.1.
- A loom button pressed on a six-layer banner adds nothing; stock adds a seventh.
- `a_real_plugin_enables_and_runs_its_command_on_the_blood_vm` fails in `blood-server/mc-proto`
  `blood test`; untouched by this work.

## Next

1. Books: content store, `edit_book`, signing, NBT, then copying.
2. Painting maps from the world.
