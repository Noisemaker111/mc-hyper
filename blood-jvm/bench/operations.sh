#!/bin/sh
# Nanoseconds per operation of compiled code (Operations.java) on HotSpot and on each blood-jvm given; the sums must
# match. Compare two builds by naming both: they run one after the other, so give several rounds.
# usage: sh operations.sh <JDK 21 home> <blood-jvm binary>...
set -eu
jdk=$(realpath "$1") here=$(dirname "$(realpath "$0")") work=$(mktemp -d)
shift
trap 'rm -rf "$work"' EXIT
mkdir "$work/classes" "$work/pack"
"$jdk/bin/javac" -d "$work/classes" "$here/Operations.java"
"$jdk/bin/jar" cf "$work/pack/server.jar" -C "$work/classes" .
echo "== HotSpot"; "$jdk/bin/java" -cp "$work/classes" Operations
for bin in "$@"; do
    echo "== $bin"
    timeout 60 "$bin" run-pack --pack "$work/pack" --entry Operations --jmods "$jdk/jmods" --aot-cache "$work/aot-$(basename "$bin")" --no-weave 2>&1 | grep -E '^OP|BLOCK'
done
