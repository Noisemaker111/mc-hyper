#!/bin/sh
# Compare the real Mojang 1.21.1 OctahedralGroup on HotSpot and Blood.
# Usage: sh vanilla-group.sh <blood-jvm binary> <JDK 21 home> <Mojang server.jar>
set -eu
bin=$(realpath "$1") jdk=$(realpath "$2") jar=$(realpath "$3")
here=$(dirname "$(realpath "$0")") work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
mkdir classes pack pack/libraries
ln -s "$jar" pack/server.jar
"$jdk/bin/jar" xf "$jar" META-INF/versions/1.21.1/server-1.21.1.jar META-INF/libraries
core="$work/META-INF/versions/1.21.1/server-1.21.1.jar"
test -f "$core"
"$jdk/bin/javac" -d classes "$here/VanillaGroup1211.java"
"$jdk/bin/jar" cf pack/libraries/proof.jar -C classes .
cp=$(find "$work/META-INF/libraries" -name '*.jar' -print | paste -sd : -)
"$jdk/bin/java" -cp "classes:$core:$cp" conformance.VanillaGroup1211 > expected
(cd pack; "$bin" run-pack --pack "$PWD" --jmods "$jdk/jmods" --entry conformance/VanillaGroup1211) > blood.log || {
    sed '/^PACK_CLINITS/d' blood.log; exit 1;
}
sed -n 's/^PACK_LOG: \(OctahedralGroup inverses: .*\)$/\1/p' blood.log > actual
diff -u expected actual
cat actual
