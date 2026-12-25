#!/bin/sh
# The block state cache of the real Mojang 1.21.1 server jar on HotSpot and on blood-jvm (BlocksCache1211.java),
# each cut off after BLOCKS_SECONDS (default 90), so the pair stays under two minutes. Prints CPU seconds to cache
# block states 3k-11k, 11k-15k and 15k-21k, CPU seconds until all 26,684 are cached, and the Blocks init and
# rebuildCache times reached. Compare two builds by running this for both at once on one host, several rounds.
# usage: sh blocks-cache.sh <blood-jvm binary> <JDK 21 home> <Mojang 1.21.1 server.jar>
set -eu
bin=$(realpath "$1") jdk=$(realpath "$2") jar=$(realpath "$3") limit=${BLOCKS_SECONDS:-90}
here=$(dirname "$(realpath "$0")") work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
mkdir classes pack pack/libraries
ln -s "$jar" pack/server.jar
"$jdk/bin/jar" xf "$jar" META-INF/versions/1.21.1/server-1.21.1.jar META-INF/libraries
core="$work/META-INF/versions/1.21.1/server-1.21.1.jar"
"$jdk/bin/javac" -d classes "$here/BlocksCache1211.java"
"$jdk/bin/jar" cf pack/libraries/bench.jar -C classes .
cp=$(find "$work/META-INF/libraries" -name '*.jar' -print | paste -sd : -)
report() { # <label> <log>
    python3 - "$1" "$2" <<'PY'
import re, sys
text = open(sys.argv[2], errors="replace").read()
pts = [(int(c), int(s)) for c, s in re.findall(r"AT \d+ms cpu=(-?\d+)ms states=(\d+)", text)]
def when(n):
    for (t0, s0), (t1, s1) in zip(pts, pts[1:]):
        if s0 < n <= s1: return t0 + (t1 - t0) * (n - s0) / (s1 - s0)
def span(lo, hi):
    a, b = when(lo), when(hi)
    return "%.1f" % ((b - a) / 1000) if a and b else "-"
done = next((c for c, s in pts if s >= 26684), None)
times = " ".join(re.findall(r"(?:BLOCKS|REBUILD) \d+ms", text))
print(f"{sys.argv[1]}: CPU s for states 3k-11k {span(3000, 11000)}, 11k-15k {span(11000, 15000)}, 15k-21k {span(15000, 21000)}; all by {done / 1000 if done else '-'} CPU s; {times}")
PY
}
RB_PASSES=1 timeout "$limit" "$jdk/bin/java" -cp "classes:$core:$cp" bench.BlocksCache1211 > hotspot.log 2>&1 || true
report HotSpot hotspot.log
(cd pack; RB_PASSES=1 timeout "$limit" "$bin" run-pack --pack "$PWD" --jmods "$jdk/jmods" --entry bench/BlocksCache1211 --aot-cache "$work/aot" --no-weave) > blood.log 2>&1 || true
report blood-jvm blood.log
