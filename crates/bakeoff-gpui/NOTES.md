# bakeoff-gpui

The UI bake-off's GPUI slice (ADR 0019): Edunex Plus's shell and Beranda on the demo's snapshot, drawn with
Zed's GPUI. Its twin is `crates/bakeoff-slint`; the lead measures both and deletes the loser.

## Toolkit (pinned)

- `gpui-kit` from `https://github.com/longbridge/gpui-component` at **`8bf19770d5adcb804061a920e523416caff2ce7a`**
  (2026-12-01), features `gpui-pre component assets x11`. gpui-component now ships as "GPUI Kit" (gpui-kit,
  gpui-component, gpui-base) and no longer takes GPUI from Zed's git: it pins **`gpui-pre` = 0.3.15** (with
  `gpui-pre-platform` = 0.3.15), the snapshots of Zed's `gpui` crates published on crates.io, exactly (`=`).
  That pair is the pin; bumping one means bumping both.
- Licences: GPUI (Zed's crates) Apache-2.0; gpui-component Apache-2.0. No copyleft.
- Not used: gpui-component's `gpui-webview` (wry 0.57, a child view inside the GPUI window). The slice's
  webview windows are top-level windows of their own (below), with wry 0.58 like `crates/signin-spike`.

## Run

```sh
. ~/.cargo/env
export CARGO_TARGET_DIR=/home/pabs/.cache/edunex-rust-target CARGO_BUILD_JOBS=3
cargo run -p bakeoff-gpui                           # dev (both binaries build; the webview helper sits beside it)
cargo build -p bakeoff-gpui --release               # release: root profile (opt-level s, fat LTO, abort, strip)
$CARGO_TARGET_DIR/release/bakeoff-gpui              # needs $CARGO_TARGET_DIR/release/bakeoff-gpui-webview beside it
xvfb-run -a -s "-screen 0 1280x800x24" <binary>     # no display: Vulkan through Mesa's lavapipe works under Xvfb
```

Keys: Ctrl+1–6 the sidebar's places (as Electron), Tab / Shift+Tab through every control (gpui-component's
`Root` binds them), Enter / Space presses, Ctrl+Shift+T light/dark, Ctrl+Shift+L Bahasa Indonesia/English,
Ctrl+Shift+S the sign-in window, Ctrl+Shift+P the PDF. The data status ("Diperbarui 1 menit yang lalu", top right)
opens a panel with each source and the same two windows as buttons.

## Measurement hooks

Shared with the Slint slice (`src/script.rs`, byte-identical):

- `BAKEOFF_FRAME_LOG=1`: `frame <n> draw <ms> gap <ms>` on stderr for every frame, and a summary at exit.
  GPUI: from the root view's `render` to a probe painted last in the tree (render, layout, prepaint and paint;
  not the GPU submit). It also turns on GPUI's own `ZED_MEASUREMENTS=1`, so each frame prints GPUI's
  `frame duration: …` too, which is draw **and present**.
- `BAKEOFF_SCRIPT=1`: plays `script::steps()` and exits (the same steps as the Slint slice; see there).
- `--screenshot <file.png>`: GPUI can't read its own window back, so the X server takes it (ffmpeg's
  `x11grab` of the window at 0,0, 2.5 s after start; X11 / Xvfb only).

- Where it starts: `BAKEOFF_THEME=dark`, `BAKEOFF_LANG=en`, `BAKEOFF_SCROLL=<0–1>` (Beranda scrolled that far),
  `BAKEOFF_TABS=<n>` (Tab pressed n times through the toolkit's own key events). With `--screenshot`, that's how
  the pictures below were taken.
- `tools/headless.sh <binary> <out-dir> script|shot|a11y`: the above under Xvfb in a D-Bus session of its own
  (`a11y` dumps the AT-SPI tree; `BAKEOFF_A11Y_WAIT=<s>` if the window is slow to start).
- Build the two slices in one cargo call (`cargo build -p bakeoff-gpui -p bakeoff-slint`) or always one at a time:
  mixing the two recompiles their shared dependencies with different features each time.

## Pictures

`shots/`, all 1280×800 on the demo's snapshot, the same moment: this slice (`gpui-light-id`, `gpui-dark-id`, `gpui-light-en-bottom`, `gpui-light-id-tab3`;
`tab3` is Tab pressed three times, the focus ring on Jadwal), Electron's own window for comparison
(`electron-light-id`, `electron-dark-id`, `electron-light-en-bottom`, taken with `scripts/demo/drive.mjs`, Linux
layout), and the two webview windows (`webview-pdf`, `webview-signin`).

## What's in it

