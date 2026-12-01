# The Rust port: shared rules

Read with [ADR 0019](../adr/0019-native-rust-desktop.md) and `board.md` (the scoreboard and where things stand).

## Machine (one 4-core box, 10 GiB RAM, slow disk)

- Every worktree uses one target dir: `export CARGO_TARGET_DIR=/home/pabs/.cache/edunex-rust-target
  CARGO_BUILD_JOBS=3` (plus `RUSTC_WRAPPER=sccache` when `which sccache` finds it). Cargo's lock queues
  builds; don't work around it. **First, in a new worktree: `sh scripts/rust/worktree-cargo.sh`.** Without it,
  two worktrees' builds of the same workspace crate overwrite each other in the shared dir and cargo calls the
  other branch's build "Fresh". The final binaries still share one path (`$CARGO_TARGET_DIR/debug/edunex-plus`):
  copy yours out right after you build it, before screenshots or runs, or you may be looking at another branch.
- `. ~/.cargo/env` first. Node: put `/home/pabs/tools/node22/bin` first on `PATH` (the distro Node can't run
  `.ts` imports, so some tests fail with it).
- `node_modules`: `cp -al /home/pabs/coding/edunex-plus-rust/node_modules ./node_modules` (and `mobile/`
  likewise). Never `npm install`; never symlink it.
- No display: `xvfb-run -a -s "-screen 0 1280x800x24" <cmd>` for quick looks. The honest measuring loop
  (Wayland compositor, release builds, RAM, frame times) belongs to the lead.

## Guardrails (all children)

- Never reach a real host (`*.itb.ac.id`, `api-edunex.cognisia.id`, `*.blob.core.windows.net`, `ntfy.sh`,
  the report relay, GitHub's API beyond normal git) from code or tests. Everything runs against the pretend
  world (`test/pretend`) on loopback or in memory, or the demo data.
- Never read the OS keyring entries `edunex-plus-spike*`, Arqila's Electron data folder, or anything real.
- Never push to `main`, tag, merge a PR, or dispatch a release workflow. Commit on your own branch only;
  the lead merges.
- No `Co-authored-by` trailer naming an AI tool. Conventional commit messages in plain words.

## Code

- Rust 2024 edition, workspace at the repo root. Add your crate to `members` in the root `Cargo.toml` (the
  only shared file you may touch; keep the list sorted).
- Names follow `CONTEXT.md` (Student, Task, Presence, Feed, Source, Dataset…). Comments say why, briefly.
- Test-first (`tdd` skill): a failing test, then the code. `cargo test -p <crate>`, `cargo clippy -p <crate>
  --all-targets -- -D warnings`, `cargo fmt` must pass before you hand back.
- Dependencies: few and small. Prefer std; `serde`/`serde_json`, `ureq` (rustls), `proptest` (dev) are
  agreed. Ask in your hand-back before adding anything heavy (tokio, reqwest, regex is fine).
- JSON: the TS shapes exactly (field names, optional vs null, number vs string). Saved data must round-trip.

## Who owns what

| Owner | Files |
| --- | --- |
| lead | root `Cargo.toml` (except adding your member), `docs/rust/board.md`, ADRs, `.github/workflows/rust.yml`, `AGENTS.md`, `README.md` |
| engine foundation | `crates/core/**`, `crates/engine/**`, `scripts/rust/strings.mjs` |
| harness + ledger | `test/differential/**`, `bench/sync/**`, `crates/ledger/**`, `docs/rust/bugs.toml`, `docs/rust/parity.md` |
| lead | `crates/desktop/**` except each screen's pair below: `ui/app.slint` (routes), `ui/route.slint`, `ui/theme.slint`, `ui/widgets.slint`, `ui/shell.slint`, `src/main.rs`, `src/route.rs`, `src/screens/mod.rs`, `src/ui.rs`; `scripts/rust/demo-snapshot.mjs` |
| a screen child | its route's pair: `crates/desktop/ui/screens/<route>.slint` (its `<Route>Page` global and `<Route>Screen`) and `crates/desktop/src/screens/<route>.rs` (`show`, its view model, its callbacks), plus new files under `ui/screens/<route>/` and `src/screens/<route>/`. Shared widgets it needs: put them in its own files and name them in the hand-back; the lead moves them to `widgets.slint`. |
| later: sources, desktop screens, phone module | assigned in their briefs |

Never edit another owner's files. Write what you'd change there in your hand-back instead.

## Hand-back

End with: your branch name and head SHA; what works (with the command that proves it); what doesn't; what
you'd change in someone else's files; time spent. Keep it short.
