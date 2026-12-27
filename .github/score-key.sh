#!/usr/bin/env bash
# Same inputs in a different merge commit still describe the same build. Include the
# runner setup and compiler pins. The locked scorer checks its own inputs on replay.
set -euo pipefail
packages=$(git ls-tree --name-only HEAD | grep '^blood-')
readarray -t dirs <<< "$packages"
git ls-tree -z HEAD -- "${dirs[@]}" workspace.blood package.lock truth-pack/server .github/score-key.sh .github/workflows/{warm,queue}.yml | git hash-object --stdin
