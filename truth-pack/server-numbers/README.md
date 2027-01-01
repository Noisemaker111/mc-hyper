# The server's numbers

What Minecraft 1.21.1's own server code answers, and how much of it MC Hyper answers the same. No game is played and nothing is recorded from play: a plain Java process makes vanilla's own level object, with nobody in it, and calls its methods on inputs made from its data. The same inputs go to our own functions, and every answer is compared.

```
bun truth-pack/server-numbers/score.ts                   # the score, by kind, and what your change made right or wrong
bun truth-pack/server-numbers/score.ts --family goal     # only matching recorded families (--only is an alias; add --diff [--limit N] for failing answers)
bun truth-pack/server-numbers/score.ts sugar_cane        # each wrong answer of whatever has that in its name, vanilla's beside ours
bun truth-pack/server-numbers/score.ts --json            # {product, matched, total, asked, families: {<kind>: {matched, total}}, features: [{id, pass}]}; with no score, {product, finished: false, error} and exit 1
bun truth-pack/server-numbers/whole-list.ts out          # what is published: totals, and every thing with why it is not proven
bun truth-pack/server-numbers/list.ts                    # everything the server has, by kind, and what our sources claim of it
bun truth-pack/server-numbers/list.ts block-randomTick   # one kind, with what is not claimed and the vanilla method that decides it
```

Checkouts share builds by source content. The scorer starts a separate compiled Blood comparer from `compare/` when
any family needs new answers. It checks every answer and counts exact rows by question. Only differing rows need the
normalization rules and diagnostics below. The answering program never receives the reference answers. A missing or
truncated answer file still gets the missing answers wrong and is never cached. Changes to the comparer invalidate
the verdicts. A first build can take over a minute, mostly in the compiler. It needs `bun`, `blood` and `git`, and no Java. Mojang's 1.21.1 jar, whose loot tables our server reads, is fetched once and checked by hash.

## The most there is

The total is the list, not what has been asked: `recorded/list.tsv.gz` holds the blocks, items, entities, goals, attributes, enchantments, effects, recipes, loot tables, commands, game rules, packets, spawns and brews of 1.21.1 and the methods each block, item, entity and effect has of its own. So are its world generation (biomes and what strews them, features, carvers, structures and their 1,180 pieces, noise), villagers' and the wandering trader's offers, raids, advancements with every step towards one, statistics and scoreboards. `ask/AskList.java` writes it from the server's registries, data and classes, so nothing is on it, or off it, by hand. A thing is right when every answer asked of it is. One nobody has asked about counts as not right.


This is the server's main score. After every merge `warm.yml` publishes it on the [`server-list` branch](https://github.com/Noisemaker111/mc-hyper/tree/server-list): `score.json` has `matched` (proven: vanilla was asked and every answer of ours equals it), `present` (proven, or our sources claim it) and `total`; `marks.tsv` has every thing as `proven`, `differs`, `there` or `missing`, with the reason. The recorded score of `../server` is an alarm that a merge broke something and never says how much there is.

`list.ts` says what our sources claim, by the `@derived` notes over our functions: somebody wrote it, which is not that it is right.

## How it asks

