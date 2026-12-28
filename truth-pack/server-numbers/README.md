# The server's numbers

What Minecraft 1.21.1's own server code answers, and how much of it MC Hyper answers the same. No game is played and nothing is recorded from play: a plain Java process makes vanilla's own level object, with nobody in it, and calls its methods.

```
bun truth-pack/server-numbers/list.ts                    # everything the server has, by kind, and what our sources claim of it
bun truth-pack/server-numbers/list.ts block-randomTick   # one kind, with what is not here and the vanilla method that decides it
```

`recorded/list.tsv.gz` is the list: 21,903 blocks, items, entities, goals, attributes, enchantments, effects, recipes, loot tables, commands, game rules, packets, spawns, brews and the methods each block, item, entity and effect has of its own. `ask/AskList.java` writes it from the server's registries, data and classes, so nothing is on it, or off it, by hand. A claim is the `@derived` note over one of our functions, a packet number or a rule's name: it says somebody wrote it, not that it is right.

## For the recorder

`ask.sh` fetches Mojang's 1.21.1 server and its mappings (each checked by hash, kept in `~/.mmt/game/1.21.1-server`, never in Git), gives the classes their real names and runs `ask/Ask*.java` against them. `ask.sh List` runs one. It takes about half a minute and needs no Java but the one it fetches.
