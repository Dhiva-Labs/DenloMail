#!/bin/bash
# usage: render.sh name width height [virtual-time-ms]
D="$(cd "$(dirname "$0")/.." && pwd)"
google-chrome --headless=new --hide-scrollbars --force-device-scale-factor=1 --user-data-dir="$(mktemp -d)" ${4:+--virtual-time-budget=$4} \
  --screenshot="$D/png/$1.png" --window-size=$2,$3 "file://$D/$1.html${5:-}" 2>&1 | grep -v -E 'dbus|DevTools|^$|ERROR' | tail -1
