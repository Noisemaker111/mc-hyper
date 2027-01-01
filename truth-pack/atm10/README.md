# ATM10's score

**Paused.** Work on modpacks is on hold. Nothing here says that ATM10 works on this server, and what was published last can be older than today's code.

How much of what All the Mods 10's 468 mods register does Hyper MC do as stock NeoForge does. The list is read from stock NeoForge running the whole pack (`ask/Asker.java`): blocks, items, block entities, machines (blocks whose block entity ticks), mobs and other entities, dimensions, command lines, recipes and network messages. Nothing is on it, or off it, by hand.

```
bun truth-pack/atm10/record.ts [family,...]   # recorder: ask stock NeoForge (12 GB), write recorded/; named families only, in parts
bun truth-pack/atm10/score.ts    # ask our server the same, and compare (16 GB and swap, an hour and more)
bun truth-pack/atm10/score.ts --join <folder>   # judge the answers of parts asked with --only
bun truth-pack/atm10/record.ts --mods Mekanism-,appliedenergistics2   # a few jars, on this machine: stock's answers into .runs/
bun truth-pack/atm10/score.ts --mods create-1 --only recipes   # either of the two: chosen families only
bun truth-pack/atm10/score.ts --mods Mekanism-,appliedenergistics2    # and ours beside them: the builder's quick check
```

Both run on GitHub's machines when `.github/workflows/atm10.yml` is started by hand; the last published score is on the [`atm10-list` branch](https://github.com/Noisemaker111/mc-hyper/blob/atm10-list/README.md).

The same commands go to both servers over RCON (`questions.ts`): no window, no player, nothing recorded by hand. Stock is asked twice, standing elsewhere the second time, and an answer that differs between the two is not asked for; of saved data, only the fields that differ are not. A thing matches when every other answer is the same. One stock only refused, and one nobody has asked about, does not count.

A recipe no block of the game takes (every mod's own type, stonecutting, smithing, a grid that cannot be laid) is asked with `/mhask recipe <id>` (`ask/Asker.java`, beside the mods on both servers): what the mods' own code holds, assembles and writes of it. It says nothing of the machine that uses it.

Recipes a mod makes as the server starts and numbers (`..._0`, `..._1`) are compared as a set: stock gives the numbers to different recipes from one boot to the next.

An item or block counts as proven only when both halves are stock's. The first is what commands say: an item dropped in the world and read back; a block placed, read and broken, with what it drops. The second is everything a server uses of it (`/mhask facts`, recorded in `recorded/facts.tsv.gz`): of an item its stack size, durability, enchantability, burn time, crafting remainder, use animation, tags and every default component (food, tool rules, attributes and the rest); of a block, over all its states, its shapes, collision, hardness, light, shade, tool need, push reaction, sounds, map colour, fire numbers, and its resistance, friction, speed and jump factors, tags and loot table. These are what the mods' own objects and the loaded pack data say inside each server. Neither half says what using the thing does.

A machine (a block that ticks) is filled with power, water, lava and common items through the ports every mod shares (`/mhask feed`), run exactly 60 ticks (`/tick step`), and read back (`/mhask holds`, `data get block`).

A command that takes arguments is typed with the first thing the command itself suggests for each, else the first example of its kind (`/mhask try`).

A network message is asked by joining as a NeoForge client does (`network.ts`): how the server offers it, and whether eight empty bytes of one a client may send leave the player on the server. That reaches the mod's reader, not what its handler does with a good message.

The score is `score.json`: `matched` (proven: every answer of ours is stock's), `present` (matched, or our server showed the thing), `total`, `differs` and `unasked`, in all and by kind; `marks.tsv.gz` has every thing.

Starting the whole pack takes a long time, so the answers are kept with `--keep`: the workflow holds them while the server's and the score's sources are unchanged, and a run then asks only what is missing.
