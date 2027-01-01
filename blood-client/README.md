# blood-client

A Minecraft 1.21.1 (protocol 767) desktop client: it reads the game's own `client.jar` for models, textures, fonts and shaders, joins a server over TCP, and draws and plays the world. It is an active, unfinished rewrite, and nothing on this page is a claim that a feature matches the real game. What checks exist here is listed under [Checks](#checks).

The game logic, file parsing, sound mixing and shaders are Blood. Two C files sit under it, and it loads one prebuilt library at run time:

- `client/c/wgpu_shim.c` loads `wgpu-native` and wraps its buffers, pipelines and passes.
- `client/c/win32_window.c` opens the Windows window, reads the keyboard and mouse, and plays sound. On other systems its functions are empty.
- `wgpu-native` is a third-party graphics library that is not in this repository.

`blood-client` is a Blood workspace of its own, not a member of the one at the repository root. Run its commands from this folder.

## Build and run

You need:

- Blood, in the version `.github/workflows/checks.yml` installs.
- A 1.21.1 `client.jar` of your own. It is looked for in `--assets`, `MC_ASSETS_JAR`, `~/.mmt/game/1.21.1/client.jar`, then the Minecraft launcher's folder. The client stops with an error without one.
- `wgpu-native`, the version that matches the headers in `client/c/include/webgpu`. It is looked for in `WGPU_NATIVE_LIB`, then `~/.cache/wgpu-native/lib/libwgpu_native.so` and the working directory on Linux, or `wgpu_native.dll` on the library path and `%USERPROFILE%\.cache\wgpu-native-win\lib\` on Windows. `--puppet` and `--headless` need it too.
- For sound, Minecraft's assets folder: `MC_ASSETS_DIR`, `~/.mmt/client/assets` or the launcher's.

```sh
cd blood-client
blood pkg fetch
blood build voxel_client.main -o build/voxel_client

# A window (Windows only); with no --connect it opens the server list
./build/voxel_client --window --connect 127.0.0.1:25565 --assets <client.jar>

# No window: join, wait for 25 chunks, write one picture
./build/voxel_client --headless --connect 127.0.0.1:25565 --assets <client.jar> --chunks 25 --width 1280 --height 720 --out shot.png

# Start our own server on this machine and join it
./build/voxel_client --window --singleplayer "My World" --seed 42 --server-bin <mchyper-blood>
```

`--user <name>` sets the name used on an offline server. For an online one, pass `--accessToken` and `--uuid`, or set `MC_ACCESS_TOKEN` and `MC_PROFILE_ID`. The Microsoft sign-in screen works only with an application id in `MC_MSA_CLIENT_ID`. The other options are in `main` in `client/main.blood`; an option it does not know is ignored without a word.

Settings (`options.txt`), picked resource packs (`resourcepacks/`) and single-player worlds (`saves/`) are kept in `.hyper-mc` under `%APPDATA%` or the home folder.

`--singleplayer` runs the server binary as a child process. Without `--server-bin` it is looked for in `MCHYPER_SERVER_BIN`, then as `mchyper-blood` in `build/` here, in the repository root and in `blood-server/`. Build it from the root with `blood build mchyper_blood.main -o build/mchyper-blood`.

`--puppet` is how a test drives the client. It opens no window, reads one line of key names from stdin for each tick (`down:key.forward`, `click:key.attack`, `turn:10,0`), runs exactly that tick, and prints what the client then holds as a line starting with `@`. `client/puppet.blood` has the words it knows.

## Where things are

All in `client/`. Most files begin with a comment that says what they do, and `@derived` notes name the Minecraft class a piece of code follows.

| Area | Files |
| --- | --- |
| Start, options, main loop | `main.blood`, `puppet.blood`, `integrated_server.blood` |
| Network and login | `net_mc.blood`, `net_protocol_ext.blood`, `login.blood`, `login_cipher.blood`, `msa_auth.blood`, `registries.blood`, `server_status.blood` |
| Reading the jar | `atlas.blood`, `models.blood`, `block_variants.blood`, `item_models.blood`, `font.blood`, `resource_packs.blood` |
| World and drawing | `world.blood`, `mesher.blood`, `fluid_mesher.blood`, `light_engine.blood`, `frame_sky.blood`, `shaders.blood`, `terrain_shaders.blood`, `effect_chains.blood`, `gpu_ffi.blood` |
| Mobs and block entities | `entities.blood`, `entity_models.blood` and the other `*_models.blood` and `*_entities.blood`, `block_entity_renderers.blood` |
| Your own player | `own_player.blood`, `movement.blood`, `movement_blocks.blood`, `riding.blood`, `own_mount.blood`, `piston_push.blood`, `use_key.blood`, `combat.blood` |
| What the client guesses before the server answers | `place_prediction.blood`, `click_prediction.blood`, `pistons.blood`, `neighbour_shapes.blood` |
| Windows and screens | `containers.blood`, `play_screens.blood`, `hud.blood`, `ui_*.blood` |
| Sound and particles | `sound_engine.blood`, `vorbis.blood`, `ambience.blood`, `particles.blood`, `particle_*.blood` |

Two things to know when changing them:

- The game and any drawn check should share one path. `frame_sky.blood` and `hand.blood` are written so that both ask the same functions.
- Atlas positions are fixed numbers in `atlas.blood`. Each block tile's smaller copies lie 224 tile rows below it, and `mipmaps.blood` and `shaders.blood` must agree on that.

## Shared rules come from a pinned revision

Placement, block shapes, pistons and inventory clicks use the same package as the server, [`blood-rules`](../blood-rules/README.md). The client takes it from Git at the revision in `client/package.blood`, not from the folder beside it. A change to `blood-rules` does nothing here until that revision is moved and `blood pkg fetch` has updated `package.lock`.

## Checks

```sh
cd blood-client
blood pkg fetch && blood check && blood test
```

`.github/workflows/checks.yml` runs this when `blood-client` or `blood-rules` changes, but leaves out two tests that need a graphics driver ("the client starts and draws one frame" and the one about a resource pack's own effect). To run those, install `wgpu-native` and a Vulkan driver yourself. Many other tests return without checking anything when they find no `client.jar` or no built server, so a green run on a machine without them proves less than it seems.

[`tools/playable`](../tools/playable/README.md) plays steps of a survival evening with the real client and with this one against the same server, and compares what each sends and holds. It does not compare pictures.

## Generated tables

Some files are data read out of Minecraft's own classes and say so at the top, such as `movement_facts.blood`, `light_facts.blood`, `sound_tables.blood`, `block_facts_table.blood` and `entity_model_data.blood`. Do not edit them by hand. The generators they name (`tools/dump-*`, `tools/GenBlockFacts.java`, `tools/JavaBlockStateFacts.java`) are not in this repository, so for now these tables cannot be regenerated from here. The client was moved from [mc-client-hyper](https://github.com/Noisemaker111/mc-client-hyper), now archived, and they may still be there.

## Known gaps

- There is a window, keyboard and sound only on Windows.
- Keys are fixed in `client/c/win32_window.c`, whatever the Key Binds screen shows. Swapping hands is on `G`.
- A single-player world started from the menu always uses the seed 123456789. Only `--seed` on the command line changes it.
- Leaving a single-player world kills the server process instead of asking it to stop.
- Realms screens exist, but the client never signs in to Realms.