Shared with the Slint slice, byte-identical (`diff` the two `src/` folders: only `main.rs` differs):
`vm.rs` (the view model), `script.rs` (the hooks), `launcher.rs` + `webview.rs` (the webview windows),
`icons/` (Fluent UI System Icons, MIT, as the app draws them), `images/` (the app's and the sources' logos),
`testdata/bakeoff-sample.pdf` (made up), `tools/`. So the two slices differ only in how they draw.

- **Data:** `scripts/rust/demo-snapshot.json`, written by `scripts/rust/demo-snapshot.mjs` (the real engine
  syncing the pretend world exactly as `npm run demo` does, then `engine.snapshot()`): all 26 datasets, the
  three sources' status, the settings, the demo's clock (Thu 8 Oct 2026, 08:10:55 WIB), 70 strings copied from
  `src/core/strings` (`strings`), and Beranda's reasoning by the TS core itself (`derived`: `nowCard`,
  `todayPlan`, `attention`, `recentChanges`, attendance health, course colors, the sidebar's counts). The
  reasoning stays TS's because `crates/core` is being written by another child; `vm.rs` only lays it out.
  `cargo test -p bakeoff-gpui` checks the words against Electron's own window (both languages).
- **Shell:** the sidebar (app name, the six places with Electron's counts 7 / ⚠1 / 1, the term's five courses
  with their colors, the Student and Settings), the top bar (search field, bell, the data status), and the data
  status panel (Edunex and SIX: state and "last updated", with "Masuk ke …" each and "Buka bakeoff-sample.pdf").
- **Beranda:** greeting with the UTS line, the now card (live class, "Jam berubah", Tandai Hadir and Isi
  Presensi steps with the countdown bar and their buttons), Hari ini (three classes, statuses with icons),
  Besok (the Edunex-only meeting with its join button), Perlu perhatianmu, Yang berubah, Mata kuliah semester
  ini with the absence bars. Scrolls.
- **Light/dark, id/en:** every token from `src/app/styles.css` in a `Tokens` struct; switching is instant (as
  the design system says).
