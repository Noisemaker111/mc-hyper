# cli.sh <out>: the blood-jvm program conformance/run.sh takes
cd "$(git rev-parse --show-toplevel)/blood-jvm-cli" || exit 1
unset XDG_CACHE_HOME; flock /srv/t3/.cache/pp-kit/lock blood build jvm_cli.main --dev --opt 1 -o "$1" > "$1.log" 2>&1; echo "exit $?"; head -40 "$1.log" | cut -c1-260
