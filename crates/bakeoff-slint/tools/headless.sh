#!/bin/sh
# Runs a slice headless (its own D-Bus session with accessibility on, under Xvfb) and keeps what it said:
#
#   tools/headless.sh <binary> <out-dir> [script|shot|a11y]
#
#   script  BAKEOFF_SCRIPT=1 BAKEOFF_FRAME_LOG=1: the scripted sequence; stderr to <out>/script.log
#   shot    --screenshot <out>/shot.png
#   a11y    the AT-SPI tree a screen reader sees after 10 s (tools/atspi-dump.py) to <out>/atspi.txt
#
# A quick look only: the honest measuring (a Wayland compositor, release builds, RAM) is the lead's.
# Identical in bakeoff-gpui and bakeoff-slint.
set -eu
bin=$(readlink -f "$1")
out=$(mkdir -p "$2" && readlink -f "$2")
mode=${3:-script}
here=$(dirname "$(readlink -f "$0")")
case "$mode" in
script)
  dbus-run-session -- xvfb-run -a -s "-screen 0 1280x800x24" \
    env BAKEOFF_SCRIPT=1 BAKEOFF_FRAME_LOG=1 "$bin" 2>"$out/script.log" || true
  grep -E '^(webview|script|frames)' "$out/script.log" || true
  ;;
shot)
  dbus-run-session -- xvfb-run -a -s "-screen 0 1280x800x24" "$bin" --screenshot "$out/shot.png" 2>"$out/shot.log" || true
  tail -n 3 "$out/shot.log"
  ;;
a11y)
  dbus-run-session -- sh -c "
    busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b true 2>/dev/null || true
    xvfb-run -a -s '-screen 0 1280x800x24' sh -c '\"$bin\" 2>\"$out/a11y-app.log\" & app=\$!; sleep ${BAKEOFF_A11Y_WAIT:-10}; python3 \"$here/atspi-dump.py\" >\"$out/atspi.txt\"; kill \$app'
  " || true
  wc -l "$out/atspi.txt"
  ;;
*)
  echo "mode: script | shot | a11y" >&2
  exit 2
  ;;
esac
