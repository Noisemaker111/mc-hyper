#!/usr/bin/env bash
# Pass this wrapper as run.py's binary. Only perf gets elevated privileges.
set -euo pipefail
: "${PROBE_BIN:?absolute path to the instrumented Rust launcher}"
: "${JAVA_HOME:?JDK directory}"
# run.py resolves the wrapper's location before switching into a fresh workdir.
exec python3 "$(dirname "$0")/trace.py" "$PROBE_BIN" "$@"
