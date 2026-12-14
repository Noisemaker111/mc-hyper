#!/bin/bash
# The warm-start container's entry (tools/warmstart/box.ts starts it; root inside a privileged container).
#   entry.sh boot    <ctl> <lowerdirs> <upper> <work> <uid> <gid> -- <java> <args...>
#   entry.sh restore <ctl> <lowerdirs> <upper> <work> <image dir>
# The server folder is an overlay at /mc: the pack (read-only, hard-linked) at the bottom, a checkpoint's own file layer
# above it on restore, and this run's upper dir on top, so every file the server writes lands in one dir that a
# checkpoint keeps as is. /ws is the run's control dir: console.in (a FIFO the server reads as stdin, opened read-write
# so it never sees EOF) and console.log (stdout and stderr). Both paths are the same in every container, because a
# restored process reopens its files by path.
set -euo pipefail
mode=$1 ctl=$2 lowers=$3 upper=$4 work=$5
shift 5
mkdir -p /mc /ws
mount -t overlay overlay -o "lowerdir=$lowers,upperdir=$upper,workdir=$work" /mc
mount --bind "$ctl" /ws
# /tmp is the run's own too (ctl/tmp): natives a mod or library unpacks there stay mapped in the JVM and must exist
# again on restore, so they travel with the checkpoint instead of dying with the container.
mkdir -p "$ctl/tmp" && chmod 1777 "$ctl/tmp"
mount --bind "$ctl/tmp" /tmp
case "$mode" in
  boot)
    uid=$1 gid=$2
    shift 3 # uid gid --
    cd /mc
    # Thread ids are restored as they were: start the server's pids high so a restore into a fresh container (pids 1..n
    # used by its own init and criu) never collides with one.
    echo 4999 > /proc/sys/kernel/ns_last_pid
    # Own time namespace: on restore CRIU sets its offsets so CLOCK_MONOTONIC continues from the checkpoint instead of
    # jumping by the time the image sat on disk (or going backwards on another machine), which would trip the
    # server's watchdog or stall its tick loop. setsid: the server leads its own session, so CRIU needs no shell job.
    # --kill-child=SIGTERM: if this container is stopped, the JVM gets TERM (shutdown hooks save), never KILL.
    exec unshare --fork --time --kill-child=SIGTERM \
      setpriv --reuid="$uid" --regid="$gid" --clear-groups setsid "$@" <>/ws/console.in >>/ws/console.log 2>&1
    ;;
  restore)
    img=$1
    # Foreground: criu stays the restored server's parent and exits with its exit code, so the container lives as long
    # as the server. --tcp-close: TCP connections open at the checkpoint (the checkpoint lists them) come back closed,
    # as after a dropped connection; listening sockets come back listening.
    exec criu restore -D "$img" --file-locks --tcp-close -v3 -o /ws/restore.log
    ;;
  restore-lazy)
    img=$1
    # The same restore, but memory comes in on demand (userfaultfd): criu lazy-pages serves each page the first time the
    # server touches it, so the server runs before its whole image is read. The daemon exits once every page is in.
    criu lazy-pages -D "$img" --daemon -v2 -o /ws/lazy-pages.log # --daemon: returns once its socket listens
    exec criu restore -D "$img" --lazy-pages --file-locks --tcp-close -v3 -o /ws/restore.log
    ;;
  *) echo "entry.sh: unknown mode $mode" >&2; exit 2 ;;
esac
