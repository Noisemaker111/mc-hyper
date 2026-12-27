# b.sh <out> [--symbols]: run from a mc-hyper checkout; builds its server to <out>, one build or measurement on this box at a time
cd "$(git rev-parse --show-toplevel)/blood-server/app" || exit 1
unset XDG_CACHE_HOME; mode="--dev"; [ "$2" = --symbols ] && mode="--release --symbols"
flock /srv/t3/.cache/pp-kit/lock blood build mchyper_blood.main $mode --opt 1 -o "$1" > "$1.log" 2>&1; echo "exit $?"; head -${LINES_SHOWN:-40} "$1.log" | cut -c1-260
