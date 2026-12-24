# Refract: cross-version Minecraft on MC Hyper

Connect a Java Edition client from **1.8 to 1.21.4** (the releases listed below; not every one in between) to the normal
`mchyper-blood` port. Refract is part of the server; no separate proxy or listening socket is
required. The server runs a 1.21.1 world in offline mode, and 1.21.1 uses the native wire path.

## Who can join

Tested with a headless client: 1.8.9, 1.9.4, 1.10.2, 1.11.2, 1.12, 1.12.1, 1.12.2, 1.16.2, 1.16.3,
1.16.5, 1.18.1, 1.18.2, 1.19.4, 1.20.1, 1.20.2, 1.20.4, 1.20.6, 1.21.1, 1.21.3 and 1.21.4.

These send the same protocol number as a tested release, so they take the same path, but no client
of theirs was run: 1.8–1.8.8, 1.16.4, 1.18, 1.20, 1.20.3, 1.20.5, 1.21 and 1.21.2.

Cannot join: 1.9–1.9.2, 1.11, 1.13.x, 1.14.x, 1.15.x, 1.16–1.16.1, 1.17.x, 1.19–1.19.3 and 1.21.5+.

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
  CustomModelData from 1.18.2 through 1.20.6 (as item components on 1.20.6). The optional resource pack builds item models/textures from an
  operator-supplied 1.21.1 client JAR; anything the builder cannot draw retains its base look.
  Placed blocks use fallback states. Blocks and items Mojang only renamed (`grass`/`short_grass`,
  `scute`/`turtle_scute`) map to each other, and a pre-1.13 id stands for one server item only.
- Clients before 1.17 hold heights 0–255 and see the server's −64 to 191. 1.8 to 1.12.2 use
  numeric block and item ids (`legacy.blood`, `protocol_18.blood`); 1.16.x gets its own chunk and
  light packets (`low_world.blood`).
- Block windows open by each version's own menu id (`windows.blood`). A window the client lacks is
  shown as a 3×3 dispenser grid with the same slots; stonecutter, loom and cartography table have no
  screen before 1.14.
- Clients from 1.14 to 1.20.1 are sent their version's vanilla tags after the join packet,
  compared with what a stock server of that version sends.
- Clients from 1.20.2 get their own version's vanilla registries and tags in Configuration. The
  generator resolves nested tags from Mojang's data files and fails unless they equal what a stock
  server of that version sends. Custom datapack registries/tags aren't translated.

The Play adapters translate scoreboard updates, boss bars, advancements, positional sounds and
particles where the target protocol can represent them. The 1.16.5–1.21.1 adapters also send 1.21.1
recipe declarations by serializer, with ingredient and result stacks converted through the item tables.
1.21.3 and 1.21.4 get their recipe book instead (`recipe_book.blood`): one numbered display per unlocked
recipe, the workstation item sets and the stonecutter's offers, and their book clicks reach the server
under the recipe's name.

### What a client is shown

`e2e/parity.cjs` sends all 130 entity types, 1,611 sound ids and (where translated) the 1,290
recipes of a stock 1.21.1 server to each version, and judges what arrives against Mojang's data.

| Client | Entities: same / stand-in / not shown | Sounds: same / same audio / silent | Recipe book |
| --- | --- | --- | --- |
| 1.8.9 | 67 / 50 / 13 | 2 / 395 / 1,214 | not translated |
| 1.9.4 | 39 / 82 / 9 | 338 / 156 / 1,117 | not translated |
| 1.10.2 | 39 / 82 / 9 | 356 / 161 / 1,094 | not translated |
| 1.11.2 | 86 / 35 / 9 | 376 / 178 / 1,057 | not translated |
| 1.12, 1.12.1, 1.12.2 | 88 / 33 / 9 | 409 / 177 / 1,025 | not translated |
| 1.16.2, 1.16.3, 1.16.5 | 108 / 22 / 0 | 991 / 49 / 571 | 1,271 (they lack 19 recipes' serializers) |
| 1.18.1, 1.18.2 | 113 / 17 / 0 | 1,203 / 55 / 353 | 1,271 (they lack 19 recipes' serializers) |
| 1.19.4 | 124 / 6 / 0 | 1,451 / 21 / 139 | 1,290 |
| 1.20.1 | 124 / 6 / 0 | 1,474 / 12 / 125 | 1,290 |
| 1.20.2 | 124 / 6 / 0 | 1,485 / 12 / 114 | 1,290 |
| 1.20.4 | 126 / 4 / 0 | 1,538 / 6 / 67 | 1,290 |
| 1.20.6 | 130 / 0 / 0 | 1,605 / 0 / 6 | 1,290 |
| 1.21.1 | 130 / 0 / 0 | 1,611 / 0 / 0 | 1,290 |
| 1.21.3, 1.21.4 | 128 / 2 / 0 | 1,609 / 0 / 2 | 1,276 (14 special crafting recipes have no page) |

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
bun install --cwd e2e && bun install --cwd gen
(cd gen && bun generate.ts)   # regenerates tables/
blood test refract_tests.blood
node e2e/mchyper.cjs <mchyper-blood> <real-1.21.1-world> [client-1.21.1.jar]
node e2e/parity.cjs <refract-proxy>   # every entity, sound and recipe id
# REFRACT_VERSIONS=1.9.4,1.21.1 limits either run
```

The first run of `generate.ts` downloads nothing it already has: for each version `gen/stock.ts`
takes the official server JAR (from `~/.mmt/mappings` when present), runs Mojang's data generator
and, from 1.20.2, records a stock server's Configuration phase. The results stay in
`~/.cache/mchyper-refract` (`REFRACT_CACHE` overrides), outside Git. Delete a version's folder there
to record it again.

## Remaining gaps

Registry/slot coverage is not gameplay parity, and no graphical client has been run. Clients before
1.17 display a 256-block vertical window starting at server Y −64; old clients cannot represent all
newer particles, sounds or command metadata, and 1.8.9 has no boss bar packet (it draws one from the
dragon) and no resource pack. Clients before 1.13 get no recipe packets (1.8 builds its book itself;
1.9–1.12.2 number recipes themselves). The villager trading screen is not translated for numeric
clients. Releases listed under "Cannot join" need adapter work.
