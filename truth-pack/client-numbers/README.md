# The client, asked thing by thing

Everything Mojang's 1.21.1 client does, read from its own jar, and for each thing whether ours does the same. Mojang's own code was asked and its answers recorded. Ours is compiled with a small program that asks its functions the same questions, and the answers are compared. No game runs.

```
bun truth-pack/client-numbers/score.ts                      # the whole list, by kind
bun truth-pack/client-numbers/score.ts --kind "fog rule"    # what of one kind is not proven, and why
bun truth-pack/client-numbers/score.ts --family sky,clouds  # a few families of questions, each difference by its cause
bun truth-pack/client-numbers/score.ts --out <folder>       # also writes score.json, marks.tsv and checks.txt.gz
bun truth-pack/client-numbers/score.ts --against <folder>   # what was won and lost since; ends with 1 when something was lost
```

It needs `bun` and `blood`. The first run fetches `client.jar` from Mojang, checked by its hash; it is never in Git.

The newest score is on the [`client-list` branch](https://github.com/Noisemaker111/mc-hyper/blob/client-list/score.json), written by `lists.yml` and never by hand. `checks.yml` scores every branch that changes the client, and fails when something trunk has right is lost.

## What counts

| State | Meaning |
|---|---|
| `proven` | The real game was asked, it did something, every answer of ours equals it, and the client uses the code that answered |
| `differs` | Some answer of ours is another |
| `silent` | Every answer is right, but the real game does nothing in any case asked, so a client without the feature passes too |
| `unused` | Every answer is right, but the code is never run by the client, or the value is kept and never read |
| `unasked` | The real game was not asked, or not in a way that could tell |

Only `proven` counts. `live.ts` finds `unused` from the sources. `list/not-proven.tsv` names entries whose checks pass but cannot tell, each with its reason; it can only take a proof away.

## Rules

- An expected answer comes from Mojang's code when it runs, through `ask/`. Never type one in, on either side, and never change a recording to make the client pass.
- `answer/` hands questions to the client's own functions. What it works out itself proves nothing. The few functions it may call that the running client does not are in `BRIDGES` in `live.ts`, each with its reason.
- Scorer changes go in a pull request without client code.
- `answer/` calls the client's functions by name, so a client change that renames one, or gives it another argument, no longer builds here. Give a new argument a default (`hand: i32 = 0`), or keep the old name until the scorer has followed in its own pull request.

## Asking the real game again

`bash truth-pack/client-numbers/ask.sh` asks every family, `ask.sh Blocks` one. It needs Java 21 or newer, and fetches Java 25 for the player's movement. `bash truth-pack/client-numbers/list/ask.sh` rebuilds the list from the jar. Most recordings come out byte for byte the same each time. `entities.how`, `handles.asked`, `level-events.said`, `particles.said`, `sends` and `sign_in` hold random ids, keys or luck and do not.

## What it cannot say

It compares answers of parts. Whether they work together while someone plays is asked by [`tools/playable`](../../tools/playable).

- **Whole frames:** nothing compares a finished picture. Screens are compared by what each thing on them colours, and up to 2% of a thing's pixels may be wrong.
- **Colours of models:** sixteen points on each face, within 6 of 255 on average and at most two points far off. The shimmer of enchanted things is found by its place, not its colour.
- **Particles:** how many appear may be a quarter off, since the game rolls dice.
- **Pictures of items in the hotbar and in chests on screen:** not compared there. Each item's own picture in a slot is.
- **Blocks drawn by their own renderer:** extra faces of ours in the block mesh are not counted against us.
- **Not on the list:** Realms, and the data packs only a server reads.
