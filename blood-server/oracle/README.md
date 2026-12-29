# Mob AI registration data

The server uses Blood for its tick loop. These Java programs inspect the mobs constructed by the named 1.21.1 server when refreshing the registration data. They share the read-only setup classes used by the headless oracle.

Run from the repository root with a JDK 21 or newer and the named server supplied by MMT.

```sh
game="$HOME/.mmt/game/1.21.1-server"
work=$(mktemp -d /var/tmp/mob-registrations.XXXXXXXX)
classes="$work:$game/server-named.jar:$game/libs/*"
out="$PWD/blood-server/mc-proto"
javac -proc:none -d "$work" -cp "$classes" truth-pack/server-numbers/ask/*.java blood-server/oracle/{Goals,Brains}.java
(
  cd "$work" || exit 1
  java -Djava.io.tmpdir="$work" -cp "$classes" Goals "$out/goals_1211.blood"
  java -Djava.io.tmpdir="$work" -cp "$classes" Brains "$out/brains_1211.blood"
)
(cd blood-server/mc-proto && blood test -k registered)
bun truth-pack/server-numbers/score.ts --json
```

`Goals` reads each mob’s goal and target selectors, navigation costs and head limits. `Brains` reads the registered memory modules, activity requirements, schedule and weighted behavior trees. Each tree is stored in preorder with a child count, action, weight, duration range, memory conditions and constructor arguments. A memory condition can require a present value (`+`), an absent value (`-`) or a registered slot (`=`). The normalized description and occurrence number distinguish multiple instances at the same priority.

Implement behavior execution in `mc-proto`. The live tick and the single-behavior interface share the same scheduler, movement controls and memory operations. The isolated interface selects an installed registration and leaves the other behaviors out of that mob's tick.
