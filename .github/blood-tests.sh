#!/usr/bin/env bash
# Blood tests for checks.yml and warm.yml: always the whole workspace, in both. Blood keeps what it proved for exactly the
# packages it was asked about, so a branch that asked for fewer than warm.yml had everything proved again (42 s of each run),
# and naming them saved nothing: a test whose code is the same as on trunk is not run again either way.
#   blood-tests.sh asked    only the last part: whether the scorer's answering program still compiles over this server
set -uo pipefail
command -v ld.lld || sudo ln -s "$(ls /usr/bin/ld.lld-* | tail -1)" /usr/local/bin/ld.lld
if [ ! -x ~/.blood/bin/blood ]; then
  curl -fsSL --retry 6 --retry-all-errors https://raw.githubusercontent.com/anomalyco/blood/v0.0.19/tools/install/install.sh -o "$RUNNER_TEMP/blood.sh"
  sh "$RUNNER_TEMP/blood.sh" --version 0.0.19
fi
export PATH="$HOME/.blood/bin:$PATH"

# A server the answering program does not compile over has no score, and nobody saw it before the queue had played for minutes:
# trunk stood like that twice in one night. 1.4 s where trunk's was kept.
asked() { NUMBERS_CACHE=~/.cache/blood/asked bun "$(dirname "$0")/../truth-pack/server-numbers/score.ts" --check; }
if [ "${1-}" = asked ]; then asked; exit; fi

jar=~/.mmt/mc-hyper/vanilla/1.21.1/server.jar; mkdir -p "$(dirname "$jar")"
[ -f "$jar" ] || curl -fsSL --retry 6 --retry-all-errors https://piston-data.mojang.com/v1/objects/59353fb40c36d304f2035d51e7d6e6baa98dc05c/server.jar -o "$jar"
echo "59353fb40c36d304f2035d51e7d6e6baa98dc05c  $jar" | sha1sum -c || exit 1
# A library plugins bring, which the VM has a native body for (`blood-jvm/jar_moves_tests.blood`).
lib=~/.mmt/mc-hyper/libraries/jar-relocator-1.7.jar; mkdir -p "$(dirname "$lib")"
[ -f "$lib" ] || curl -fsSL --retry 6 --retry-all-errors https://repo1.maven.org/maven2/me/lucko/jar-relocator/1.7/jar-relocator-1.7.jar -o "$lib"
echo "6f7d1184e17a90788797e3b9b2e34b87ff9e02bd623851052d78709071c3bb82  $lib" | sha256sum -c || exit 1

blood pkg fetch || exit 1
total_timeout=${BLOOD_TEST_TOTAL_TIMEOUT:-240}
# First whether everything compiles, in a second or two where trunk's proofs were kept: `blood test` stands still without a word on
# code that does not, and looks only at what a test reaches. The two cannot run side by side: the second is refused.
timeout 120 blood check || exit $?
asked > "$RUNNER_TEMP/asked.log" 2>&1 & asking=$!
BLOOD_TEST_TIMEOUT_MS=90000 timeout "$total_timeout" blood test; failed=$?
wait $asking || failed=1
cat "$RUNNER_TEMP/asked.log"
exit $failed
