# Shared block rules

`mc_rules` is the common, dependency-free Blood package for the server and the client. It takes protocol 767 state numbers and six neighbours in down, up, north, south, west, east order. The caller owns the world, the clock and network updates.

* `properties.blood` reads and changes one property using the original world generation tables. A missing property or invalid value leaves the state unchanged.
* `connected_1211` reads vanilla neighbours. `connected` also accepts the face facts supplied by mods. Both recompute walls, stairs, fences, gates, panes and bars. Pass a direction for one changed neighbour or omit it in `connected_1211` for all sides.
* `can_push` decides the push from height bounds, direction, and the state's push reaction, immovability and block entity bits. `landed` drains water on completion. `arrival_1211` applies the client's support check before drying. The server handles breakage and drops in its own world.
* `block_sounds` returns the five sound event IDs and their volume and pitch. `path_modes` returns land, water and air traversal flags. `blood-server/oracle/BlockMaterials.java` reads those registries, block items, speed and jump factors from the named game jar.
* The existing generators in `blood-server/oracle` write `shapes_1211.blood` and `support_1211.blood` here. Keep game jars outside the repository.

Run `blood test` in this package. Server integration is checked with the block updates, block words and placement questions. The client's piston questions check both the moving state and the state left behind.
