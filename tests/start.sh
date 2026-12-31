#!/bin/bash
# Starts an installed Denlo Mail on a screen of its own, takes a picture and sees
# whether it stays open: tests/start.sh <picture> <program ...>
# Needs Xvfb and ImageMagick.
picture=$1
shift
mkdir -p "$(dirname "$picture")"
Xvfb :97 -ac -screen 0 1280x800x24 > /dev/null 2>&1 & screen=$!
trap 'kill $app $screen 2> /dev/null' EXIT
sleep 2
export DISPLAY=:97
unset WAYLAND_DISPLAY
"$@" & app=$!
sleep 10
import -window root "$picture"
colours=$(identify -format %k "$picture")
echo "the picture has $colours colours"
kill -0 $app || { echo "the app ended by itself" >&2; exit 1; }
[ "$colours" -gt 50 ] || { echo "nothing was drawn" >&2; exit 1; }
