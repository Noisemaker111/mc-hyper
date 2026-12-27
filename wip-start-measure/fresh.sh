# fresh.sh <dir>: an untouched Paper folder, as the scorer makes it
K=/srv/t3/.cache/pp-kit; W=/srv/t3/.t3/worktrees/Projects/t3-ddfe2984-d2457d2f68bc4e8a/mc-hyper; rm -rf $1; bun $K/setup.ts $W $1 >/dev/null; python3 -I $K/pristine.py /dev/shm/pp-b $1 >/dev/null
