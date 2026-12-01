#!/usr/bin/env bash
# Run a measurement at high CPU and I/O priority (same for Electron and Rust), as pabs with the render group.
exec sudo -n nice -n -15 ionice -c2 -n0 sudo -n -u pabs -g render env PATH="$PATH" XDG_RUNTIME_DIR=/run/user/1000 WAYLAND_DISPLAY=wayland-1 HOME=/home/pabs "$@"
