# Refract phase 9 handoff (2026-12-24)

## Done

- **Books.** Writing, signing (title, author, pages, generation), opening and copying work on every
  release, 1.8.9 to 26.4.1. MC Hyper itself now holds books and saves them as stock 1.21.1 does,
  including book copying in the crafting grid.
- **Item data for translated clients.** Wear, repair cost, name, enchantments, potion, dye, banner,
  pot sherds, trim, stew, fireworks, map and book now reach every release and survive a
  creative-mode copy. Before this, a copy from a translated client erased all of it but the map id
  and book, clients before 1.20.5 saw a glint with no enchantment, and 1.20.6 lost every enchantment.
- Fixed on the way: unpadded region files were silently regenerated; shift-clicking a craft result
  fills the main rows first, as stock does; characters past U+FFFF in NBT became `?`.

## Proof

| Check | Result |
| --- | --- |
| `blood-refract/e2e/items.cjs`: 10 decorated items and a saved map shown and copied, a book written, signed, opened and copied | 10 / 10 releases (1.8.9, 1.12.2, 1.13.2, 1.16.5, 1.19.4, 1.20.4, 1.20.6, 1.21.1, 1.21.5, 26.4.1) |
| Books alone on every release, at the book commit (this test is now part of `items.cjs`) | 50 / 50 releases |
| `blood-server/oracle/books.cjs` against stock 1.21.1 | 20 / 20 results, 5 saved books equal, each reads the other's player |
| `blood-refract/e2e/mchyper.cjs`, 50 releases, in 4 batches, at the book commit | pass |
| `blood-refract/e2e/mchyper.cjs` with the item-data change (1.8.9, 1.12.2, 1.16.5, 1.20.6, 1.21.1, 26.4.1) | 6 / 6 pass; 897 block items each, 0 wrong cells |
| `blood-refract/oracle/check.ts`, Mojang's decoders: books dumps 26.1 to 26.4.1, items dumps 26.1 and 26.4.1 | 0 packet kinds failing |

## To run after landing

The full 50-release matrix for item data and maps has **not** been run. Run it in parallel, off the landing
path: `REFRACT_VERSIONS=<all 50> node e2e/items.cjs <mchyper-blood>`, and `e2e/mchyper.cjs`.

## Not tried or not done

- No graphical client. What old clients draw was asserted only for a sword's name and enchantment
  levels and a shield's layer count; the rest is proven by the copy coming back identical, which
  cannot catch a mistake made the same way in both directions.
- 1.21.5+ component bytes sent to the server came from minecraft-protocol, not a stock client.
- 1.8 draws every potion as a plain bottle (it numbers potions by item damage).
- A client that reports no known data packs gets only one enchantment and one banner pattern in
  MC Hyper's registry packets (`build_vanilla_1_21_1_registries`). Stock 1.21.1 clients report
  theirs, and translated clients get Refract's registries.
- Lecterns, the off hand for book edits, selectors in command-given books.
- Maps painted by exploring; armour and bow wear, anvil damage, drinking, splash and lingering
  effects; a crafting grid drops an ingredient's enchantments and name; a dropped item forgets its
  components after a restart; a seventh loom layer.
- `e2e/parity.cjs` and the menu, map and enchant stock oracles were not rerun. The shift-click
  change in particular was not rechecked against `oracle/menus.cjs`.
