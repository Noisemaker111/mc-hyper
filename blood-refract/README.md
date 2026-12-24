# blood-refract: older and newer clients on one server

Players on other Minecraft versions join a 1.21.1 server and get its newer items as stand-ins with
real names and, on older games, a resource pack. Pure Blood, no JVM. The design is inspired by
[TrygveDev/refract](https://github.com/TrygveDev/refract) (MIT); tables come from
[PrismarineJS/minecraft-data](https://github.com/PrismarineJS/minecraft-data) (MIT). See [NOTICE](../NOTICE).

## Run it

In front of any **offline-mode** 1.21.1 server:

```sh
blood build refract_proxy.main -o ./refract-proxy
./refract-proxy --listen 0.0.0.0:25565 --server 127.0.0.1:25566 \
    --client-jar client-1.21.1.jar --pack-listen 0.0.0.0:8163 --pack-url http://my.host:8163
```

`--client-jar` is your own copy of Mojang's 1.21.1 client; the packs for older players are built
from it at start. Without it they see stand-ins without the newer textures.

## Where it stands

| Client | Real Mojang client against a real 1.21.1 server | Protocol bot (`e2e/showcase.js`) |
|---|---|---|
| 1.12.2 | Joins; textures for newer items; throws a Wind Charge and is launched; sees copper and the Autocrafter; fills it and it crafts | all checks pass |
| 1.20.1 | Joins; textures; Wind Charge launches; opens the Autocrafter | all checks pass |
| 1.21.1 | forwarded byte for byte | |
| 1.21.4 | Joins a vanilla server; Wind Charge launches; opens the native Crafter. Behind MC Hyper it failed on missing tags; fixed and tested headless, **not retried with a real client** | all checks pass (vanilla server) |

In front of MC Hyper's own server, protocol bots on all four versions join, stand on the ground and
get items. A real 1.21.1 client joins MC Hyper directly.

## How it works

`Session` takes bytes from each side and returns bytes for the other, with no I/O, so the proxy and
an embedding server can drive the same code. Each version's packet layout is data
(`tables/schema_*`): a packet is decoded by the source layout into named values and written by the
target's, so fields only need code where their meaning changed. A packet whose layout and ids match
both ends is forwarded undecoded.

The steps are not yet one per adjacent release. 1.20.1 and 1.21.4 translate straight to and from
1.21.1, and 1.12.2 is one direct step (`legacy.blood`) that sends only the packets it knows.

## Limits

- Offline mode only, both sides.
- 1.12.2 sees heights -64 to 191. Newer blocks show as the closest old block.
- 1.12.2 has no particles for wind bursts, no recipe book, commands list, scoreboards, boss bars or
  mob metadata; most sounds are silent. Only dropped items carry their look.
- 1.20.1 and 1.21.4 get no recipes, advancements, particles or entity attributes.
- A 1.12.2 player who right-clicks a block holding a newer usable item sends one extra "use" once
  the server has answered without opening a window.

## Tables and tests

```sh
cd gen && bun install && bun generate.ts     # regenerate tables/ from minecraft-data
blood test refract_tests.blood
cd e2e && bun install                        # needs a running 1.21.1 server with RCON, and the proxy
node showcase.js --port 25565 --rcon 25575 --rcon-password <pw>
```

## Provenance

`reference.json` lists this folder under `ignore`: it is not a port of original game code, so there
is no function to cite. Its packet layouts and ids are generated from minecraft-data, and what it
claims is checked against a real Mojang server and clients and by `refract_tests.blood`.
