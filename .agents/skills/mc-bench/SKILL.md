---
name: mc-bench
description: Picks the right check for a change to the Blood server or client, from one unit test to comparison with the real game. Also says what timing tools exist and why not to report speed yet.
---

# Checking MC Hyper

Use this to decide how to check a change. Run everything from the repository root, except the client's own tests.

**No speed figures yet.** The owner wants no speed, frame-rate or memory claims until the rewrite is finished. Do not benchmark to support a change, and do not put a figure in a doc, a commit or a pull request.

## Pick the smallest check that can fail

1. **Does it compile?** `blood check`. Run it first: `blood test` can hang without a word on code that does not compile.
2. **The tests:** `blood test`, with no package named: Blood proves everything again for a set of packages it has not been asked about before. `-k <text>` runs some of them. For memory, FFI or unsafe changes add `BLOOD_RT_SCRUB=1 blood test --release`.
3. **The client:** `cd blood-client && blood pkg fetch && blood check && blood test`. It is a workspace of its own.
4. **Bun tools:** `bun run check`.
5. **Server behaviour against Minecraft's own code:** `bun run compare:server` after each edit: what it made right or wrong, by its cause. `bun run compare:server <name>` for one thing shows our answer beside the game's. The client has the same, `bun run compare:client`, and `--family <family>` for a part of it.
6. **Server behaviour against recorded play:** `bun truth-pack/server/score.ts --family <round or family>`; with no arguments, everything.
7. **Client against the real client:** `bun tools/playable/step.ts <ours|stock> <step>`, or `bun tools/playable/playable.ts` for every step. Read [what a pass does not mean](../../../tools/playable/README.md#what-a-pass-does-not-mean).
8. **Does a server answer at all?** `bun tools/client-probe.ts --host 127.0.0.1 --port 25565 --mode play --protocol 767 --test-move`. This is a packet player. It proves the connection, not that the game is playable.

## Rules

- `truth-pack/**` and `blood-server/mc-proto/replay.blood` are locked. Never change a recording, an expected answer or a scorer in the same pull request as product code, and never to make a change pass.
- Do not start Mojang's server to see what it does when a recording already says so. Recording is the recorder's job.
- Say exactly what was run and what it showed. A packet player's run, a made-up world or a test that skipped itself for want of a file is not proof that the game plays right.
- Published scores are on the branches [`server-list`](https://github.com/Noisemaker111/mc-hyper/tree/server-list) and [`score`](https://github.com/Noisemaker111/mc-hyper/tree/score). Link them; do not copy a number.
- Pin a new game jar, JDK, loader or pack with `bun tools/pin.ts`, so that its checksum lands in `tools/manifest.toml`.

## Timing tools

`tools/bench.ts`, `tools/chunks.ts` and the recipes in `tools/jobs.ts` (`bun tools/job.ts --list`) time real Java servers and the Java drop-in. That work is paused. Their old output in `results/` says nothing about the Blood server or client.
