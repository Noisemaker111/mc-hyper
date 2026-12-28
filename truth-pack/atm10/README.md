# ATM10's score

How much of what All the Mods 10's 468 mods register does Hyper MC do as stock NeoForge does. The list is read from stock NeoForge running the whole pack (`ask/Asker.java`): blocks, items, block entities, machines (blocks whose block entity ticks), mobs and other entities, dimensions, command lines, recipes and network messages. Nothing is on it, or off it, by hand.

```
bun truth-pack/atm10/record.ts   # recorder: ask stock NeoForge (12 GB), write recorded/
bun truth-pack/atm10/score.ts    # ask our server the same, and compare (16 GB and swap, an hour and more)
```

Both run on GitHub's machines (`.github/workflows/atm10.yml`); trunk's score is on the [`score-atm10` branch](https://github.com/Noisemaker111/mc-hyper/blob/score-atm10/README.md).

The same commands go to both servers over RCON (`questions.ts`): no window, no player, nothing recorded by hand. Stock is asked twice, standing elsewhere the second time, and an answer that differs between the two is not asked for. A thing matches when every other answer is the same. One stock only refused, and one nobody has asked about, does not count.

| Kind | What is asked so far |
|---|---|
| block | Placed by command: that it stands there, its block entity's data, what its loot gives |
| block-entity | Every block that has it matches |
| item | The stack it makes, with the data it carries by default |
| mob, entity | Summoned: the data the game shows of it |
| recipe | Crafting in a crafter and cooking in the furnaces: what comes out |
| dimension | A block set in it, and what stands at a column of heights |
| command | Lines that take no argument: what they answer |
| machine, network, recipes of mods' own kinds, commands with arguments | Nothing yet, so none counts |
