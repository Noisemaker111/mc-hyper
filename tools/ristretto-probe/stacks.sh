#!/usr/bin/env bash
# Capture a bounded user-space call-chain sample inside an existing trace.
set -euo pipefail
cd "${1:?trace directory}"
pid=$(python3 -c 'import json; print(next(iter(json.loads(open("sched.jsonl").readline())["tasks"])))')
[[ "$(realpath "/proc/$pid/cwd")" == "$PWD" && "$(cat "/proc/$pid/comm")" == ristretto-spike ]]
[[ ! -e late.data ]]
sudo -n perf record --clockid mono -e cpu-clock:u -F 97 --call-graph dwarf,16384 \
    -p "$pid" -o - -- timeout 25 tail --pid="$pid" -f /dev/null >late.data 2>late.log || [[ $? == 124 ]]
