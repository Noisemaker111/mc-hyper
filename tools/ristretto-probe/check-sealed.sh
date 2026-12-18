#!/usr/bin/env bash
set -euo pipefail
: "${JAVA_HOME:?set JAVA_HOME to a JDK 25 directory}"
binary=$(realpath "${1:?pass the built ristretto-spike path}")
src=$(realpath "$(dirname "$0")/SealedProbe.java")
work=$(mktemp -d)
echo "Logs in $work"
cd "$work"
mkdir -p sample-src/sample
echo 'module sample { exports sample; }' > sample-src/module-info.java
echo 'package sample; public sealed interface Base permits Child {}' > sample-src/sample/Base.java
echo 'package sample; public non-sealed interface Child extends Base {}' > sample-src/sample/Child.java
"$JAVA_HOME/bin/javac" -d classes sample-src/module-info.java sample-src/sample/*.java
"$JAVA_HOME/bin/jar" --create --file sample.jar -C classes .
"$JAVA_HOME/bin/javac" -d probe "$src"
# Rename only the permitted entry in Base. Child must now be rejected.
python3 - <<'PY'
from pathlib import Path
base = Path("classes/sample/Base.class")
data = base.read_bytes()
assert data.count(b"sample/Child") == 1
base.write_bytes(data.replace(b"sample/Child", b"sample/Other"))
PY
"$JAVA_HOME/bin/jar" --create --file denied.jar -C classes .
check() {
    local name=$1
    shift
    timeout 30 "$@" -cp probe SealedProbe sample.jar > "$name.log" 2>&1
    grep -Fx SEALED_OK "$name.log"
    if timeout 30 "$@" -cp probe SealedProbe denied.jar > "$name-denied.log" 2>&1; then
        echo "Invalid subclass accepted" >&2
        exit 1
    fi
    grep -F IncompatibleClassChangeError "$name-denied.log"
}
check stock "$JAVA_HOME/bin/java"
check rust "$binary" --java-home "$JAVA_HOME"
