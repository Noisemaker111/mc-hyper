#!/bin/sh
# Run Conf.java on a real JDK and on blood-jvm (real JDK bytecode from its .jmods); the lines must match.
# usage: conformance/run.sh <blood-jvm binary> <JDK 21 home>
set -eu
bin=$(realpath "$1") jdk=$2 here=$(dirname "$(realpath "$0")") work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/classes" "$work/pack"
"$jdk/bin/javac" -encoding utf8 -d "$work/classes" "$here/Conf.java"
"$jdk/bin/jar" cf "$work/pack/server.jar" -C "$work/classes" .
"$jdk/bin/java" -Dstdout.encoding=UTF-8 -cp "$work/pack/server.jar" Conf 2>/dev/null | head -n 1 > "$work/expected" || true
# Conf ends by throwing its result line, which run-pack prints as the blocker.
"$bin" run-pack --pack "$work/pack" --entry Conf --jmods "$jdk/jmods" --aot-cache "$work/aot" --no-weave > "$work/out" || true
sed -n 's/^PACK_BLOCKER .*RuntimeException: \(R:.*\) at pc=[0-9]*)$/\1/p' "$work/out" > "$work/got"
if cmp -s "$work/expected" "$work/got"; then
    echo "conformance: match"
else
    echo "conformance: MISMATCH"; cat "$work/expected"; cat "$work/out"; exit 1
fi
