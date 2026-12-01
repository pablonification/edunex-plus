# edunex-desktop (from the bake-off's Slint slice)

The native desktop app (ADR 0019): Slint, picked by the bake-off. It began as the bake-off's Slint slice; the notes
below are that slice's, with names updated. The window's `.slint` is split: `ui/theme.slint` (tokens), `ui/data.slint`
(structs the Rust side fills), `ui/widgets.slint`, `ui/shell.slint` (sidebar, top bar), `ui/status-panel.slint`,
`ui/app.slint` (the window), and one file per screen in `ui/screens/`; view models in `src/vm*`.

## Data (`src/data.rs`, `src/notify.rs`)

The window draws from the engine (ADR 0001, saved data first): `data::DataLayer` starts the `Engine` with its
alerts and report wired in (`engine::wiring::Wiring`), on a store in the OS data folder's `edunex-plus-native`
(`~/.local/share/edunex-plus-native` on Linux; `EDUNEX_DATA_DIR` instead, for tests), never the Electron app's
folder. It loads what's saved, hands the window that snapshot before the first frame, then starts the feeds;
every change the engine publishes reaches the window as a fresh `data::Snapshot` (coalesced, on the UI thread
through `slint::invoke_from_event_loop`). Sessions and the phone's topic live in the OS keyring under the
service **`edunex-plus`** (`data::KeyringVault`); the sign-in spike's `edunex-plus-spike*` entries are never read.
`vm::Data` reads datasets, statuses and settings from the snapshot (`Data::from_snapshot`); `Data::load()` is
the demo's file, as before.

- **`--demo`** (or `EDUNEX_DEMO=1`): the demo's saved datasets (`scripts/rust/demo-snapshot.json`) in a store in
  memory, loaded the way saved data is, on a clock stopped at the demo's moment, with no feeds and no keyring:
  pictures and the bench stay reproducible. Only the demo has Beranda's reasoning (`derived`, worked out by the
  TS core); off the demo those parts of Beranda stay empty until `crates/core` works them out.
