# Playable: a survival evening, step by step

This plays steps of an ordinary survival evening with two clients, Minecraft 1.21.1's own and [`blood-client`](../../blood-client/README.md), and compares them. Each step runs on two servers, ours (`ours`) and Mojang's (`stock`). It passes on a server only when both clients sent the same packets and then held the same state, and when the thing the step is about happened at all (`reach` in `steps.ts`).

```sh
bun tools/playable/playable.ts [--json <file>] [--marks <file>]   # every step on both servers
bun tools/playable/step.ts <ours|stock> <step>                    # one step, with what differs
bun tools/playable/step.ts build                                  # only build what the steps share
```

`--marks` writes one line for each step and server, with the reason it failed. `playable.ts` exits 0 even when steps fail, so read its count or its files. `step.ts` exits 0 when nothing differs, 1 when something does, 3 when Minecraft's own client could not do the step, and 4 when it did not get to what the step is about. The last two say nothing about our client, and none of them counts as a pass but 0.

## What you need

`bun`, `blood`, `curl`, `python3`, and a Java 21 or newer on `PATH`. `vanilla/setup.sh` unpacks a JDK for its own use when it finds none, but `step.ts` runs plain `java`. Our client opens a graphics device even here, where nothing is shown, so on Linux run `gpu-setup.sh` once: it installs Vulkan in software and `wgpu-native`. Without them `step.ts build` stops and says so.

The first run fetches Minecraft from Mojang into `~/.mmt/game/1.21.1` (`MC_GAME` moves it) and puts builds in `~/.cache/playable`. None of it belongs in Git.

## How it works

- `steps.tsv` lists the steps: a name, what the step is meant to cover, and the script that compares it. A step with no script has not been written and always fails.
- `steps.ts` says what each step really does: the console commands that set up the world, which key goes down on which tick, and how many ticks are watched.
- `play.ts` builds our client and our server from this checkout. For each client in turn it starts a fresh flat world, puts `wire.ts` between client and server to keep every packet, and gives the same keys tick by tick.
- What Minecraft's own client did is kept in `~/.cache/playable/recorded` and used again until something it rests on changes: the step's inputs, `play.ts`, the driver, the game's files, or the server it played on. After an edit to our client only our client plays again, which takes 15 to 30 seconds a step. `STEP_FRESH=1` plays both.
- `step.ts` turns both runs into lines and compares them.
- `vanilla/Drive.java` is Minecraft's own client with no window. `vanilla/build.sh` compiles it against the real game, with small stand-ins for the graphics and sound libraries in `vanilla/stubs/`. Our client runs with `--puppet`.

Setting these for `step.ts` helps when a step fails: `STEP_SHOW=<file>` writes everything both sides sent and held, `STEP_WIRE=<prefix>` writes each side's raw packets, and `STEP_KEEP=1` keeps the run folders, with what the server and client printed.

## What a pass does not mean

- Pictures and sound are not compared. Held state is what both clients print each tick: place, look, on the ground, health, food, level, hotbar slot, every stack in the inventory and under the mouse, effects, the open screen, what is ridden, gliding, the fishing line, the map in hand, the last line of chat, and the title.
- A step plays one short case, not everything its name covers. `steps.ts` is the list of what is done. Not done, for one: swimming and climbing in `move`, a crossbow in `shoot`, a thrown potion in `potions`, fighting the dragon in `end` (a command kills it), and pressing anything in the music, accessibility and language screens beyond one volume bar in `options`.
- The server's dice and timing are not held against either client: `loose`, `settles` and `fleeting` in `steps.ts` say where. Each step is played up to three times by Minecraft's own client, and ours has to match one of those runs whole.
- Packets that run on a clock (`keep_alive`, `pong`, `ping_request`) are left out. `chunk_batch_received` counts only as sent or not sent, and a position repeated while standing still only as never being left out for more than a second.
- Our server is rebuilt only when `blood-server/`, `blood-rules/` or `workspace.blood` changes. After a change in another package it uses, such as `blood-overworld` or `blood-jvm`, delete `~/.cache/playable/server-*` first.
