#!/bin/bash
# CRIU action script for a checkpoint that leaves the server running (criu dump --leave-running --action-script): at
# post-dump the server is still frozen, so this copies the files it wrote (the overlay's upper dir) and its control dir
# (console log, /tmp) into the image. The original then goes on writing its own copies, and the image keeps the files
# that match its memory (a restore checks every open file's size against them).
#   WS_UPPER, WS_CTL: the running server's upper and control dirs; WS_DEST: the image folder (gets fs/ and ctl/)
[ "${CRTOOLS_SCRIPT_ACTION:-}" = "post-dump" ] || exit 0
set -e
cp -a "$WS_UPPER" "$WS_DEST/fs"
cp -a "$WS_CTL" "$WS_DEST/ctl"
