#!/bin/sh
# Exercise a self-contained, graphical-but-headless first-run entry point.
set -eu
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT HUP INT TERM
SDL_VIDEODRIVER=dummy SDL_RENDER_DRIVER=software "$1" --demo --frame "$tmp/preview.bmp"
test -s "$tmp/preview.bmp"
