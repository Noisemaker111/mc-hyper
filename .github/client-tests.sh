#!/usr/bin/env bash
# The client's own Blood tests, for checks.yml, and for lists.yml, which keeps what trunk's came to so a branch proves only what it changed.
set -uo pipefail
command -v ld.lld || sudo ln -s "$(ls /usr/bin/ld.lld-* | tail -1)" /usr/local/bin/ld.lld
if [ ! -x ~/.blood/bin/blood ]; then
  curl -fsSL --retry 6 --retry-all-errors https://raw.githubusercontent.com/anomalyco/blood/v0.0.19/tools/install/install.sh -o "$RUNNER_TEMP/blood.sh"
  sh "$RUNNER_TEMP/blood.sh" --version 0.0.19
fi
export PATH="$HOME/.blood/bin:$PATH"
cd "$(dirname "$0")/../blood-client" && blood pkg fetch && timeout 120 blood check || exit $?
# These two have been left out since the client's tests came here (#655): they need a graphics card.
mapfile -t tests < <(blood test --list | sed -n 's/ (depth .*//p' | grep -vxF -e "voxel_client.the client starts and draws one frame" -e "voxel_client.a pack's own effect runs as it is written, and one that cannot run leaves the picture alone")
[ ${#tests[@]} -gt 0 ] || { echo "no client tests are listed"; exit 1; }
BLOOD_TEST_TIMEOUT_MS=60000 timeout 120 blood test "${tests[@]}"
