# Server (`blood-server/`)

A Minecraft 1.21.1 server (protocol 767) rewritten in Blood. This is the main active work in the repository and it is not finished: many things the real server does are still missing or different. What has been checked against Minecraft's own code, and what has not, is published after merges on the [`server-list` branch](https://github.com/Noisemaker111/mc-hyper/tree/server-list); recorded play sessions are scored on the [`score` branch](https://github.com/Noisemaker111/mc-hyper/tree/score). Use those rather than any sentence here to decide whether something works.

The server itself starts no `java` process. It is not free of C or Java, though: it links [`blood-jvm`](../blood-jvm/README.md), whose C bridges (`*.c`) and zlib come with it, and running plugins or converting an old world needs the class library of an installed JDK, which `blood-jvm` runs inside the server.

## Running it on a server folder

Work on a copy of the folder first. Start `mchyper-blood` inside the folder with no arguments, or point it there:

```sh
./mchyper-blood --pack /path/to/server
```

With `--pack`, or when the current folder has a `server.properties` and neither `--world` nor `--mods-dir` is given, the server reads the folder's settings, serves its world and runs its `plugins/`. Command-line options override `server.properties`.

A folder is refused, with exit code 2 and nothing written, when it has no readable `server.properties`, when `eula.txt` does not say `eula=true`, when `versions/` names only releases other than 1.21.1, when `level.dat` cannot be parsed (or is missing beside region files), or when it has plugins and no suitable Java is found.

