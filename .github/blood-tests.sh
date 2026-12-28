#!/usr/bin/env bash
# Every Blood test, for checks.yml and warm.yml alike: Blood keeps what it knows only for the tests it was last asked for,
# so a branch starts warm only from the same command's state.
set -uo pipefail
command -v ld.lld || sudo ln -s "$(ls /usr/bin/ld.lld-* | tail -1)" /usr/local/bin/ld.lld
if [ ! -x ~/.blood/bin/blood ]; then
  curl -fsSL --retry 6 --retry-all-errors https://raw.githubusercontent.com/anomalyco/blood/v0.0.19/tools/install/install.sh -o "$RUNNER_TEMP/blood.sh"
  sh "$RUNNER_TEMP/blood.sh" --version 0.0.19
fi
export PATH="$HOME/.blood/bin:$PATH"
jar=~/.mmt/mc-hyper/vanilla/1.21.1/server.jar; mkdir -p "$(dirname $jar)"
[ -f $jar ] || curl -fsSL --retry 6 --retry-all-errors https://piston-data.mojang.com/v1/objects/59353fb40c36d304f2035d51e7d6e6baa98dc05c/server.jar -o $jar
echo "59353fb40c36d304f2035d51e7d6e6baa98dc05c  $jar" | sha1sum -c || exit 1
# A library plugins bring, which the VM has a native body for (`blood-jvm/jar_moves_tests.blood`).
lib=~/.mmt/mc-hyper/libraries/jar-relocator-1.7.jar; mkdir -p "$(dirname $lib)"
[ -f $lib ] || curl -fsSL --retry 6 --retry-all-errors https://repo1.maven.org/maven2/me/lucko/jar-relocator/1.7/jar-relocator-1.7.jar -o $lib
echo "6f7d1184e17a90788797e3b9b2e34b87ff9e02bd623851052d78709071c3bb82  $lib" | sha256sum -c || exit 1
blood pkg fetch || exit 1
# Code that does not compile makes `blood test` hang without a word; `blood check` names the error.
BLOOD_TEST_TIMEOUT_MS=90000 timeout 150 blood test || { code=$?; timeout 20 blood check; exit $code; }
