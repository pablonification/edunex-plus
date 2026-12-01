#!/usr/bin/env python3
"""What a screen reader sees of the slice: the AT-SPI tree of every app on the bus, as role and name, indented.

Run inside the same D-Bus session as the app, with accessibility switched on, for example:

  dbus-run-session -- sh -c '
    busctl --user set-property org.a11y.Bus /org/a11y/bus org.a11y.Status IsEnabled b true
    xvfb-run -a -s "-screen 0 1280x800x24" sh -c "<app> & sleep 8; python3 tools/atspi-dump.py; kill %1"'

Identical in bakeoff-gpui and bakeoff-slint.
"""

import sys

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402

MAX_DEPTH = 40


def walk(node, depth, out):
    try:
        role = node.get_role_name()
        name = node.get_name() or ""
        states = node.get_state_set()
        focusable = states.contains(Atspi.StateType.FOCUSABLE)
        count = node.get_child_count()
    except Exception as error:  # a node that went away mid-walk
        out.append(f"{'  ' * depth}<gone: {error}>")
        return
    mark = " [focusable]" if focusable else ""
    out.append(f"{'  ' * depth}{role}: {name}{mark}")
    if depth >= MAX_DEPTH:
        return
    for i in range(count):
        child = node.get_child_at_index(i)
        if child is not None:
            walk(child, depth + 1, out)


def main():
    desktop = Atspi.get_desktop(0)
    out = []
    for i in range(desktop.get_child_count()):
        app = desktop.get_child_at_index(i)
        if app is not None:
            walk(app, 0, out)
    print("\n".join(out))
    named = sum(1 for line in out if ": " in line and not line.rstrip().endswith(":"))
    print(f"\n{len(out)} nodes, {named} with a name", file=sys.stderr)


if __name__ == "__main__":
    main()
