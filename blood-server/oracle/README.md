# Mob AI and entity lifecycle data

The server uses Blood for its tick loop. These Java programs inspect the mobs constructed by the named 1.21.1 server when refreshing the registration data. They share the read-only setup classes used by the headless oracle.

Run from the repository root with a JDK 21 or newer and the named server supplied by MMT.

```sh
game="$HOME/.mmt/game/1.21.1-server"
work=$(mktemp -d /var/tmp/mob-registrations.XXXXXXXX)
classes="$work:$game/server-named.jar:$game/libs/*"
out="$PWD/blood-server/mc-proto"
javac -proc:none -d "$work" -cp "$classes" truth-pack/server-numbers/ask/*.java blood-server/oracle/{Goals,Brains,Mobs,EntityLifecycle}.java
(
  cd "$work" || exit 1
  java -Djava.io.tmpdir="$work" -cp "$classes" Goals "$out/goals_1211.blood"
  java -Djava.io.tmpdir="$work" -cp "$classes" Brains "$out/brains_1211.blood"
  java -Djava.io.tmpdir="$work" --add-opens java.base/java.lang=ALL-UNNAMED -cp "$classes" EntityLifecycle "$out/entity_lifecycle_1211.blood"
)
blood test mc_proto -k registered -k "single entity tick" -k "raider " -k "player progress " -k shield
bun truth-pack/server-numbers/score.ts --json
```

`Goals` reads each mob’s goal and target selectors, ground and water navigation capabilities/costs, and head limits. Goal parameters include patrol and follower speeds, distances to owners and village homes, the hold-ground radius, ranged attack intervals and the stroll settings inherited by subclasses. `Brains` reads the registered memory modules, activity requirements, schedule and weighted behavior trees. Each tree is stored in preorder with a child count, action, weight, duration range, memory conditions and constructor arguments (including `RandomLookAround` intervals and angle limits). A memory condition can require a present value (`+`), an absent value (`-`) or a registered slot (`=`). The normalized description and occurrence number distinguish multiple instances at the same priority. `Spawns` writes `spawns_1211.blood`, including biome tags such as `snow_golem_melts`.

`EntityLifecycle` walks the entity registry to find the ageable mobs and each projectile’s flight class and gravity. Accelerating projectiles also supply their burning policy and inertia in air and water. The generated lookup returns no profile for an unregistered projectile. Blood implements the motion and collisions, including lifeless entity ticks (boats, minecarts, items, orbs, crystals) and amphibious/flying navigation and `SmoothSwimmingMoveControl` speed factors.

Implement behavior execution in `mc-proto`. The live tick and the single-behavior interface share the same scheduler, movement controls and memory operations. `step_brain_sensors` runs perception before behavior selection. Calling `step_brain` after it reuses that sample and advances the clock once. The isolated interface selects an installed registration and leaves the other behaviors out of that mob's tick.

Village activities share the generated priority, memory preconditions, schedule and durations. `village_sites.blood` searches loaded section palettes for homes, meeting points and workstations, then checks claims and navigation. `village_brain.blood` acts on those memories. The player progress tests exercise contested claims, gifts, pickup credit and raid victory in the server tick code.