- **The transition:** the sidebar's selection highlight glides to the new place, `--duration-quick` (150 ms)
  with `--ease-out` (`cubic-bezier(0.16, 1, 0.3, 1)`), as the design system's `SlidingHighlight`. Screens
  themselves switch at once, as in Electron. (Electron's sidebar doesn't glide; the motion is the kit's.)
- **Sign-in window:** a tao + wry top-level window on a sign-in page served on 127.0.0.1 by the helper itself
  (never a real host); pressing "Masuk" stores a made-up token in localStorage, the helper reads it back by
  script as the real sign-in does, says `signed-in` and closes.
- **PDF window:** WebKitGTK's own viewer (PDF.js inside WebKitGTK 2.52) on the sample PDF, in its own top-level
  window. Both webview windows run in a helper process (`bakeoff-gpui-webview`), so the app's process never
  maps WebKitGTK, and the window's web processes end with it: the scripted run checks the pids they had are
  gone (`web processes left: none`).

## Accessibility (checked, not assumed)

`tools/headless.sh <bin> <dir> a11y` runs the window in its own D-Bus session with AT-SPI on and dumps what a
screen reader gets (`tools/atspi-dump.py`). GPUI (gpui-pre 0.3.15) exposes it through AccessKit →
`accesskit_unix` → AT-SPI: 45 nodes, all named, nothing else (GPUI reports only elements given an id and a role):
the sidebar as a list "Menu utama" of buttons ("Presensi 1, Perlu perhatianmu", …), the course buttons, the top
bar's three, the greeting as a heading, the now card as a panel with its two steps and buttons ("Catat di
Edunex: Presensi PL3002"), each row of Hari ini as a list item with its whole sentence, Perlu perhatianmu,
Yang berubah, and the course rows with their absences ("Jatah absen semester ini 3×. Terpakai 3×, lewat batas
1×."). Each name is written by hand (`.role()`, `.aria_label()`); `aria_selected` marks the current place (Slint
has no equivalent set here). The section titles aren't headings (not given a role).

Keyboard: Tab / Shift+Tab walk every control (gpui-component's `Root` binds them to GPUI's `focus_next` /
`focus_prev` over `.tab_stop(true)` elements), Enter and Space press (each control handles them itself, `pressable` in
`main.rs`), the focus ring is a 2 px `--focus` border shown on keyboard focus
only (`focus_visible`), outside the content like Electron's. `BAKEOFF_TABS=3 … --screenshot` shows it on Jadwal.

## IME and screen readers on Linux

- **IME:** GPUI's Linux platform speaks XIM on X11 (the `xim` crate) and `text-input-v3` on Wayland, through
  its `InputHandler` (Zed's editor uses it for CJK input). gpui-component's `Input` implements it. The slice has
  no text field, so it wasn't exercised here.
- **Screen readers:** new at this snapshot: GPUI has AccessKit (`.role()`, `.aria_label()`, `on_a11y_action`),
  wired to AT-SPI through `accesskit_unix` in `gpui-pre-linux` (X11 and Wayland windows). Only elements with an
  id **and** a role are reported; `text!` ids follow their source line, so text built in a loop needs its own
  id. ADR 0019's "GPUI has no released screen-reader support yet" is out of date for this pin.

## The WYSIWYG answer editor

None exists natively. gpui-component has a multi-line `Input` (plain text, a code editor underneath: ropey,
syntax highlighting) and `TextView` to show Markdown/HTML; nothing edits bold, lists and links. The plan stays
the ADR's: the answer editor opens in a wry webview window, as the PDF does here, loading the app's existing
`RichEditor` (Tiptap) from a local page, talking over wry's IPC, closing with its window. (gpui-component's
`gpui-webview` can also put a wry view *inside* a GPUI window, through X11 on Linux; a separate window avoids
that and keeps WebKitGTK out of the app's process.) Natively: a rich-text model on top of `Input`'s
`InputHandler` (weeks; IME and accessibility for it by hand).

## What was hard

- The first build: about 690 crates for the dependency tree (gpui-kit pulls wgpu, naga, cosmic-text, zbus,
  ashpd…); on this loaded 4-core box with a saturated disk, an hour of wall clock, and a debug binary of 320 MB
  that takes a minute or two just to page in. Every edit of `main.rs` costs 4–5 minutes to relink. Slint's
  tree was about 410 crates, its debug binary 150 MB.
- The text: GPUI's ".SystemUIFont" is IBM Plex Sans on Linux (Zed's bundled font), not the desktop's. Not
  installed here, it fell back to a face with no bold, so every semibold title came out regular. The slice asks
  fontconfig for the desktop's sans-serif (DejaVu Sans, which Electron and Slint use) and asks for Bold where
  the design says 600 (CSS and Slint fall back to Bold by themselves; GPUI to Regular).
- The focus ring: a spread `BoxShadow` fills a control that has no background; it's a border instead.
- Keyboard pressing: written per control (`pressable` in `main.rs`: focusable, tab stop, role, name, Enter/Space).
- No screenshot API: GPUI can't read back its window; `--screenshot` asks X11 (ffmpeg `x11grab`).
- Otherwise pleasant once built: Tailwind-like builder methods map 1:1 to the React classes, `with_animation`
  does the glide in a few lines, AccessKit roles and names sit next to the styles.

## Gaps vs Electron

Shared with the Slint slice (data, words and scope are the same):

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

GPUI's own:

- No scrollbar is drawn (plain `overflow_y_scroll`; gpui-component's scrollbar wasn't wired in).
- Text is laid out by cosmic-text: line heights and kerning differ from Chromium's by a pixel here and there.

## Effort

| | |
| --- | --- |
| The window (this slice only) | `src/main.rs` **1,612** code lines (no separate markup) |
| Shared by both slices (byte-identical) | `vm.rs` 929 (+ 152 of tests), `script.rs` 173, `launcher.rs` 94, `webview.rs` 163 (Rust code lines, `tokei`), `scripts/rust/demo-snapshot.mjs` |
| Hours | ~1.3 h writing and fixing the window (01:48–02:00, 02:40–03:00, 03:05–04:10) + the same ~1.0 h shared work. Most of the wall clock was waiting on builds. |
| Build | first debug build ~1 h wall clock (≈690 crates); a rebuild of the window 4–5 min (mostly linking); debug binary 320 MB. |

Release builds (root profile: opt-level s, fat LTO, abort, strip) were not run here: the box was swapping
(~7 GB swap, I/O pressure ~85%) with two other children's release builds holding the target dir. The commands
are above; sizes, RAM and frame times are the lead's to measure.

## Numbers seen here (debug build, Xvfb, software rendering: not the measurement)

`BAKEOFF_SCRIPT=1 BAKEOFF_FRAME_LOG=1`, debug build, Xvfb with Mesa's lavapipe Vulkan, a box swapping hard:
`frames 167 draw mean 13.8 p50 13.3 p95 37.0 p99 40.0 max 244.5 (ms)` (render → paint; GPUI's own
`frame duration` lines alongside, 166 of them, include present); the script in 54 s. (Slint drew 347 frames for the
same steps; why they differ wasn't looked into.) The PDF window's
second web process ended after the then 3 s wait (`web processes left: [one pid]`), and was gone a moment later;
the wait is 10 s now, so the line says leaks, not load. Only proof that the hooks work: the lead's release build
on a real compositor is the measurement.

