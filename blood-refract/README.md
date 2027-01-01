# blood-refract

Refract lets Java Edition clients of other releases, from 1.8 to 26.4.1, join a 1.21.1 server. It sits between client and server and rewrites each packet into the other side's format. It is built into our server, so no proxy or second port is needed. It can also run alone in front of any offline 1.21.1 server.

A 1.21.1 client's packets pass through untouched. Every other supported release goes through the tables this package generates. Being able to join is not the same as playing as the real game does; [Checks](#checks) says what is looked at.

## Running it

In our server it is always on. To serve resource packs that give older clients the looks of newer items, add a 1.21.1 `client.jar` of your own:

```sh
mchyper-blood --world <world> --refract-client-jar <client.jar> [--refract-pack-url https://your.host]
```

Packs are served on the game port. Use `--refract-pack-url` when players reach the server under another address, which must pass pack downloads on to the game port. Without the jar, items an older client lacks show as a named stand-in.

Alone, in front of another server (from the repository root):

```sh
blood build refract_proxy.main -o refract-proxy
./refract-proxy --listen 0.0.0.0:25565 --server 127.0.0.1:25566 [--client-jar <client.jar>] [--pack-url <url>] [--motd <text>]
```

## Which releases

`VERSIONS` in `gen/generate.ts` is the one list of releases that can join. Everything per release is generated from it, so adding a release starts there. `also` in that list names releases that share another's format; no check runs a client of those.

- Releases up to 26.1 take their packet layouts from [minecraft-data](https://github.com/PrismarineJS/minecraft-data) (MIT). It has not released 26.2 and later, so `gen/drafts.ts` takes those from pinned commits of its unmerged branches.
- Item, entity, sound, particle, window and block-entity numbers come from each release's own Mojang data generator. 1.13 and older have no such report, so theirs come from minecraft-data, which has one sound list for a family of releases.
- `gen/entity-data.ts` writes `tables/entity_data.blood`, how each release numbers what an entity shows of itself, from what `oracle/EntityData.java` reads in each release's server jar.

## How missing things are shown

- **Blocks.** Block states are translated through a chain of releases (`CHECKPOINTS` in `gen/generate.ts`). A block the client lacks becomes the closest by collision shape, properties, material and name.
- **Items.** Every missing item gets a key of its own, so the client can hand it back unchanged. From 1.14 that is CustomModelData on paper; from 1.9 to 1.12.2 a numbered unbreakable diamond hoe; on 1.8 a tag on a look-alike. 1.13 clients and 1.8 get no pack, because neither can show a different picture for such an item.
- **Entities and sounds.** A missing entity becomes the closest in kind, size and name. A missing sound becomes the one that plays the most of the same audio files, or nothing when no file is shared.
- **Heights.** Clients before 1.17 hold heights 0 to 255. They see the overworld from y -64 to 191, lifted by 64 (`low_world.blood`). The Nether, the End and worlds begun before 1.18 are not lifted.
- **Windows.** Where a window does not exist or has other slots, the client sees a 3×3 grid with the same slots in order: the smithing table before 1.19.4, the grindstone before 1.14, and the brewing stand on 1.8 (`windows.blood`).
- **Recipes.** Clients before 1.13 are sent none, because they number or build their own. From 1.21.3 a client gets a recipe book built from the server's recipes instead (`recipe_book.blood`).
- **Registries and tags.** Clients from 1.20.2 get their own release's registries and tags while joining. The generator stops if the tags it works out differ from what that release's stock server sends. Registries and tags that a data pack adds are not translated.

## Where things are

| Files | What they do |
| --- | --- |
| `session.blood` | One player's translation: bytes in, bytes out, no network of its own. The server and the proxy both use it |
| `schema.blood`, `codec.blood`, `value.blood` | Read a packet by one release's layout and write it by another's, matching fields by name |
| `play.blood`, `play_ui.blood`, `classic.blood`, `newer.blood` | The steps play packets take; `classic` is before 1.19, `newer` is 1.21.5 and later |
| `legacy.blood`, `protocol_18.blood` | 1.8 to 1.12.2. Only packets named there are sent, so an unknown layout never reaches such a client |
| `slots.blood`, `components.blood`, `books.blood`, `trading.blood` | Item stacks and what they carry, books, and villager and anvil windows, including the old plugin channels |
| `pack.blood`, `pack_http.blood` | Build the resource packs from the player's jar and serve them |
| `tables/` | Generated; do not edit |

## Generating the tables

Needs Java, Bun, Node and a network connection. Run from `blood-refract/`:

```sh
bun install --cwd e2e && bun install --cwd gen   # also adds the layouts drafts.ts pins
(cd gen && bun generate.ts)
```

For each release `gen/stock.ts` takes Mojang's server jar, runs its data generator and records what a stock server sends while a client joins. The results stay in `~/.cache/mchyper-refract` (`REFRACT_CACHE` moves it), outside Git. Delete a release's folder there to have it made again.

## Checks

`blood test refract` from the repository root runs this package's own tests, and the workflows run them when it changes. The [truth pack](../truth-pack/README.md)'s `clients` family replays recorded sessions of other releases' clients against our server.

The scripts in `e2e/` are run by hand, from `blood-refract/`, after the tables have been generated once. They use a JavaScript protocol library, not a graphical client.

```sh
node e2e/mchyper.cjs <mchyper-blood> <a 1.21.1 world> [client.jar]   # works on a copy of the world
node e2e/parity.cjs <refract-proxy>
node e2e/items.cjs <mchyper-blood>
```

- `mchyper.cjs` joins our server with each release and compares chunks, registries and tags, placed blocks, block windows and crafting. Given the jar it also downloads and checks the packs.
- `parity.cjs` sends every entity, sound and recipe number through the proxy and judges what arrives by Mojang's own data. It prints what is the same, a stand-in or missing for each release; `PARITY_LIST=1` names them.
- `items.cjs` hands each release decorated items, a map and books, has it copy them, trade and use an anvil, and reads the saved player back.

`REFRACT_VERSIONS=1.9.4,1.21.1` limits any of them. To have stock code read every packet of a run (26.x only, because those jars keep their real names; `Decode.java` needs Java 25):

```sh
REFRACT_DUMP=/tmp/dump node e2e/mchyper.cjs <mchyper-blood> <world>
bun oracle/check.ts /tmp/dump 26.1 26.2 26.3 26.4 26.4.1
```
