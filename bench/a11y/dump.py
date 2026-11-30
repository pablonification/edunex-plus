#!/usr/bin/env python3
"""Dump an app's AT-SPI tree (what a screen reader gets): role, name, and whether it can take focus.

    python3 bench/a11y/dump.py <application-name-substring> [--max-depth 40]

Prints one line per node, indented, then a summary: how many nodes, how many named, and how many
push buttons / list items / table rows have no name (the hard fail in Hill 6).
"""
import sys

import pyatspi

target = sys.argv[1].lower() if len(sys.argv) > 1 else ""
max_depth = int(sys.argv[sys.argv.index("--max-depth") + 1]) if "--max-depth" in sys.argv else 40
desktop = pyatspi.Registry.getDesktop(0)
apps = [a for a in desktop if a is not None and target in (a.name or "").lower()]
if not apps:
    print("no application matches", repr(target), "; running:", [a.name for a in desktop if a is not None])
    sys.exit(2)

counts = {"nodes": 0, "named": 0, "unnamed_interactive": 0, "focusable": 0}
INTERACTIVE = {"push button", "list item", "table row", "menu item", "link", "toggle button", "radio button", "check box", "page tab", "tree item"}


def walk(node, depth):
    if node is None or depth > max_depth:
        return
    counts["nodes"] += 1
    role = node.getRoleName()
    name = (node.name or "").strip()
    try:
        focusable = node.getState().contains(pyatspi.STATE_FOCUSABLE)
    except Exception:
        focusable = False
    if name:
        counts["named"] += 1
    if focusable:
        counts["focusable"] += 1
    if role in INTERACTIVE and not name:
        counts["unnamed_interactive"] += 1
    print(f"{'  ' * depth}{role}: {name[:80]!r}{' [focusable]' if focusable else ''}")
    for i in range(node.childCount):
        try:
            walk(node.getChildAtIndex(i), depth + 1)
        except Exception:
            pass


for app in apps:
    walk(app, 0)
print("SUMMARY", counts)
