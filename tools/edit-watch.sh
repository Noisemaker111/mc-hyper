#!/usr/bin/env sh
# Launch the native Blood edit-watch monitor directly (~5 MB RAM), falling back
# to `bun tools/edit-check.ts` when `edit-watch` is absent or EDIT_WATCH_RUNTIME=node|bun.
set -eu
runtime=$(printf '%s' "${EDIT_WATCH_RUNTIME:-}" | tr '[:upper:]' '[:lower:]')
if [ "$runtime" != "node" ] && [ "$runtime" != "bun" ] && command -v edit-watch >/dev/null 2>&1; then
  exec edit-watch "$@"
fi
exec bun "$(dirname "$0")/edit-check.ts" "$@"