| Family | What is asked | Of |
|---|---|---|
| `random-ticks` | Which blocks stand otherwise after one random tick | Every block that takes them, a dozen of its states, on each ground it can stand on, dry and wet, open and covered, dark and lit, alone and among its own, hanging, under water |
| `block-updates` | Whether a block can stay, what shape it takes, and what it does when it hears of a neighbour, has just been put there, or has its tick come: the blocks that change and the ticks then waited for | Every block with such a method, up to 6 states, on up to 3 supports and in the open air, with 7 different blocks on each of its 6 sides |
| `shape-returns` | The state returned before the world applies it, pending ticks and whether support suffices | Each survival and shape override, with stone or air on all sides and each neighbour direction |
| `special-placing` | The result of placing on water, placing as a creative player at permission levels one and two, and calling placement methods directly | Every water and game master block item against all six faces, plus every placement override without a corresponding block item on two floors under four ceilings |
| `block-words` | How a block lies when it is turned or mirrored, the signal it gives to each side, weak and strong, and what a comparator reads off it | Every block with such a method, up to 96 states; containers also with 1 to all of their slots filled with things that stack to 64, 16 and 1 |
| `placing` | What a click with a thing in hand does: the blocks that change, the ticks then waited for, and what is left in the hand | Every block item and every item that does something to a block, on each face of a plain block and of the blocks it treats apart, from different sides, heights and angles, sneaking and not, into air, water, plants and more of its own kind. Clicks that make something other than an item, a boat or a mob, are left out |
| `loot` | What a loot table gives, what each stack carries included | Every table that gives a stack. For the 41 tables with no pools, `AskCommands` with `-Dpart=empty` replaces one and two occupied slots and observes the chest, reply and random sequence. A block's in each of its states and with ten tools, blown up, and broken by nobody; a mob's killed by a player with and without looting, by an arrow, a mob, a frog or lightning, burning, and in each size; a chest's and a gift's with four kinds of luck. Each from set seeds, and twice from the table's own random sequence |
| `recipes` | What a crafting grid makes and what stays in it, what a furnace, blast furnace, smoker and campfire cook and how long, what a stonecutter offers and in what order, what a smithing table makes | Every recipe but the 14 worked by code (dyes, fireworks, maps, books) and the bundle's, which is an experiment: with each thing an ingredient may be, up to 12, in each place of the grid and mirrored, and with one thing gone, one too many and one wrong. Not the experience cooking gives |
| `facts` | What a brewing stand makes; what a mob's attributes are to begin with | Every potion and ingredient that mix, in the three bottles, a tipped arrow and an empty bottle; every attribute of every mob. A `~` in a question's name is a space |
| `mobs` | What each method the server calls on a mob, a shot, a boat or anything else that moves does: to itself (all it is saved as, what clients are told of it, where it is and how fast), to who else is there, to the blocks, what comes of it (drops, young, shots), and what a player close by hears and is told | Every kind of entity: hurt by 25 kinds of harm, bare, armoured, resisting and absorbing; killed; fallen from 5 heights; hit by lightning; handed 44 things; fed; bred; spawned in four ways and dressed by difficulty; saved and read again; ticked once and twenty times on the ground, in water, in lava, falling and in the dark, burning, young and under effects; each shot that meets a mob, a player and a block |
| `items` | What an item is (its stack, wear, rarity, food, tool speeds, burning time and all else it comes with) and what each method of its own does: used in the air, eaten or drunk, let go of, swung, laid on another stack, carried, made, thrown by a dispenser, burnt | Every item, held by a player in the open; those that act on a creature also on those they act on |
| `powers` | What an effect or an enchantment is, and what it does: each beat of an effect, its start and end, what it does to one who is hurt or dies; what an enchantment changes in harm, armour, wear, reach, drops, experience and speed, and what it does to who is hit and who hits | Every effect at several strengths and every enchantment at each of its levels, on the things that take it |
| `spawns` | Whom the dice pick to come in a biome and how many at once, and on which spots it may stand up | Every entry of every biome's lists: 200 picks, then 64 spots (22 grounds in the open and in the dark, pools, lava, plants) by day and by night, high over the sea, just under it and deep below, 35 seeds each |
| `trades` | What a villager or the wandering trader offers, and how word of a player grows, fades and is passed on | Every entry of every trade at every level, up to 12 seeds and by land where it matters; every kind of gossip |
| `goals`, `brains` | What a mob does with one goal, or one behaviour of its brain, and nothing else in its head: in which of 40 ticks it was at it, and all that came of it, as for `mobs` | Every goal and behaviour of every mob, once where nothing comes of it and in up to four situations that wake it, out of about 75: somebody near, holding food, hurting it or hunted by it, its owner far off or sleeping, its own kind in love or grown, night, rain, fire, a raid, things lying about; in a yard with beds, crops, eggs, a hive, water and lava, in a pool, and by what frightens piglins. About 100 of them no situation tried has woken: `ask.sh Goals` names them |
| `progress` | What an advancement is, what each of its steps and the last of them give, and which steps a thing that happened was; what each act counts as in the statistics | Every advancement and step; every trigger with every item, recipe, creature, biome, structure and block there is, and what nothing comes of a dozen times; about 90 acts. 16 steps nothing asked here ever was. Our side is told which biome or structure the place is in, rather than reading it off the world |
| `society` | Raids, villagers' trades of life (levels, gossip, golems), scoreboards, teams | Every method of theirs the server calls. |
| `holders` | What a block that holds things keeps, and what each does in a tick | Every kind of block entity. Bells and moving pistons cannot be ticked alone and are left out |
| `level` | What the level does each tick of its own (weather, time, chunks, phantoms, block events), and what each game rule changes | Every tick of its own, every rule at each side of its value; three rules have no act here (`doImmediateRespawn`, `reducedDebugInfo`, `spawnChunkRadius`), and an act that comes out the same at every value is left out |
| `properties` | What a block is: its hardness, blast resistance, sounds, burning, light, shape and all else that does not hang on what is about it | Every block, and up to six of its states |
| `menus` | What is in every slot and in the hand after a click or a drag | Every kind of window with each of the seven ways of clicking, twice, in a survival and a creative hand |
| `worldgen-layout`, `worldgen-noises` | Which biome each climate is, a wide map of the biomes of two worlds, what each biome is strewn with; the world's noises at twelve places | Every biome, dimension, preset, noise and density function |
| `worldgen-features`, `worldgen-places` | What a feature builds, and where a placed one's rules put it | Every configured feature on about 40 grounds till a dozen came of it, looked for from the bottom of the world up; every placed one on three grounds in a biome that has it. Of a bee nest only the height is told: the side it hangs on is shuffled by dice no world has a say in. `seagrass_simple` cannot be asked: it wants a chunk that is still being made |
| `worldgen-structures-*` | Where sets of structures begin, how each structure is laid out, every template block for block, what a pool offers in what order, what weathering makes of blocks | Every set, structure, pool, list of steps and all 1,180 templates, those with several sets of materials in each, turned and mirrored |
| `worldgen-terrain-*` | A chunk's biomes, its bare ground and its surface, block for block, and what a carver digs | Every kind of terrain and carver, three chunks of two worlds. Caves and floating islands are not answered by our side yet |

