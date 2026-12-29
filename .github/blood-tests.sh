#!/usr/bin/env bash
# Blood tests for checks.yml and warm.yml.
# When BLOOD_TEST_BASE is set (PR checks), scopes `blood test` to workspace packages whose files changed plus
# their transitive reverse dependents; falls back to the full workspace on manifest/script changes.
# When BLOOD_TEST_BASE is unset (warm.yml), runs the full workspace so warm caches stay complete.
set -uo pipefail
command -v ld.lld || sudo ln -s "$(ls /usr/bin/ld.lld-* | tail -1)" /usr/local/bin/ld.lld
if [ ! -x ~/.blood/bin/blood ]; then
  curl -fsSL --retry 6 --retry-all-errors https://raw.githubusercontent.com/anomalyco/blood/v0.0.19/tools/install/install.sh -o "$RUNNER_TEMP/blood.sh"
  sh "$RUNNER_TEMP/blood.sh" --version 0.0.19
fi
export PATH="$HOME/.blood/bin:$PATH"

targets=()
full=1
if [ -n "${BLOOD_TEST_BASE:-}" ]; then
  mapfile -t resolved < <(python3 - "$BLOOD_TEST_BASE" <<'PY'
import pathlib, re, subprocess, sys

base = sys.argv[1]
changed = [
    f for f in subprocess.check_output(["git", "diff", "--name-only", f"{base}...HEAD"], text=True).splitlines()
    if f.strip()
]
manifests = {"workspace.blood", "package.lock", ".github/blood-tests.sh", ".github/workflows/checks.yml"}
if any(f in manifests for f in changed):
    print("FULL")
    sys.exit(0)

ws_text = pathlib.Path("workspace.blood").read_text()
m_block = re.search(r"members\s*:\s*\[(.*?)\]", ws_text, re.S)
members = re.findall(r'"([^"]+)"', m_block.group(1)) if m_block else []

dir_to_pkg = {}
pkg_deps = {}
for m in members:
    pfile = pathlib.Path(m) / "package.blood"
    if not pfile.exists():
        continue
    pt = pfile.read_text()
    nm = re.search(r'^\s*name\s*:\s*"([^"]+)"', pt, re.M)
    if not nm:
        continue
    pkg = nm.group(1)
    dir_to_pkg[m] = pkg
    pkg_deps[pkg] = set(re.findall(r'Dep\s*\{\s*name\s*:\s*"([^"]+)"', pt))

ws_pkgs = set(dir_to_pkg.values())
rev = {p: set() for p in ws_pkgs}
for p, deps in pkg_deps.items():
    for d in deps:
        if d in ws_pkgs:
            rev[d].add(p)

# Longest member prefix match so e.g. blood-anvil/bench matches anvil_bench, not anvil.
sorted_dirs = sorted(dir_to_pkg.keys(), key=len, reverse=True)
seeds = set()
for f in changed:
    for d in sorted_dirs:
        if f == d or f.startswith(d + "/"):
            seeds.add(dir_to_pkg[d])
            break

if not seeds:
    print("NONE")
    sys.exit(0)

reach = set(seeds)
stack = list(seeds)
while stack:
    cur = stack.pop()
    for nxt in rev.get(cur, ()):
        if nxt not in reach:
            reach.add(nxt)
            stack.append(nxt)

for p in sorted(reach):
    print(p)
PY
  )
  if [ "${resolved[0]:-}" = "NONE" ]; then
    echo "blood-tests: no Blood packages affected" >&2
    exit 0
  elif [ "${resolved[0]:-}" != "FULL" ] && [ "${#resolved[@]}" -gt 0 ]; then
    full=0
    targets=("${resolved[@]}")
    echo "blood-tests: scoped to ${#targets[@]} reachable package(s): ${targets[*]}" >&2
  fi
fi

need_pkg() {
  [ "$full" = 1 ] && return 0
  for t in "${targets[@]}"; do [ "$t" = "$1" ] && return 0; done
  return 1
}

if need_pkg mc_proto || need_pkg mchyper_blood || need_pkg jvm || need_pkg mod_aot || need_pkg worldgen || need_pkg overworld; then
  jar=~/.mmt/mc-hyper/vanilla/1.21.1/server.jar; mkdir -p "$(dirname "$jar")"
  [ -f "$jar" ] || curl -fsSL --retry 6 --retry-all-errors https://piston-data.mojang.com/v1/objects/59353fb40c36d304f2035d51e7d6e6baa98dc05c/server.jar -o "$jar"
  echo "59353fb40c36d304f2035d51e7d6e6baa98dc05c  $jar" | sha1sum -c || exit 1
fi
# A library plugins bring, which the VM has a native body for (`blood-jvm/jar_moves_tests.blood`).
if need_pkg jvm; then
  lib=~/.mmt/mc-hyper/libraries/jar-relocator-1.7.jar; mkdir -p "$(dirname "$lib")"
  [ -f "$lib" ] || curl -fsSL --retry 6 --retry-all-errors https://repo1.maven.org/maven2/me/lucko/jar-relocator/1.7/jar-relocator-1.7.jar -o "$lib"
  echo "6f7d1184e17a90788797e3b9b2e34b87ff9e02bd623851052d78709071c3bb82  $lib" | sha256sum -c || exit 1
fi

blood pkg fetch || exit 1
total_timeout=${BLOOD_TEST_TOTAL_TIMEOUT:-150}
# Code that does not compile makes `blood test` hang without a word; `blood check` names the error.
BLOOD_TEST_TIMEOUT_MS=90000 timeout "$total_timeout" blood test "${targets[@]}" || { code=$?; timeout 20 blood check; exit $code; }