- **Notifications:** each alert notice goes to `notify::Notifier`; on Linux `org.freedesktop.Notifications` over
  the session bus (`zbus`, already linked by the keyring's Secret Service store), from a thread of its own;
  elsewhere, stderr for now. Tests use `notify::Recorded`.
- **Tests:** `cargo test -p edunex-desktop --test data` (the demo); with the pretend world,
  `EDUNEX_NODE_BIN=/home/pabs/tools/node22/bin cargo test -p edunex-desktop --test data -- --ignored`.

## The slice's notes

The UI bake-off's Slint slice (ADR 0019): Edunex Plus's shell and Beranda on the demo's snapshot, drawn with
Slint. Its twin is `crates/bakeoff-gpui`; the lead measures both and deletes the loser.

## Toolkit

- `slint` **1.19.1** from crates.io, default features: the winit backend, the FemtoVG (OpenGL) renderer,
  AccessKit. `slint-build` 1.19.1 compiles `ui/app.slint` at build time.
- **Licence:** Slint is triple-licensed: GPLv3, a royalty-free licence for desktop/mobile/web apps (it asks for
  an attribution: the "Made with Slint" badge in an About screen or on the app's website, or the notice in the
  docs), or a paid commercial licence. Edunex Plus (MIT, open source, free) fits the royalty-free licence
  (attribution needed) or GPLv3 (would make the shipped app GPLv3). Decide before shipping.

## Run

```sh
. ~/.cargo/env
export CARGO_TARGET_DIR=/home/pabs/.cache/edunex-rust-target CARGO_BUILD_JOBS=3
cargo run -p edunex-desktop                          # dev (both binaries build; the webview helper sits beside it)
cargo run -p edunex-desktop -- --demo                # the demo's data, nothing read (pictures, the bench)
cargo build -p edunex-desktop --release              # release: root profile (opt-level s, fat LTO, abort, strip)
$CARGO_TARGET_DIR/release/edunex-plus             # needs $CARGO_TARGET_DIR/release/edunex-plus-webview beside it
xvfb-run -a -s "-screen 0 1280x800x24" <binary>     # no display
```

Keys: Ctrl+1–6 the sidebar's places (as Electron), Tab / Shift+Tab through every control (sidebar first),
Enter / Space presses, Ctrl+Shift+T light/dark, Ctrl+Shift+L Bahasa Indonesia/English, Ctrl+Shift+S the sign-in
window, Ctrl+Shift+P the PDF. The data status ("Diperbarui 1 menit yang lalu", top right) opens a panel with each
source and the same two windows as buttons.

## Measurement hooks

Shared with the GPUI slice (`src/script.rs`, byte-identical):

- `BAKEOFF_FRAME_LOG=1`: `frame <n> draw <ms> gap <ms>` on stderr for every frame, and a summary at exit.
  Slint: the time between its `BeforeRendering` and `AfterRendering` notifier calls (FemtoVG drawing the
  scene, before the buffer swap). `SLINT_DEBUG_PERFORMANCE=refresh_full_speed,console` is Slint's own FPS
  counter on top.
- `BAKEOFF_SCRIPT=1`: plays `script::steps()` and exits: every sidebar place, Beranda scrolled down and up in
  80 frames, light/dark twice, id/en twice, the sidebar highlight's glide 20 times, the PDF window opened and
  closed by itself 3 s after it opened, the sign-in window likewise. Each webview line on stderr says which web processes
  it had and whether any were left after it closed (`web processes left: none`). Ends with the frame summary.
- `--screenshot <file.png>`: the window as Slint drew it (`Window::take_snapshot`), 1.5 s after start, then exit.

- Where it starts: `BAKEOFF_THEME=dark`, `BAKEOFF_LANG=en`, `BAKEOFF_SCROLL=<0–1>` (Beranda scrolled that far),
  `BAKEOFF_TABS=<n>` (Tab pressed n times through the toolkit's own key events). With `--screenshot`, that's how
  the pictures below were taken.
- `tools/headless.sh <binary> <out-dir> script|shot|a11y`: the above under Xvfb in a D-Bus session of its own
  (`a11y` dumps the AT-SPI tree; `BAKEOFF_A11Y_WAIT=<s>` if the window is slow to start).
- Build the two slices in one cargo call (`cargo build -p bakeoff-gpui -p bakeoff-slint`) or always one at a time:
  mixing the two recompiles their shared dependencies with different features each time.

## Pictures

`shots/`, all 1280×800 on the demo's snapshot, the same moment: this slice (`slint-light-id`, `slint-dark-id`, `slint-light-en-bottom`, `slint-dark-id-tab3`;
`tab3` is Tab pressed three times, the focus ring on Jadwal), Electron's own window for comparison
(`electron-light-id`, `electron-dark-id`, `electron-light-en-bottom`, taken with `scripts/demo/drive.mjs`, Linux
layout), and the two webview windows (`webview-pdf`, `webview-signin`).

## What's in it

Shared with the GPUI slice, byte-identical (`diff` the two `src/` folders: only `main.rs` differs):
`vm.rs` (the view model), `script.rs` (the hooks), `launcher.rs` + `webview.rs` (the webview windows),
`icons/` (Fluent UI System Icons, MIT, as the app draws them), `images/` (the app's and the sources' logos),
`testdata/bakeoff-sample.pdf` (made up), `tools/`. So the two slices differ only in how they draw.

- **Data:** `scripts/rust/demo-snapshot.json`, written by `scripts/rust/demo-snapshot.mjs` (the real engine
  syncing the pretend world exactly as `npm run demo` does, then `engine.snapshot()`): all 26 datasets, the
  three sources' status, the settings, the demo's clock (Thu 8 Oct 2026, 08:10:55 WIB), 70 strings copied from
  `src/core/strings` (`strings`), and Beranda's reasoning by the TS core itself (`derived`: `nowCard`,
  `todayPlan`, `attention`, `recentChanges`, attendance health, course colors, the sidebar's counts). The
  reasoning stays TS's because `crates/core` is being written by another child; `vm.rs` only lays it out.
  `cargo test -p edunex-desktop` checks the words against Electron's own window (both languages).
- **Shell:** the sidebar (app name, the six places with Electron's counts 7 / ⚠1 / 1, the term's five courses
  with their colors, the Student and Settings), the top bar (search field, bell, the data status), and the data
  status panel (Edunex and SIX: state and "last updated", with "Masuk ke …" each and "Buka bakeoff-sample.pdf").
- **Beranda:** greeting with the UTS line, the now card (live class, "Jam berubah", Tandai Hadir and Isi
  Presensi steps with the countdown bar and their buttons), Hari ini (three classes, statuses with icons),
  Besok (the Edunex-only meeting with its join button), Perlu perhatianmu, Yang berubah, Mata kuliah semester
  ini with the absence bars. Scrolls.
- **Light/dark, id/en:** every token from `src/app/styles.css` in a `Theme` global; switching is instant (as
  the design system says).
- **The transition:** the sidebar's selection highlight glides to the new place, `--duration-quick` (150 ms)
  with `--ease-out` (`cubic-bezier(0.16, 1, 0.3, 1)`), as the design system's `SlidingHighlight`. Screens
  themselves switch at once, as in Electron. (Electron's sidebar doesn't glide; the motion is the kit's.)
- **Sign-in window:** a tao + wry top-level window on a sign-in page served on 127.0.0.1 by the helper itself
  (never a real host); pressing "Masuk" stores a made-up token in localStorage, the helper reads it back by
  script as the real sign-in does, says `signed-in` and closes.
- **PDF window:** WebKitGTK's own viewer (PDF.js inside WebKitGTK 2.52) on the sample PDF, in its own top-level
  window. Both webview windows run in a helper process (`edunex-plus-webview`), so the app's process never
  maps WebKitGTK, and the window's web processes end with it: the scripted run checks the pids they had are
  gone (`web processes left: none`).

## Accessibility (checked, not assumed)

`tools/headless.sh <bin> <dir> a11y` runs the window in its own D-Bus session with AT-SPI on and dumps what a
screen reader gets (`tools/atspi-dump.py`). Slint 1.19 exposes it through AccessKit → `accesskit_unix` → AT-SPI:
173 nodes, the sidebar as a list box "Menu utama" of buttons ("Presensi 1, Perlu perhatianmu", …), each course
row, the now card as a panel ("Sekarang: Ekonomi dan Inovasi dalam Perencanaan") with its two steps and buttons
("Catat di Edunex: Presensi PL3002"), every row of Hari ini as a list item with its whole sentence
("16:00–17:50, Teknik Penyelesaian Masalah Terstruktur, KU5014, 9134, Tak bisa capai 80%, Bentrok"), the
course rows with their absences ("Jatah absen semester ini 3×. Terpakai 3×, lewat batas 1×."). Names come from
`accessible-role` / `accessible-label` on each piece; the std widgets have them built in, custom pieces need
them written (as here). Not exposed: which sidebar place is current (Electron's `aria-current`), and the
sidebar's Ctrl+n hint goes in `accessible-description`.

Keyboard: Tab / Shift+Tab walk every control (Slint's focus chain over `FocusScope`s), Enter and Space press,
the focus ring is drawn inside the control in `--focus` (2 px; a component can't draw outside its own box, so
it's the design system's `focus-ring-inset`, not the outer ring). `BAKEOFF_TABS=3 … --screenshot` shows it.

## IME and screen readers on Linux

- **IME:** Slint's winit backend turns on winit's IME for a focused `TextInput` (X11: XIM; Wayland:
  `text-input-v3`) and draws the preedit inline. The slice has no text field, so it wasn't exercised here.
- **Screen readers:** AccessKit's AT-SPI adapter, on by default (`accessibility` feature); Orca reads it. The
  tree above is the proof on this machine.

## The WYSIWYG answer editor

None exists natively. Slint has `TextInput` (one style for all its text) and `StyledText` for showing
formatted text, nothing that edits bold, lists and links. The plan stays the ADR's: the answer editor opens in a
wry webview window, as the PDF does here, loading the app's existing `RichEditor` (Tiptap) from a local page,
talking to the app over wry's IPC (`window.ipc.postMessage` one way, `evaluate_script` the other), closing with
its window. Natively it would mean writing a rich-text editor on `TextInput` pieces (weeks, and IME and
accessibility for it by hand); not worth it for one screen.

## What was hard

- Layouts put fixed-size items at the top of their row, not the middle: every icon, dot and badge needed a
  wrapper that centres it (`Icon`, `Dot`, `Mid` in `ui/app.slint`).
- Name clashes with built-in properties: a component's `row` property (every element has a grid `row`), a
  property named `text` shadowing the `text` accessible role.
- A component can't size itself from its parent (`parent.width` isn't allowed at its root), so the focus ring
  sits inside the control.
- Otherwise smooth: the `.slint` compiler's errors point at the line and suggest the fix; `@image-url` embeds
  icons at build time; the theme is one `global` with `dark ? … : …` per token; the glide is one
  `animate y { duration; easing: cubic-bezier(…) }`; `Window::take_snapshot` gives a real screenshot.

## Gaps vs Electron

Shared with the GPUI slice (data, words and scope are the same):

- Only Beranda is built; the other five places show their title. Rows don't open anything; the steps' buttons
  only log (no real host).
- No tooltips (the shortcut on each place, "Jam berubah"'s reason, a course's whole name), no hover chevron on
  rows, no "Laporkan masalah", search palette, alerts or Settings.
- Time stands still at the snapshot's moment (08:10:55): no minute tick, the countdown bar doesn't move,
  "Diperbarui 1 menit yang lalu" (Electron's picture, taken sooner after the read, says "baru saja").
- The data status panel has no ITB row and no "Perbarui sekarang"; it gains the bake-off's sign-in and PDF
  buttons instead. Popover sits at a fixed place under the status control.
- The system title bar is kept (Electron hides it and puts the window buttons in the top bar).
- Reduced motion isn't asked; the dotted underline under "Jam berubah" is a solid hairline.
- The sign-in page is a pretend page on 127.0.0.1, not Microsoft's; the PDF uses WebKitGTK's own PDF.js viewer,
  not the app's (no highlights, no "3 dari 12" box).

Slint's own:

- The focus ring is inset (see above). Slint's `ScrollView` scrollbar is its own, not Chromium's overlay one.

## Effort

| | |
| --- | --- |
| The window (this slice only) | `ui/app.slint` 1,572 + `src/main.rs` 497 = **2,069** code lines |
| Shared by both slices (byte-identical) | `vm.rs` 929 (+ 152 of tests), `script.rs` 173, `launcher.rs` 94, `webview.rs` 163 (Rust code lines, `tokei`), `scripts/rust/demo-snapshot.mjs` |
| Hours | ~1.1 h writing and fixing the window (01:30–01:45, 02:05–02:45) + ~1.0 h shared work (data export, view model, webview helper, hooks). Most of the wall clock was waiting on builds. |
| Build | first debug build ~35 min (≈410 crates, on a box shared with two other children and swapping); a rebuild of the window ~1–3 min; debug binary 150–190 MB. |

Release builds (root profile: opt-level s, fat LTO, abort, strip) were not run here: the box was swapping
(~7 GB swap, I/O pressure ~85%) with two other children's release builds holding the target dir. The commands
are above; sizes, RAM and frame times are the lead's to measure.

## Numbers seen here (debug build, Xvfb, software rendering: not the measurement)

`BAKEOFF_SCRIPT=1 BAKEOFF_FRAME_LOG=1`, debug build, Xvfb with Mesa's llvmpipe OpenGL, a box swapping hard:
`frames 347 draw mean 37.8 p50 13.5 p95 30.9 p99 76.5 max 7592 (ms)` (the max is the first frame, fonts and
images loading); `webview Pdf: … web processes left: none`, `webview SignIn: … web processes left: none`; the
whole script in 93 s (the webview windows took most of it to start on this box). Only proof that the hooks
work: the lead's release build on a real compositor is the measurement.

