# blood-rules

The package `mc_rules` holds the block and inventory rules of Minecraft 1.21.1 that the server and the client both need, so that what the client guesses and what the server decides come from the same code. It is Blood and depends on nothing. `blood-server`, `blood-worldgen` and `blood-client` use it. The client takes it from Git at the revision in `blood-client/client/package.blood`, so a change here reaches the client only when that revision is moved.

Rules take protocol 767 state, item and menu numbers. Directions are numbered down, up, north, south, west, east. The caller owns the world, the clock and what is sent over the network.

## The world behind a rule

A rule reads the world through the `BlockAccess` trait in `access.blood`. The server implements it over the live dimension, with facts about modded blocks. The client fills a `WorldHost`, a small local copy. That copy ignores requests to schedule a tick, because only the server runs those. What the client knows of a jukebox, comparator or the like goes into `WorldHost.signals`.

## Blocks

- `properties.blood` and `cells.blood` read and change one property of a state. A property the block does not have, or a value it cannot take, leaves the state as it was.
- `connections.blood`: how walls, stairs, fences, gates, panes and bars join. `connected_1211` reads vanilla neighbours; `connected` also takes facts about modded ones. Give a direction when one neighbour changed.
- `placing.blood`: `lands_at` chooses the cell and `put_down` the state. `prediction.blood` wraps them for the client as `predict_placing`.
- `support.blood`, `support_reach.blood` and `adjacent.blood`: whether a block can stay (`supported_at`), what is left when it cannot (`fallen_state`), and its shape after a neighbour changed (`updated_shape`).
- `hand.blood`: what a click does at once to doors, gates, buttons and the like (`hand_change`). Sound and later ticks are the server's.
- `pistons.blood`: what can be pushed (`can_push`), and what a block is when it arrives. `arrival_1211` is the client's version: a block that lost its support stays as it is until the server says what broke.
- `power.blood` (redstone signals), `boxes.blood` (collision and outline boxes), `materials.blood` (sounds, path types, the item of a block) and `paths.blood` (`find_path`, the game's search for a walking route).

## Inventory

`transact` in `menu.blood` applies one click: pick up, shift-click, hotbar swap, clone, throw, drag or double-click. Both callers pass the slots in the order the network has them, and keep the state of a drag between clicks. `transact` returns the stack that was thrown; the caller drops it once, after it has accepted the slots.

- A stack's components stay with the caller, which implements `MenuStack`.
- In a lectern's window the nine hotbar slots come straight after the book.
- In a crafter's window the preview comes after the hotbar.
- `MenuLayout.inputs` lets a server whose data pack adds recipes say which input slots take an item.
- Trades, crafted results and plugins that cancel a click are the server's.

## Generated tables

Files ending in `_1211.blood`, and `paths_cases.blood`, are written by programs in [`blood-server/oracle`](../blood-server/oracle/README.md), which read Minecraft's own classes. Each file names its generator at the top. Change that and run it again rather than editing the file. Keep game jars outside the repository.

## Tests

`blood test mc_rules` from the repository root. The path test compares `find_path` with routes the game's own navigation found. A change here also affects the server and its generated world, so run the scorers in the [truth pack](../truth-pack/README.md) for what you touched, and the client's own tests once its revision is moved.
