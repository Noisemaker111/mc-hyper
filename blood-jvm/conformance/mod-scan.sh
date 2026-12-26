#!/bin/sh
# What NeoForge's scanner finds in every mod of a pack, on HotSpot and on Blood (`mod_scan.blood`), and how long each took.
# Usage: sh mod-scan.sh <blood-jvm binary> <JDK 21 home> <NeoForge server folder with mods/ and libraries/>
set -eu
bin=$(realpath "$1") jdk=$(realpath "$2") server=$(realpath "$3")
here=$(dirname "$(realpath "$0")") work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
mkdir -p classes pack/libraries
# The game itself is not needed, and the installer's ASM 9.3 is older than what NeoForge runs with.
find "$server/libraries" -name '*.jar' ! -path '*/net/minecraft/*' ! -path '*/neoforged/neoforge/*' ! -path '*/9.3/*' -exec ln -s {} pack/libraries/ ';'
cp=$(find pack/libraries -name '*.jar' | sort | paste -sd : -)
"$jdk/bin/javac" -proc:none -cp "$cp" -d classes "$here/ModScan.java"
printf 'Add-Opens: java.base/java.util.jar java.base/java.lang.invoke\nAdd-Exports: java.base/sun.security.util\n' > manifest
"$jdk/bin/jar" cfm pack/server.jar manifest -C classes .
export MOD_SCAN_FOLDER="$server/mods"
"$jdk/bin/java" --add-opens java.base/java.util.jar=ALL-UNNAMED --add-opens java.base/java.lang.invoke=ALL-UNNAMED --add-exports java.base/sun.security.util=ALL-UNNAMED -cp "pack/server.jar:$cp" ModScan > java.log 2>&1
"$bin" run-pack --pack "$PWD/pack" --entry ModScan --jmods "$jdk/jmods" --aot-cache "$work/aot" --no-weave > blood.log 2>&1 || true
for side in java blood; do sed -n 's/^.*\(SCAN .*\)$/\1/p' $side.log > $side.found; echo "$side: $(wc -l < $side.found) jars, $(sed -n 's/^.*TOOK //p' $side.log)"; done
test -s java.found
diff java.found blood.found && echo "mod scan: match"
