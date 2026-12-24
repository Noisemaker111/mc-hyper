# Refract: cross-version Minecraft on MC Hyper

Connect a **1.12.2, 1.19.4, 1.20.1, 1.21.1, or 1.21.4** Java Edition client to the normal
`mchyper-blood` port. Refract is part of the server; no separate proxy or listening socket is
required. The server runs a 1.21.1 world in offline mode, and 1.21.1 uses the native wire path.

## Registries and assets

- Item, block-state, and sound tables come from real version data in
  [PrismarineJS/minecraft-data](https://github.com/PrismarineJS/minecraft-data) (MIT).
  The generator composes registry edges through 1.13.2, 1.16.5 and 1.20.6 on the way to older
  versions. These are **data checkpoints**, not additional connectable versions. It ranks
  unknown blocks by real collision shapes, state properties, material and names, then uses the
  actual pre-flattening ID/metadata table at the legacy boundary. Packet adapters still run
  directly between the endpoint protocols.
- All missing older items receive distinct keys: a durability override in 1.12.2 or
  CustomModelData in 1.19.4 and 1.20.1. The optional resource pack builds item models/textures from an
  operator-supplied 1.21.1 client JAR; anything the builder cannot draw retains its base look.
  Placed blocks use fallback states. Blocks and items Mojang only renamed (`grass`/`short_grass`,
  `scute`/`turtle_scute`) map to each other, and a 1.12.2 id stands for one server item only.
- 1.21.4 configuration sends the 325 entries of all 12 vanilla synced registries, and 546 tags
  in 13 registries. The tag generator resolves nested tags using Mojang's vanilla definitions
  and exact client IDs, and requires the result to match a clean Mojang server's configuration.
  This is the target client's vanilla configuration; custom datapack registries/tags aren't translated.

The Play adapters translate scoreboard updates, boss bars, advancements, positional sounds and
particles where the target protocol can represent them. The 1.20.1 adapter also projects 1.21.1
recipe declarations by serializer and converts ingredient/result stacks through the item tables.

Start MC Hyper with `--refract-client-jar /path/to/1.21.1/client.jar` to build and serve the
packs on the normal server port. If players need a different advertised HTTP(S) origin, supply
`--refract-pack-url https://your-minecraft-host`; that origin must forward pack GETs to the
MC Hyper listener. Without the JAR, older players see the named stand-ins in their base appearance.

The optional standalone adapter can also serve packs in front of an offline 1.21.1 server:

```sh
blood build refract_proxy.main -o ./refract-proxy
./refract-proxy --listen 0.0.0.0:25565 --server 127.0.0.1:25566 \
    --client-jar client-1.21.1.jar --pack-listen 0.0.0.0:8163 --pack-url http://my.host:8163
```

## Headless proof

`e2e/mchyper.cjs` boots the actual server on an ephemeral port with a disposable copy of an
existing 1.21.1 world. It fills one section of the copied spawn column with the default states
of all 1,060 registered blocks. Five clients compare every translated cell with that same native
wire column, and verify all 1,332 giveable items through MC Hyper's real inventory path. The
1.21.4 client checks every registry packet byte against stock,
and every tag membership against stock (set order is irrelevant). Pass the optional client JAR
to also download both packs from the game port, verify their hashes, and check a model is present
for every missing item. Each bot also places every ground-placeable block item with its own packets and sees back the stock
result in its own block ids. Each bot exercises all recipes advertised by MC Hyper's craft command
with actual vanilla ingredients, then enters the End and checks the Ender Dragon boss bar. The
wire tests separately cover sound IDs, scoreboard updates, particles, and the 1.20.1 recipe adapter.

From `blood-refract/`, with a clean offline Mojang 1.21.4 server running locally:

```sh
bun install --cwd e2e
node e2e/capture-config.cjs 1.21.4 <stock-port> /tmp/stock-config.json
blood test refract_tests.blood
node e2e/mchyper.cjs <mchyper-blood> <real-1.21.1-world> /tmp/stock-config.json [client-1.21.1.jar]
```

To regenerate protocol/registry tables, run `bun install && bun generate.ts` in `gen/`.
For 1.21.4 Configuration, use the same stock capture plus the same version's Mojang data
generator (`java -DbundlerMainClass=net.minecraft.data.Main -jar server.jar --reports` in a
scratch directory) and extract `data/*/tags/*` from the unpacked `versions/1.21.4/server-1.21.4.jar`.
Then run `bun vanilla-tags.ts 1.21.4 <generated/reports> <extracted-data-root> <stock-config.json>`
from `gen/`. The capture and JARs stay outside Git.

## Remaining gaps

Registry/slot coverage is not gameplay parity. 1.12.2 displays a 256-block vertical window
starting at server Y −64 and cannot represent all newer particles, sounds, or command metadata.
The 1.12.2 numeric recipe book and the 1.21.4 recipe-display protocol remain open, and MC Hyper
does not yet expose its full recipe/advancement registry in Play. Versions other than the five
listed above are not supported yet.
