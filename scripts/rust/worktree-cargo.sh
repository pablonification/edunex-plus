#!/bin/sh
# Every worktree shares one cargo target dir (docs/rust/README.md), so dependencies build once. But cargo names
# a workspace crate's build by its path *inside* the workspace, so two worktrees' `edunex-core` land on the same
# files and one silently overwrites the other ("Fresh", with the other branch's code). This writes an untracked
# `.cargo/config.toml` that gives this worktree's own crates a profile setting no other worktree has (codegen-units
# picked from the worktree's path), so their builds get their own names. Dependencies are untouched. Dev and test builds only: release builds (the
# lead's, for the board) keep the root profile's codegen-units = 1.
#
#   sh scripts/rust/worktree-cargo.sh      # once per worktree, from its root
set -eu
root=$(git rev-parse --show-toplevel)
n=$(( $(printf '%s' "$root" | cksum | cut -d' ' -f1) % 200 + 17 ))
mkdir -p "$root/.cargo"
{
  echo "# Written by scripts/rust/worktree-cargo.sh for $root: not committed."
  for profile in dev; do
    for pkg in $(sed -n 's/^name = "\(.*\)"/\1/p' "$root"/crates/*/Cargo.toml); do
      echo "[profile.$profile.package.$pkg]"
      echo "codegen-units = $n"
    done
  done
} > "$root/.cargo/config.toml"
echo "codegen-units $n for this worktree's crates: $root/.cargo/config.toml"
