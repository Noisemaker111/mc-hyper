# Refract: cross-version Minecraft on MC Hyper

Connect any Java Edition release from **1.8 to 26.4.1** to the normal
`mchyper-blood` port. Refract is part of the server; no separate proxy or listening socket is
required. The server runs a 1.21.1 world, online or offline ([signing in](../blood-server/README.md#signing-in)), and 1.21.1
uses the native wire path.

## Who can join

Tested with a headless client (50): 1.8.9, 1.9, 1.9.2, 1.9.4, 1.10.2, 1.11, 1.11.2, 1.12–1.12.2,
1.13–1.13.2, 1.14, 1.14.1, 1.14.3, 1.14.4, 1.15–1.15.2, 1.16, 1.16.1, 1.16.2, 1.16.3, 1.16.5, 1.17,
1.17.1, 1.18.1, 1.18.2, 1.19, 1.19.2, 1.19.3, 1.19.4, 1.20.1, 1.20.2, 1.20.4, 1.20.6, 1.21.1, 1.21.3,
1.21.4, 1.21.5, 1.21.6, 1.21.8, 1.21.9, 1.21.11, 26.1, 26.2, 26.3, 26.4 and 26.4.1.

These share the wire format of a tested release, but no client of theirs was run: 1.8–1.8.8, 1.9.1,
1.14.2, 1.16.4, 1.18, 1.19.1, 1.20, 1.20.3, 1.20.5, 1.21, 1.21.2, 1.21.7, 1.21.10, 26.1.1 and 26.1.2.

minecraft-data's releases stop at 26.1. For 26.2 to 26.4.1 the packet layouts come from pinned
commits of its unmerged branches (`gen/drafts.ts`, with the corrections stock demands), block states
and every id from Mojang's own reports. 26.4.1 reads 26.4's layouts and has its own registries.
What each entity tells of itself (its data fields, their numbers, types and starting values) and the
colours of effects are read from every release's own jar by `oracle/EntityData.java`;
`bun gen/entity-data.ts <its output folder>` writes `tables/entity_data.blood` from that.

`oracle/Decode.java` reads each packet a headless run sent or received with that version's stock
server jar, so a wrong layout is a failure, not a self-consistent pass. From 26.3 a chunk section
takes 16 bits per block.

## Registries and assets

- `gen/generate.ts` holds the one list of connectable versions; everything per version is generated
  from it. Packet layouts, block states and collision shapes come from
  [PrismarineJS/minecraft-data](https://github.com/PrismarineJS/minecraft-data) (MIT). Item, entity,
  sound, particle, block-entity and menu ids come from each version's own Mojang data-generator
  report. A sound the client names differently becomes the event that plays the most of the same
  audio files (each version's `sounds.json`); an entity it lacks becomes the closest in kind, hitbox
  and name. Block states compose through data checkpoints (1.13.2, 1.16.5 and the flattened versions),
  which are **not** additional connectable versions; unknown blocks are ranked by collision shape,
  state properties, material and name, with the real pre-flattening ID/metadata table at the legacy
  boundary. Packet adapters run directly between the endpoint protocols.
- All missing older items receive distinct keys: a durability override from 1.9 to 1.12.2, a tag on a
  look-alike item in 1.8.9 (which cannot retexture by tag, so it has no pack), or
  CustomModelData from 1.14 through 1.20.6 (as item components on 1.20.6). 1.13.x has neither, so they
  look like paper there and are told apart by name. The optional resource pack builds item models/textures from an
  operator-supplied 1.21.1 client JAR; anything the builder cannot draw retains its base look.
  Placed blocks use fallback states. Blocks and items Mojang only renamed (`grass`/`short_grass`,
  `scute`/`turtle_scute`) map to each other, and a pre-1.13 id stands for one server item only.
- Clients before 1.17 hold heights 0–255 and see the server's −64 to 191; 1.17 is told the full
  height in its dimension types. 1.8 to 1.12.2 use numeric block and item ids (`legacy.blood`,
  `protocol_18.blood`); 1.13 to 1.17.1 get their own chunk and light packets (`low_world.blood`).
- 1.13.x has no Mojang registry report, so its ids come from minecraft-data and its tags are what
  its stock server sends. minecraft-data has one sound list per family: 1.9 and 1.9.2 use 1.9.4's,
  1.11 uses 1.11.2's, 1.13 and 1.13.1 use 1.13.2's.
- Block windows open by each version's own menu id (`windows.blood`). A window the client lacks is
  shown as a 3×3 dispenser grid with the same slots; stonecutter, loom and cartography table have no
  screen before 1.14, where the grindstone is that grid too.
- Books (`books.blood`) work on every version: 1.8 to 1.12.2 write and sign them over the `MC|BEdit`
and `MC|BSign` plugin channels, 1.13 to 1.17 send the edited item, and newer ones send the server's
own `edit_book`; a written book opens through `open_book`, or its plugin channel before 1.14. Title,
author, generation and pages arrive as item NBT before 1.20.5 and as components after, and a
creative-mode copy from any client keeps them. NBT text is Java's modified UTF-8 both ways.

Villagers trade and anvils name items on every version (`trading.blood`): the offers arrive with the
client's own item ids, before 1.14 on the `MC|TrList` / `minecraft:trader_list` plugin channel, and 1.8 to
1.12.2 send their trade choice and anvil name back on `MC|TrSel` and `MC|ItemName`.

A held saved map reaches every version with its pixels, and its item names it in that version's
  form (item damage to 1.12.2, a `map` tag to 1.20.4, `map_id` after) both ways. Clients before
  1.17 get colours their palette lacks repainted as stone.
- Clients from 1.13 to 1.20.1 are sent their version's vanilla tags after the join packet,
  compared with what a stock server of that version sends.
- Clients from 1.20.2 get their own version's vanilla registries and tags in Configuration. The
  generator resolves nested tags from Mojang's data files and fails unless they equal what a stock
  server of that version sends. Custom datapack registries/tags aren't translated.

The Play adapters translate scoreboard updates, boss bars, advancements, positional sounds and
particles where the target protocol can represent them. The 1.13–1.21.1 adapters also send 1.21.1
recipe declarations by serializer, with ingredient and result stacks converted through the item tables.
1.21.3 and 1.21.4 get their recipe book instead (`recipe_book.blood`): one numbered display per unlocked
recipe, the workstation item sets and the stonecutter's offers, and their book clicks reach the server
under the recipe's name.

1.21.5 and newer add a few steps of their own (`newer.blood`): packed velocities, typed heightmaps,
uncounted chunk palettes, clock updates and fluid counts (26.1), and input packets for sneaking and
attacking. Their clicks carry item hashes; the server keeps its own stacks and corrects any slot.

What an item carries (`components.blood`) reaches every version and comes back: wear, anvil repair
cost, custom name, enchantments and stored enchantments, potion, dye colour, shield colour and banner
layers, pot sherds, armour trim, stew effect, fireworks, map id and book. Before 1.20.5 it is item
NBT, after that the release's own components (their bytes from 1.21.5), with registries renumbered by
name. A creative-mode copy from any client keeps all of it. Where a release has nothing to draw it
with (pot sherds, trims or potions on old clients) the data still survives the copy, and 1.8 draws
every potion as its plain bottle. Lore, attribute modifiers, custom data and container contents are
not held by the server, so no client gets them.

### What a client is shown

`e2e/parity.cjs` sends all 130 entity types, 1,611 sound ids and (where translated) the 1,290
recipes of a stock 1.21.1 server to each version, and judges what arrives against Mojang's data.

| Client | Entities: same / stand-in / not shown | Sounds: same / same audio / silent | Recipe book |
| --- | --- | --- | --- |
| 1.8.9 | 67 / 50 / 13 | 2 / 395 / 1,214 | not translated |
| 1.9, 1.9.2, 1.9.4 | 39 / 82 / 9 | 338 / 156 / 1,117 | not translated |
| 1.10.2 | 39 / 82 / 9 | 356 / 161 / 1,094 | not translated |
| 1.11, 1.11.2 | 86 / 35 / 9 | 376 / 178 / 1,057 | not translated |
| 1.12, 1.12.1, 1.12.2 | 88 / 33 / 9 | 409 / 177 / 1,025 | not translated |
| 1.13, 1.13.1, 1.13.2 | 84 / 46 / 0 | 653 / 54 / 904 | 969 |
| 1.14, 1.14.1 | 101 / 29 / 0 | 784 / 55 / 772 | 1,261 |
| 1.14.3, 1.14.4 | 101 / 29 / 0 | 784 / 55 / 772 | 1,262 |
| 1.15, 1.15.1, 1.15.2 | 102 / 28 / 0 | 804 / 55 / 752 | 1,262 |
| 1.16, 1.16.1 | 107 / 23 / 0 | 984 / 50 / 577 | 1,271 |
| 1.16.2, 1.16.3, 1.16.5 | 108 / 22 / 0 | 991 / 49 / 571 | 1,271 |
| 1.17, 1.17.1 | 113 / 17 / 0 | 1,190 / 47 / 374 | 1,271 |
| 1.18.1, 1.18.2 | 113 / 17 / 0 | 1,203 / 55 / 353 | 1,271 |
| 1.19, 1.19.2 | 118 / 12 / 0 | 1,320 / 41 / 250 | 1,271 |
| 1.19.3 | 119 / 11 / 0 | 1,391 / 30 / 190 | 1,271 |
| 1.19.4 | 124 / 6 / 0 | 1,451 / 21 / 139 | 1,290 |
| 1.20.1 | 124 / 6 / 0 | 1,474 / 12 / 125 | 1,290 |
| 1.20.2 | 124 / 6 / 0 | 1,485 / 12 / 114 | 1,290 |
| 1.20.4 | 126 / 4 / 0 | 1,538 / 6 / 67 | 1,290 |
| 1.20.6 | 130 / 0 / 0 | 1,605 / 0 / 6 | 1,290 |
| 1.21.1 | 130 / 0 / 0 | 1,611 / 0 / 0 | 1,290 |
| 1.21.3, 1.21.4 | 128 / 2 / 0 | 1,609 / 0 / 2 | 1,276 |
| 1.21.5 | 127 / 3 / 0 | 1,608 / 0 / 3 | 1,276 |
| 1.21.6 to 26.3 | 127 / 3 / 0 | 1,605 / 0 / 6 | 1,276 |
| 26.4, 26.4.1 | 127 / 3 / 0 | 1,604 / 0 / 7 | 1,276 |

A silent sound is one whose audio the client does not ship. The table comes from the standalone
adapter in front of a stand-in server that sends every id. MC Hyper itself sends its 1.21.1 recipe
list on join; no run checks what each older client makes of MC Hyper's own list.

Start MC Hyper with `--refract-client-jar /path/to/1.21.1/client.jar` to build and serve the
packs on the normal server port. If players need a different advertised HTTP(S) origin, supply
`--refract-pack-url https://your-minecraft-host`; that origin must forward pack GETs to the
MC Hyper listener. Without the JAR, older players see the named stand-ins in their base appearance.

The optional standalone adapter does the same in front of an offline 1.21.1 server, packs included
on its game port:

```sh
blood build refract_proxy.main -o ./refract-proxy
./refract-proxy --listen 0.0.0.0:25565 --server 127.0.0.1:25566 \
    --client-jar client-1.21.1.jar
```

## Headless proof

`e2e/mchyper.cjs` boots the actual server on an ephemeral port with a disposable copy of an
existing 1.21.1 world. It fills one section of the copied spawn column with the default states
of all 1,060 registered blocks. A client of each version compares every translated cell with that same native
wire column, and verify all 1,332 giveable items through MC Hyper's real inventory path. Clients
from 1.20.2 check every registry packet byte against their version's stock server,
and every tag membership against stock (set order is irrelevant). Pass the optional client JAR
to also download both packs from the game port, verify their hashes, and check a model is present
for every missing item. Each bot also places every ground-placeable block item with its own packets and sees back the stock
result in its own block ids, and opens and uses every block window (`e2e/windows.cjs`). Each bot exercises all recipes advertised by MC Hyper's craft command
with actual vanilla ingredients, then enters the End and checks the Ender Dragon boss bar. The
wire tests separately cover sound IDs, scoreboard updates, particles, and the 1.20.1 recipe adapter.

From `blood-refract/` (Java, Bun and Node needed):

```sh
bun install --cwd e2e && bun install --cwd gen   # also adds the drafted 26.2+ layouts
(cd gen && bun generate.ts)   # regenerates tables/
blood test refract_tests.blood
# Each check runs all 50 releases; side by side they take about 90 s.
node e2e/mchyper.cjs <mchyper-blood> <real-1.21.1-world> [client-1.21.1.jar]
node e2e/parity.cjs <refract-proxy>   # every entity, sound and recipe id
node e2e/items.cjs <mchyper-blood>    # decorated items, a saved map, books, villager trading and anvil naming
# REFRACT_VERSIONS=1.9.4,1.21.1 limits any of them
# Stock decoders over every packet of a run, 26.x only (their jars are not obfuscated):
REFRACT_DUMP=/tmp/dump node e2e/mchyper.cjs ... && bun oracle/check.ts /tmp/dump 26.1 26.2 26.3 26.4 26.4.1
```

`generate.ts` makes six versions at a time; from an empty cache that takes several minutes, later runs
about 80 s. It downloads nothing it already has: for each version `gen/stock.ts`
takes the official server JAR (from `~/.mmt/mappings` when present), runs Mojang's data generator
and, from 1.20.2, records a stock server's Configuration phase. The results stay in
`~/.cache/mchyper-refract` (`REFRACT_CACHE` overrides), outside Git. Delete a version's folder there
to record it again.

## Remaining gaps

Registry/slot coverage is not gameplay parity, and no graphical client has been run. Clients before
1.17 display a 256-block vertical window starting at server Y −64; old clients cannot represent all
newer particles, sounds or command metadata, and 1.8.9 has no boss bar packet (it draws one from the
dragon) and no resource pack. Clients before 1.13 get no recipe packets (1.8 builds its book itself;
1.9–1.12.2 number recipes themselves). The villager check covers the server's own four trades,
which carry no enchantments or other item data.
