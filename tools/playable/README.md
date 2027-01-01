# Playable: a survival evening, step by step

This plays steps of an ordinary survival evening with two clients, Minecraft 1.21.1's own and [`blood-client`](../../blood-client/README.md), and compares them. Each step runs on two servers, ours (`ours`) and Mojang's (`stock`). It passes on a server only when both clients sent the same packets and then held the same state.

```sh
bun tools/playable/playable.ts [--json <file>] [--marks <file>]   # every step on both servers
bun tools/playable/step.ts <ours|stock> <step>                    # one step, with what differs
bun tools/playable/step.ts build                                  # only build what the steps share
```

`--marks` writes one line for each step and server, with the reason it failed. `playable.ts` exits 0 even when steps fail, so read its count or its files. `step.ts` exits 0 when nothing differs, 1 when something does, and 3 when Minecraft's own client could not do the step, which says nothing about ours.

## What you need

`bun`, `blood`, `curl`, `python3`, and a Java 21 or newer on `PATH`. `vanilla/setup.sh` unpacks a JDK for its own use when it finds none, but `step.ts` runs plain `java`. `blood-client` also needs `wgpu-native`, even here where nothing is shown ([how it is found](../../blood-client/README.md#build-and-run)). This harness does not install it.

The first run fetches Minecraft from Mojang into `~/.mmt/game/1.21.1` (`MC_GAME` moves it) and puts builds in `~/.cache/playable`. None of it belongs in Git.

## How it works

- `steps.tsv` lists the steps: a name, what the step is meant to cover, and the script that compares it. A step with no script has not been written and always fails.
- `steps.ts` says what each step really does: the console commands that set up the world, which key goes down on which tick, and how many ticks are watched.
- `step.ts` builds our client and our server from this checkout. For each client in turn it starts a fresh flat world, puts `wire.ts` between client and server to keep every packet, and gives the same keys tick by tick.
- `vanilla/Drive.java` is Minecraft's own client with no window. `vanilla/build.sh` compiles it against the real game, with small stand-ins for the graphics and sound libraries in `vanilla/stubs/`. Our client runs with `--puppet`.

Setting these for `step.ts` helps when a step fails: `STEP_SHOW=<file>` writes everything both sides sent and held, `STEP_WIRE=<prefix>` writes each side's raw packets, and `STEP_KEEP=1` keeps the run folders, with what the server and client printed.

## What a pass does not mean

- Pictures and sound are not compared. Held state is only what both clients print each tick: place, look, on the ground, health, food, hotbar slot and the open screen.
- The descriptions in `steps.tsv` are wider than the steps. `craft`, for example, opens and closes the inventory and crafts nothing yet. Read `steps.ts` before saying what a step proves.
- Packets that run on a clock (`keep_alive`, `pong`, `ping_request`) are left out. `chunk_batch_received` and a position repeated while standing still count only as sent or not sent.
- Our server is rebuilt only when `blood-server/`, `blood-rules/` or `workspace.blood` changes. After a change in another package it uses, such as `blood-overworld` or `blood-jvm`, delete `~/.cache/playable/server-*` first.
