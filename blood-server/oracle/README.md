# Asking Minecraft for its data (`blood-server/oracle/`)

The server does not hand-copy Minecraft's numbers. The programs here load Mojang's own 1.21.1 classes and data, ask them, and write the answers as Blood tables. A second group runs the real server and this one side by side and compares what they do. None of this runs as part of the server.

## Setting up

```sh
bash truth-pack/server-numbers/setup.sh
```

This puts Mojang's server under `~/.mmt/game/1.21.1-server`, outside Git: `server.jar` as shipped, `inner.jar` (the real server inside it), `server-named.jar` (the same with Mojang's readable names) and `libs/`. It fetches Java 21 into `jdk/` there if no JDK 21 or newer is found.

## Writing a table

The first comment of each program gives its exact class path, its arguments and the file it writes. Most follow this pattern, from the repository root:

```sh
game="$HOME/.mmt/game/1.21.1-server"
java -cp "$game/server-named.jar:$game/libs/*" blood-server/oracle/Explosions.java blood-server/mc-proto/explosion_1211.blood
```

Never edit a generated table by hand; change the program and run it again. Where each table goes:

| Output | Written by |
| --- | --- |
| `mc-proto/*_1211.blood` | `Animals`, `BlockEntities`, `Brains`, `Combat`, `CommandMessages`, `Compostables`, `Drops`, `EntityLifecycle`, `Environment`, `Explosions`, `Goals`, `Join`, `Names`, `Registries`, `Seats`, `Sounds`, `Spawns`, `Trades`, `WorldPresets` |
| `mc-proto/` `recipes_1211`, `items_1211`, `enchants_1211` and `blood-rules/stacks_1211` | `recipes.ts`, which runs `Items.java` and checks its recipe packet against a stock server's |
| `mc-proto/enchantment_effects_1211` | `enchantments.ts` |
| `mc-proto/old_names` | `old-names.ts`, which runs `OldNames.java` and `OldShown.java` |
| `mc-world/` | `Entities`, `Fire`, `Mobs` (`kinds_1211`), `OldWorlds`, `RandomTicks`, and from a later release's server: `NewerBlockEntities`, `NewerEntities`, `NewerWorlds` |
| `blood-rules/` | `BlockMaterials`, `Boxes`, `Connections` (`shapes_1211`), `Digging`, `Light`, `MenuSlots`, `Paths`, `Placing`, `Support`, `Updates` (`update_facts_1211`), and `use.cjs record` (`use_1211`) |

Three tables come from elsewhere: `item_defaults_1211` from `tools/gen-item-defaults.ts`, `jukebox_1211` from `tools/gen-jukebox.py`, and `mc-proto/newer_content` from `blood-refract/gen/generate.ts`. Two have no program here that can write them again: `mc-world/block_states_1211`, which was made from Rust code since removed, and `mc-proto/item_ids_1211`, which was made from Mojang's `registries.json` report.

## Mob goals, brains and entity lifecycle

These programs need real mobs to look at, so they are compiled together with the setup classes in `truth-pack/server-numbers/ask`, which build a level with nobody in it. `MenuSlots`, `Mobs` and `Paths` need the same classes.

```sh
game="$HOME/.mmt/game/1.21.1-server"
work=$(mktemp -d /var/tmp/mob-registrations.XXXXXXXX)
classes="$work:$game/server-named.jar:$game/libs/*"
out="$PWD/blood-server/mc-proto"
javac -proc:none -d "$work" -cp "$classes" truth-pack/server-numbers/ask/*.java blood-server/oracle/{Goals,Brains,Mobs,EntityLifecycle}.java
(
  cd "$work" || exit 1
  java -Djava.io.tmpdir="$work" -cp "$classes" Goals "$out/goals_1211.blood"
  java -Djava.io.tmpdir="$work" -cp "$classes" Brains "$out/brains_1211.blood"
  java -Djava.io.tmpdir="$work" --add-opens java.base/java.lang=ALL-UNNAMED -cp "$classes" EntityLifecycle "$out/entity_lifecycle_1211.blood"
)
blood test mc_proto
```

`goals_1211.blood` has one row for each goal a mob registers, `kind selector priority class numbers`, in the order the mob registers them. The numbers are the ones its constructor was given. The file also holds each kind's head-turning limits, whether its anger lasts, its navigation class and its path costs.

`brains_1211.blood` holds, for each mob with a brain, its memories, what each activity requires and clears, its schedule and its behaviours:

- A behaviour row is `kind|priority|activity|description|tree`. When a mob registers the same description twice, the second gets ` (2)`.
- The tree lists the behaviour and then its children, separated by `;`. Each part is `children:action:weight:min:max:memories:arguments`, where min and max are the duration in ticks.
- A memory is written `+name` when it must have a value, `-name` when it must have none and `=name` when it only has to be registered.

`entity_lifecycle_1211.blood` lists which kinds age, and how each projectile flies: its class of flight, gravity and, for accelerating ones, whether it burns and how it slows in air and water. A projectile that is not registered gets no profile rather than a guess.

The behaviour itself is Blood code in `mc-proto` (`mob_goals`, `mob_brain`, `village_brain`, `projectile_tick`). `step_brain_sensors` runs perception before behaviours are chosen; calling `step_brain` after it in the same tick reuses that sample and moves the clock once. The live tick and the scorer, which runs one goal or behaviour alone, use the same code.

## Comparing with the real server

These start servers and real protocol clients, so they need `bun install` in `blood-refract/e2e` first, a built `mchyper-blood` and Java for Mojang's server.

| Command | What must come out equal |
| --- | --- |
| `node blood-server/oracle/menus.cjs <server.jar> <mchyper-blood>` | Every slot sent back after opening block windows, crafting, and shift-clicking |
| `node blood-server/oracle/enchant.cjs <server.jar> <mchyper-blood>` | Enchanting table offers and results for the same seeds |
| `node blood-server/oracle/maps.cjs <server.jar> <mchyper-blood>` | Cartography table results and the saved map files |
| `node blood-server/oracle/books.cjs <server.jar> <mchyper-blood>` | Written, signed and copied books, and each server reading the other's saved player |
| `node blood-server/oracle/use.cjs check <mchyper-blood> <use-states.json>` | What a bare right-click does, against the answers `use.cjs record` took from the real server |

`<use-states.json>` is written by `Support.java`. `harness.cjs` is what they share.
