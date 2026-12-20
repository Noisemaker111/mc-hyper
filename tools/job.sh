#!/usr/bin/env bash
# The one step that cannot be TypeScript: put the Bun tools/manifest.toml pins (checksum-checked) on a bare machine, a
# fresh `compute --need quiet` VM or CI's ubuntu container, then hand over to tools/job.ts, which installs what the
# recipe's tools still lack there and runs it.
#   compute --need quiet,cpu:16g -- tools/job.sh chunk-ab
# The bootstrap is the one modding-accelerator's .github/workflows/portable.yml runs on its bare runners (apt for
# curl/unzip, then the release zip), with the zip's sha256 from Bun's own SHASUMS256.txt pinned in the manifest.
set -euo pipefail
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
v=$(sed -n 's/^bun = "\(.*\)"$/\1/p' "$root/tools/manifest.toml")
sum=$(sed -n 's/^bun_sha256 = "\([0-9a-f]*\)".*/\1/p' "$root/tools/manifest.toml")
bun=$(command -v bun || true)
if [ -z "$bun" ] || [ "$("$bun" --version)" != "$v" ]; then
  bun=$HOME/.bun-pinned/$v/bun
  if [ ! -x "$bun" ]; then
    [ "$(uname -sm)" = "Linux x86_64" ] || { echo "[job.sh] tools/manifest.toml pins bun-linux-x64 only, this is $(uname -sm)" >&2; exit 2; }
    need=(); command -v curl >/dev/null || need+=(curl ca-certificates); command -v unzip >/dev/null || need+=(unzip)
    if [ ${#need[@]} -gt 0 ]; then
      if [ "$(id -u)" = 0 ]; then sudo=(); elif sudo -n true 2>/dev/null; then sudo=(sudo -n); else
        echo "[job.sh] needs ${need[*]} to install bun $v and cannot install them (no root, no passwordless sudo): apt-get install -y ${need[*]}" >&2; exit 2; fi
      echo "[job.sh] installing ${need[*]} (apt)" >&2
      "${sudo[@]}" apt-get update -qq && DEBIAN_FRONTEND=noninteractive "${sudo[@]}" apt-get install -y -qq --no-install-recommends "${need[@]}" >/dev/null
    fi
    echo "[job.sh] installing bun $v into ${bun%/bun}" >&2
    part=$(mktemp -d "$HOME/.bun-pinned-part.XXXXXX"); trap 'rm -rf "$part"' EXIT
    curl -fsSL --retry 3 -o "$part/bun.zip" "https://github.com/oven-sh/bun/releases/download/bun-v$v/bun-linux-x64.zip"
    got=$(sha256sum "$part/bun.zip" | cut -d' ' -f1)
    [ "$got" = "$sum" ] || { echo "[job.sh] bun-linux-x64.zip sha256 $got, tools/manifest.toml pins $sum" >&2; exit 2; }
    unzip -q "$part/bun.zip" -d "$part"
    mkdir -p "${bun%/bun}" && mv "$part/bun-linux-x64/bun" "$bun"
  fi
fi
# Tools and tests start child tools as plain `bun`; make that the pinned one.
export PATH="$(dirname "$bun"):$PATH"
exec "$bun" "$root/tools/job.ts" "$@"
