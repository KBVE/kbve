#!/bin/sh
# Every stand-in links to this one file and plays the script beside its link: macOS scans each
# new executable before its first run, one at a time, 0.1 s each.
[ ! -f "$0.play" ] || { . "$0.play"; exit; }
# Played by nothing: the `ps` of a machine without tmux, and a tmux without a server.
[ "$1" != -xo ] || exec echo "$PPID 9 501 S me"
exit 1
