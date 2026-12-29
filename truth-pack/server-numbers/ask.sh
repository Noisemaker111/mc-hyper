#!/usr/bin/env bash
# Asks vanilla 1.21.1's own server code everything the scorer compares, and records its answers. Recorder only; no game runs.
#   bash truth-pack/server-numbers/ask.sh            # every family (skips unchanged hashes)
#   bash truth-pack/server-numbers/ask.sh --force    # re-ask even when inputs hash-match
#   bash truth-pack/server-numbers/ask.sh List       # one: the name of its Ask*.java
set -euo pipefail
force=0
asks=()
for arg in "$@"; do
  if [ "$arg" = "--force" ]; then force=1; else asks+=("$arg"); fi
done
here=$(cd "$(dirname "$0")" && pwd)
bash "$here/setup.sh"
game=${MC_SERVER_GAME:-$HOME/.mmt/game/1.21.1-server}
[ -x "$game/jdk/bin/javac" ] && PATH="$game/jdk/bin:$PATH"
out=$here/recorded; mkdir -p "$out"
hash_dir="$game/.ask-hashes"; mkdir -p "$hash_dir"
jar_sig=$(stat -c '%s:%Y' "$game/server-named.jar" 2>/dev/null || stat -f '%z:%m' "$game/server-named.jar")
if [ "${#asks[@]}" -eq 0 ]; then
  while IFS= read -r f; do asks+=("$f"); done < <(cd "$here/ask" && ls Ask*.java | sed 's/^Ask//; s/\.java$//')
fi
todo=(); hashes=()
for ask in "${asks[@]}"; do
  h=$( { printf '%s\n' "$jar_sig"; sha256sum "$here/ask.sh" "$here/ask/Vanilla.java" "$here/ask/Ask$ask.java"; } | sha256sum | awk '{print $1}' )
  if [ "$force" = 0 ] && [ -f "$hash_dir/$ask.sha256" ] && [ "$(cat "$hash_dir/$ask.sha256")" = "$h" ]; then
    echo "Ask$ask: cached ($h)" >&2
    continue
  fi
  todo+=("$ask"); hashes+=("$h")
done
if [ "${#todo[@]}" -eq 0 ]; then exit 0; fi
classes=$(mktemp -d /var/tmp/ask.XXXXXX); trap 'rm -rf "$classes"' EXIT
javac -nowarn -Xlint:none -proc:none -d "$classes" -cp "$game/server-named.jar:$game/libs/*" "$here"/ask/*.java
for i in "${!todo[@]}"; do
  ask="${todo[$i]}"
  # From the scratch folder: Minecraft's logger writes a logs/ folder wherever it is started.
  (cd "$classes" && java -Xmx3g -Djava.io.tmpdir="$classes" --add-opens java.base/java.lang=ALL-UNNAMED -cp "$classes:$game/server-named.jar:$game/libs/*" "Ask$ask" "$out" 2>&1) | grep -v '^WARNING\|^$'
  printf '%s\n' "${hashes[$i]}" > "$hash_dir/$ask.sha256"
done
