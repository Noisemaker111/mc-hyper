#!/usr/bin/env bash
# Construct a fixed set of ATM10 NeoForge mods (construct-only, ~20 s) and
# compare the receipts with a saved baseline.
#
#   tools/construct-gate.sh OUT_DIR [BASELINE_TSV]
#
# MCHYPER_GATE_MODS overrides the mod set, MCHYPER_GATE_PACK the server root
# and MCHYPER_GATE_EXE the server binary.
# Exit 3 means an outcome changed versus the baseline (see construction-diff).
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
out="${1:?usage: tools/construct-gate.sh OUT_DIR [BASELINE_TSV]}"
baseline="${2:-}"
mods="${MCHYPER_GATE_MODS:-computercraft,jade,justdirethings,cataclysm,ae2,codechickenlib}"
pack="${MCHYPER_GATE_PACK:-$HOME/Projects/mc-hyper/.runs/atm10-frameless-census/stock-atm10-server}"
exe="${MCHYPER_GATE_EXE:-$here/target/iterate/mchyper-server}"
[ -x "$exe.exe" ] && exe="$exe.exe"
[ -x "$exe" ] || { echo "build first: cargo build -p mchyper-server --profile iterate" >&2; exit 2; }
[ -d "$pack" ] || { echo "missing pack: $pack" >&2; exit 2; }
mkdir -p "$out"
# A free loopback port per run, so parallel family owners never collide.
port="${MCHYPER_GATE_PORT:-$(bun -e 'const s = Bun.listen({ hostname: "127.0.0.1", port: 0, socket: { data() {} } }); console.log(s.port); s.stop(true)')}"
start=$(date +%s)
set +e
MCHYPER_CONSTRUCT_ONLY="$mods" MCHYPER_CONSTRUCTION_RECEIPTS="$out/construction.tsv" \
  timeout 115 "$exe" --serve --pack "$pack" --bind "127.0.0.1:$port" --max-ticks 1 \
  >"$out/stdout.log" 2>"$out/stderr.log"
status=$?
set -e
echo "exit $status wall $(( $(date +%s) - start )) s"
cut -f1,4,5,6 "$out/construction.tsv" | cut -c1-200
if [ -n "$baseline" ]; then
  bun "$here/tools/construction-diff.ts" "$baseline" "$out/construction.tsv"
fi
