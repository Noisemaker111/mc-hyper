#!/usr/bin/env bash
# `bash .github/blood-tests.sh <job>` runs the Blood tests of one job of checks.yml. warm.yml runs the very same command on trunk:
# Blood keeps what it knows only for the tests it was last asked for, so a job starts warm only from its own command's state.
set -uo pipefail
case "$1" in
  blood)
    # Every other member of the workspace, read from it, so that a new package is never left out.
    # By name (`-k`): naming a package itself also runs every test elsewhere that uses it.
    which=$(grep -oP '"\K[^", ]+(?=")' workspace.blood | while read -r d; do grep -m1 -oP '^ *name: *"\K[^"]+' "$d/package.blood"; done | grep -vxE 'mc_proto|worldgen' | sed 's/.*/-k &./')
    which="$which --skip-tag terrain" ;;
  blood-worldgen) which="-k worldgen. --skip-tag terrain" ;;
  blood-proto) which="-k mc_proto. --skip-tag terrain" ;;
  blood-terrain) which="--tag terrain" ;;
  *) echo "no such job: $1"; exit 2 ;;
esac
# Code that does not compile makes `blood test` hang without a word; `blood check` names the error.
BLOOD_TEST_TIMEOUT_MS=90000 timeout 200 blood test $which || { code=$?; timeout 80 blood check; exit $code; }
