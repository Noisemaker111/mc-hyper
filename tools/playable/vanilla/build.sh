#!/usr/bin/env bash
# Builds vanilla 1.21.1's windowless client driver (`Drive`) for the survival-evening step runner:
# minimal LWJGL/OpenGL/GLFW/AL stubs, the five vanilla harness helpers needed by Drive (no AskControls/AskHandles),
# and `Drive.java`.
#   bash tools/playable/vanilla/build.sh <classes-dir>
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
bash "$here/setup.sh" >/dev/null
game=${MC_GAME:-$HOME/.mmt/game/1.21.1}
[ -x "$game/jdk/bin/javac" ] && PATH="$game/jdk/bin:$PATH"
classes=$1
rm -rf "$classes"
mkdir -p "$classes"
cp="$game/client-named.jar:$game/libs/*"
javac -nowarn -Xlint:none -d "$classes" -cp "$cp" "$here"/stubs/*.java
javac -nowarn -Xlint:none -XDenableSunApiLintControl -d "$classes" -cp "$classes:$cp" "$here"/ask/*.java "$here"/*.java 2>&1 | grep -v '^Note:\|Unsafe\|^ *\^\|^import\|static final\|Field f\|warnings$' || true
test -f "$classes/Drive.class"