| What is in the folder | What happens |
| --- | --- |
| A vanilla 1.21.1 world | Served and saved. |
| No world | One is made from `server.properties`. `level-type` may be `normal`, `large_biomes`, `amplified` or `flat` (with `generator-settings`). Other types, and `generate-structures=false` on a world that is not flat, are refused. |
| A world of an older release | If it holds chests or other block entities, mobs or players, it is converted once with Mojang's own upgrader and the old folder is kept: see [upgrade](upgrade/README.md). If that cannot finish, the world is read-only. A world of bare blocks is read as it is. |
| A world of a newer release | Chunks are read, but if it holds chests, mobs or players in that release's form the world is read-only. |
| Paper or Spigot folders `<world>_nether` or `<world>_the_end` | Read-only, because those separate folders are not read. |
| JARs in `plugins/` | See [Plugins](#plugins). |
| JARs in `mods/` | See [Mods](#mods-paused). |

Read-only means players can change things, but the changes are gone when the server stops; the log says so at start. `--write-world` overrides this for Paper folders and mods. It does not override it for a world holding another release's chests, mobs or players, because saving would lose them.

New ground, mob and chest loot and advancements are read from the game's JAR in the folder: `versions/1.21.1/server-1.21.1.jar`, `versions/1.21.1/paper-1.21.1.jar`, `libraries/net/minecraft/server/1.21.1/server-1.21.1.jar` or `server.jar`, the first that exists. Structures built from templates, such as villages, trial chambers and igloos, need it too. Without it the log says `NO STRUCTURE TEMPLATES` and `NO LOOT TABLES`, and those things are missing. Running a 1.21.1 `server.jar` once unpacks the first of these.

### Settings that are read

These keys of `server.properties` have an effect:

- Network: `server-ip` (a numeric IPv4 address), `server-port`, `motd`, `max-players`, `network-compression-threshold`, `enable-status`, `accepts-transfers`, `bug-report-link`
- RCON: `enable-rcon`, `rcon.port`, `rcon.password` (RCON stays off while the password is empty)
- Who may join: `online-mode`, `prevent-proxy-connections`, `white-list`, `enforce-whitelist`, `player-idle-timeout`, `op-permission-level`
- World: `level-name`, `level-seed`, `level-type`, `generator-settings`, `generate-structures`, `hardcore` (written into a new world), `view-distance` (held between 2 and 16), `simulation-distance`
- Play: `gamemode`, `force-gamemode`, `difficulty`, `pvp`, `spawn-animals`, `spawn-monsters`, `spawn-npcs`, `enable-command-block`
- Resource pack: `resource-pack`, `resource-pack-sha1`, `resource-pack-id`, `resource-pack-prompt`, `require-resource-pack`

The server does nothing with the others. That includes `spawn-protection`, `allow-nether`, `allow-flight`, `max-world-size`, `enable-query` and `function-permission-level`, so do not rely on them.

### Options

| Option | Meaning |
| --- | --- |
| `--pack <dir>` | The server folder to run. |
| `--write-world` | Save a world that would be read-only, within the limits above. |
| `--world <dir>` | Serve a world folder without a server folder (see below). |
| `--host <IPv4>`, `--port <n>` | Where to listen. An address that is not numeric IPv4 becomes `127.0.0.1`. Port 0 picks a free one. |
| `--rcon-port <n>`, `--rcon-password <text>` | `--rcon-port` turns RCON on. |
| `--online-mode true\|false` | Whether players must prove their account. |
| `--session-host <url>` | Ask another session service than Mojang's. Used by the sign-in checks. |
| `--radius <n>`, `--max-players <n>`, `--motd <text>`, `--compress <n>` | View distance, player limit, list text, compression threshold (-1 for none). |
| `--seed <n>` | Seed without a server folder. Only a whole number from 0 up is understood; anything else becomes 42. |
| `--autosave-ticks <n>` | Ticks between saves; 6000 (five minutes) unless given, 0 for none. |
| `--mobs <n>`, `--mob-spread <blocks>` | Put mobs around the spawn at start, for testing. |
| `--refract-client-jar <jar>`, `--refract-pack-url <url>` | Item textures for clients of older releases: see [Refract](../blood-refract/README.md). |
| `--replay <trace>`, `--replay-out <file>`, `--replay-save` | Play a recorded session in memory instead of listening. Used by the [scorer](../truth-pack/README.md). |
| `--version`, `-V` | Print the version and exit. |
| `--mods-dir`, `--aot-cache`, `--target-jar`, `--compile-mods` | Part of the paused mod work. |

An option the server does not know is ignored without a message, so check the spelling.

Once it is listening, the server prints one line starting `READY` to standard output, with its port and what it loaded. Scripts wait for that line. Most other messages go to standard error. The server does not read commands typed into its console: use RCON or an operator in the game. `/stop`, Ctrl+C (`SIGINT`) and `SIGTERM` stop it after saving.

Without a server folder (`--world`, or no inputs at all) the server is a test setup: it listens on `127.0.0.1`, starts new players in creative mode, has no loot tables or advancements, and does not save players' inventories, statistics or advancements. Everybody is an operator while it listens on `127.0.0.1`, and nobody is on any other address.

### Signing in

With `online-mode=true`, the default in a server folder, login goes the way the real server's does: a key request, an encrypted connection, and a question to `sessionserver.mojang.com` about who the player is. Then the player bans, whitelist, address bans and player limit are checked, in that order. The server reads `ops.json`, `whitelist.json`, `banned-players.json` and `banned-ips.json` at start, and the `/op`, `/whitelist`, `/ban` and `/pardon` commands write them.

To run a folder offline, set `online-mode=false` in `server.properties` rather than passing `--online-mode false`. Only the property makes the server derive player ids from names as vanilla does; the option alone takes whatever id the client sends, so players would not find their saved inventories.

Clients of other releases join through [Refract](../blood-refract/README.md), which lists which ones. One case is refused online: a 1.19 to 1.19.2 client that answers the key request with a signature.

The checks below use a made-up session service on the same machine, not a real Mojang account. The HTTPS connection to the real one is made by Blood's own TLS code.

```sh
bash truth-pack/server-numbers/setup.sh      # once: Mojang's 1.21.1 server with readable names, and Java 21 if needed
G=~/.mmt/game/1.21.1-server
java -cp "$G/server-named.jar:$G/libs/*" blood-server/sign-in/VanillaJoin.java <mchyper-blood> <empty folder>
NODE_PATH=<folder holding minecraft-protocol 1.68.0> node blood-server/sign-in/old_versions.cjs <mchyper-blood> <empty folder>
```

`VanillaJoin.java` joins with Mojang's own network classes, and `old_versions.cjs` joins as several older releases.

### Operators and commands

Operators are matched by player id in `ops.json`, and each command asks for the permission level in `mc-proto/permissions.blood`. A command somebody may not use is answered as an unknown one. Once a plugin has enabled, permissions come from the plugins instead.

Besides Minecraft's commands the server has its own: `/tps`, `/mods`, `/plugins` (`/pl`), `/dim` (`/dimension`), `/craft` and `/spawnmob`. `/debug function`, `/perf` and `/jfr` write their files under `debug/` in the server folder; the JDK's `jfr print` reads the last kind, which holds server tick events only.

Data packs in the world's `datapacks/` folder, as folders or zips, can supply functions, function tags, loot tables, predicates and item modifiers. `/reload` picks up new packs and reads those five kinds again; it does not rebuild other registries.

### What is saved

The server saves on `/save-all`, at every autosave, when a player leaves (that player only) and when it stops. `/save-off` and `/save-on` control the autosave. Region, entity, player and `level.dat` files are written beside the old one and then swapped in.

| Files | Contents |
| --- | --- |
| `level.dat` | Seed, game rules, time, weather, spawn, border, boss bars, scheduled functions, chosen data packs |
| `region/`, `DIM-1/region/`, `DIM1/region/` | Blocks, block entities and waiting block and fluid ticks |
| `entities/` in each dimension | Mobs (Overworld only) and dropped items |
| `playerdata/`, `advancements/`, `stats/` | One file for each player |
| `data/` | Maps, scoreboard, raids, forced chunks, random sequences, command storage |

What the server does not understand is kept as it was where possible. Player tags it does not model keep the file's value, and a block entity is written over its stored record, so names, locks and unusual item data stay. Mobs stored in the Nether or the End stay on disk untouched, because the server only runs mobs in the Overworld. An unreadable player file is left alone and that player is not saved; the previous version of a good one is kept as `.dat_old`.

A stored chunk that cannot be read, because it is damaged or uses LZ4 compression, is generated again as the real server would do. Before it is overwritten, its stored bytes are copied to `c.<x>.<z>.unreadable-<n>` beside the region file, and the log says where.

### Plugins

The server can load Bukkit, Spigot and Paper plugins. This is partial: a plugin may not enable, or may fail later, so test each one on a copy.

- The folder must be a Paper 1.21.1 server that Paper itself has started once, because plugins run against the real Paper API and server JARs in its `libraries/` and `versions/`. Without them no plugin runs, and the log says so.
- A JDK 21 must be installed, in `JAVA_HOME` or a usual place. No other release is used for 1.21.1. If there is none, the folder is refused.
- Plugin code runs on `blood-jvm`. Only the server side of the API is written here (`bukkit-host/java`). A call that side does not have throws `UnsupportedOperationException` and logs `[severe/MC Hyper] not implemented: <method>`.
- There is no Minecraft server object behind the API, so plugins that reach into server internals (NMS) fail there. WorldEdit is the exception: `WorldEditAdapter.java` stands in for its own adapter.
- Only some events are raised. The line logged when a plugin enables lists them.
- `plugin.yml` and `paper-plugin.yml` are both read. Of `config/paper-global.yml` only the no-permission message is used; for the rest, plugins see Paper's defaults.
- What plugins keep on a player, a mob or a dropped item (`getPersistentDataContainer`) is saved with it, as CraftBukkit does.
- When a plugin uses items or registries, Minecraft's registries are filled first. That start is kept under `~/.cache/mc-hyper/starts` and reused while the JARs and Java stay the same.

Each plugin's outcome is logged at start and shown by `/plugins`.

To work on it:

```sh
bun tools/fetch-paper.ts                         # Paper 1.21.1 and two published plugins, outside Git
bun blood-server/bukkit-host/generate.ts         # after editing bukkit-host: rewrites mc-proto/bukkit_host_classes.blood
JAVA_HOME=<jdk 21> bun tools/plugin-check.ts     # builds and starts the server, runs a command, joins a player
bun tools/plugin-corpus.ts                       # fetches the plugins pinned in tools/plugin-corpus.json
$JAVA_HOME/bin/java tools/PluginScan.java        # lists the API calls they make that are not answered
JAVA_HOME=<jdk 21> bun tools/plugin-replay.ts --java [name...]                     # the host code on a JDK, with no server
JAVA_HOME=<jdk 21> bun tools/plugin-replay.ts --server <mchyper-blood> [name...]   # the built server
```

`--java` answers from an empty stand-in world, so a plugin that is clean there can still fail on the server. `--failing <regex>` repeats only the plugins one cause stopped, and `--resume` finishes an interrupted sweep.

### Mods (paused)

**Paused.** Work on mods, modpacks and mod loaders is on hold. The code is kept and nothing here is a claim that it works today. A folder with JARs in `mods/` is refused unless its loader is Fabric or NeoForge, and is read-only unless `--write-world` is given. The code is `mc-proto/mod_*.blood` and `mc-world/mod_blocks.blood`; see [door two](../door-two/README.md).

## Building and testing

Run everything from the repository root, so all packages share one `.blood` store.

```sh
blood pkg fetch
blood check
blood test                   # all of them: naming a package takes longer
blood build mchyper_blood.main --release -o ./mchyper-blood
```

Linking needs `ld.lld` on the path. Some tests read Mojang's 1.21.1 server JAR from `~/.mmt/mc-hyper/vanilla/1.21.1/server.jar`; `.github/blood-tests.sh`, which the workflows run, fetches it. Code that does not compile can make `blood test` hang, so run `blood check` first.

There are three ways to compare with the real game:

- [`truth-pack/server-numbers`](../truth-pack/server-numbers/README.md) asks Minecraft's own classes and this server the same questions. `bun truth-pack/server-numbers/score.ts <name>` shows each wrong answer for one thing.
- [`truth-pack/server`](../truth-pack/README.md) replays recorded sessions of a real client into this server. `bun truth-pack/server/score.ts <round>` shows what differs.
- The `.cjs` programs in [`oracle/`](oracle/README.md) drive both servers over the network with the same clicks.

Both truth packs and `mc-proto/replay.blood` are locked: only the recorder lane changes them.

`test_*_live.ts` are older scripts that play against a server over TCP. No workflow runs them, they expect states from when they were written, and phases 10 to 12 test the paused mod work.

## Layout

| Folder | Package | What it is |
| --- | --- | --- |
| `app/` | `mchyper_blood` | The program. `main.blood` only calls `mc_proto.run_cli_server`; the options are in `mc-proto/server.blood`. |
| `mc-proto/` | `mc_proto` | Network, play, commands, saving, plugins: most of the server. |
| `mc-world/` | `mc_world` | Chunks, palettes, light, `.mca` reading and writing, worlds of other releases, and the link to world generation. |
| `mc-tick/` | `mc_tick` | The mob and entity tables, their basic movement, and which player sees what. `tick_loop.blood` and `mesher.blood` serve its own checks, not the live server. |
| `bukkit-host/` | | Java for the server side of the Bukkit API, compiled and embedded in `mc-proto`. |
| `oracle/` | | Programs that ask Minecraft 1.21.1 for the `*_1211.blood` tables, and comparisons with the real server. |
| `upgrade/` | | Converting worlds of older releases. |
| `sign-in/` | | Login checks. |

New ground comes from [`blood-overworld`](../blood-overworld/README.md) and [`blood-worldgen`](../blood-worldgen/README.md), disk formats from [`blood-anvil`](../blood-anvil/README.md), and block and inventory rules shared with the client from [`blood-rules`](../blood-rules/README.md).

### Where to look in `mc-proto`

Most files start with a comment that says what they do. The main ones:

| Area | Files |
| --- | --- |
| Start, main loop, connections | `server`, `world_host`, `session`, `conn_state`, `login`, `sign_in`, `refract_transport`, `rcon` |
| Server folder | `drop_in`, `new_world`, `permissions`, `access_store`, `resource_packs` |
| Worlds of other releases | `world_upgrade`, `old_worlds`, `old_release`, `old_commands`, `newer_load` |
| Packets | `packets`, `common_packets`, `client_services`, `chunk_wire`, `chunk_batch`, `wire_slot` |
| Saving | `playerdata`, `entity_store`, `block_entities`, `kept_blocks`, `map_items`, `game_rules` |
| Blocks changing | `block_updates`, `signals`, `reactions`, `block_kinds`, `world_ticks` (waiting ticks, water, lava), `random_ticks`, `growth`, `pistons`, `falling`, `fire`, `explosions` |
| Players and blocks | `placement`, `placing`, `use`, `item_on_block`, `digging`, `harvest`, `block_shapes` |
| Items and windows | `menus`, `menu_transactions`, `window_clicks`, `recipe_book`, `crafting`, `item_data`, `item_extras`, `loot`, `anvil_enchant`, `brewing` |
| Players | `player_motion`, `environment`, `burning`, `freezing`, `hunger`, `effects`, `respawn`, `sleep`, `advancements`, `statistics` |
| Combat and projectiles | `melee`, `combat`, `mob_damage`, `blow_effects`, `bow`, `projectile_hit`, `projectile_tick`, `thrown_items`, `shield` |
| Mobs | `mob_goals`, `mob_targets`, `mob_brain`, `mob_motion`, `mob_walk`, `mob_birth`, `mob_leaves`, `natural_spawner`, `villagers`, `village_life`, `village_brain`, `raids`, `end_boss` |
| Commands | `commands`, `execute_command`, `entity_selector`, `data_command`, `command_functions`, `datapack_command`, `scoreboard`, `teams` |
| Plugins | `plugins`, `plugin_vm`, `plugin_bridge`, `plugin_events`, `plugin_menus` |

### Things to know before changing it

- `/// @derived net/minecraft/...` above a function names the vanilla method it follows. The server list reads these notes to tell what the sources claim, so add one to new behaviour and never to code that does not follow that method.
- Every random choice must come from the same generator as in vanilla, in the same order. Blocks and item drops roll `WorldHost.dice`, and mobs have their own. An extra or missing roll changes everything after it.
- Much code only knows the Overworld. `WorldHost.swap_dim` puts another dimension's blocks in its place, and the same call puts them back.
- The generated `*_1211.blood` tables cover 1.21.1's block states only. A newer release's or a mod's state has a higher number and reads as `FOREIGN_STATE` in them (`mc-world/vanilla_states.blood`).
- Region buckets must be locked in rising `RegionPos.canonical_key()` order. `mc-world/region_dpor_tests.blood` checks small cases of this for deadlocks and lost items.
- `LIGHT_CATCHES_UP` in `light_host.blood`, which is how long a new chunk is still sent with its first light, is a choice made here. Vanilla's delay depends on the machine.
- Chat is unsigned. The server reads signed commands and chat sessions but does not check the signatures.

## Known gaps

The complete list is on the [`server-list` branch](https://github.com/Noisemaker111/mc-hyper/tree/server-list), where `marks.tsv` gives the reason for each entry. These are the ones somebody running the server will notice first:

- Mobs only live in the Overworld.
- Exploring does not draw a map.
- Structure blocks cannot save entities.
- A loot table that asks for something not built logs `which is not built` and leaves that part out.