A scene (`S` in an `.asked` file) is blocks laid in open air 260 blocks over a flat world; the questions (`Q`) after it are about its middle block. Where vanilla rolls a die both sides' dice are set to the same seed, and ours has to draw the same rolls in the same order: `java.util.Random` as vanilla has it, not dice of our own. A rare outcome is looked for, up to 600 seeds, so that growth and decay are among the answers and not only "nothing happened". The recorder names every thing for which nothing ever came, because an answer nobody can get wrong proves nothing: the scorer does not count those, whatever we answer.

Where seeds are told as `0-199`, the nth is `mixStafford13(n + 1)` cut to its lowest 48 bits, as `Scene.seed` makes them.

Where an answer is words `name=value`, only what is otherwise than before is said, `nothing` if nothing is. Vanilla is asked three times: `name=?` came out otherwise each time, by dice no seed reaches, and is not compared. Before the act the creature's dice, the level's, those of its brain's choices, those all sensors share, Java's own `Math.random` and every loot table's sequence (as `/random reset` with that salt, neither world seed nor name in it) are set to the question's `seed`. Our program answers `?` to what our server has no function for: never right, not even where vanilla does nothing.

What takes longer than one sitting is asked in shares, `-Dpart=<n>/<of>` (and `-Donly=<job>` for `AskWorldgen`), each a file of its own. A family is recorded once two separate runs of its recorder say the same.

Not in it yet: what a broken block keeps of what was in it, what a treasure map leads to (vanilla's flat test level has no structures, so its maps stay blank), what is heard and seen, and every kind the score's table does not name.

## For builders

`ask/`, `answer/`, `recorded/` and the scripts belong to the recorder: a change to them is a pull request of its own with no product code in it. A family answers in a file of its own in `answer/families/`: `<name>.blood` there, with `Asking.route_<name>` in it (true for a question it answered), is picked up by itself, and `answer/answer.blood` need not change. The answering program calls our real functions by name, so one that is renamed or takes other arguments has to be told to the recorder.

## For the recorder

`ask.sh` fetches Mojang's 1.21.1 server and its mappings (each checked by hash, kept in `~/.mmt/game/1.21.1-server`, never in Git), gives the classes their real names and runs `ask/Ask*.java` against them. `ask.sh List` runs one. `ask/Vanilla.java` makes the level, out of the server's own test server without starting it; `ask/Scene.java` lays scenes out and writes them down. Only names and numbers are kept.
