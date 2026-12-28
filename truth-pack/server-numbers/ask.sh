#!/usr/bin/env bash
# Asks vanilla 1.21.1's own server code everything the scorer compares, and records its answers. Recorder only; no game runs.
#   bash truth-pack/server-numbers/ask.sh            # every family
#   bash truth-pack/server-numbers/ask.sh List       # one: the name of its Ask*.java
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
bash "$here/setup.sh"
game=${MC_SERVER_GAME:-$HOME/.mmt/game/1.21.1-server}
[ -x "$game/jdk/bin/javac" ] && PATH="$game/jdk/bin:$PATH"
classes=$(mktemp -d /var/tmp/ask.XXXXXX); trap 'rm -rf "$classes"' EXIT
javac -nowarn -Xlint:none -proc:none -d "$classes" -cp "$game/server-named.jar:$game/libs/*" "$here"/ask/*.java
out=$here/recorded; mkdir -p "$out"
for ask in ${*:-$(cd "$here/ask" && ls Ask*.java | sed 's/^Ask//; s/\.java$//')}; do
  # From the scratch folder: Minecraft's logger writes a logs/ folder wherever it is started.
  (cd "$classes" && java -Xmx3g -Djava.io.tmpdir="$classes" --add-opens java.base/java.lang=ALL-UNNAMED -cp "$classes:$game/server-named.jar:$game/libs/*" "Ask$ask" "$out" 2>&1) | grep -v '^WARNING\|^$'
done
