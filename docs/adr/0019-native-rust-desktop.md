# 19. A native Rust desktop on a Rust engine the phone shares

Status: proposed (2026-12-01), on `feat/rust`. Numbered 0019 because 0016–0018 were already taken.

## Context

The Electron desktop downloads at 87–113 MB per OS, idles at Chromium's multi-process RAM, and the phone
runs every byte of parsing, checking and diffing on Hermes without a JIT. Arqila asked for a Rust port that
keeps every feature, every word and every motion, and is lighter, faster where the app controls the time, and
half the code. [0001](0001-v2-engine-and-shell.md) stays the contract: saved data first, send and draw less,
independent feeds, per-source status, explicit-only writes, the security baseline. The human pace on SIX (2 s;
3.5 s on the catalog; one request at a time per host; the 429 pause) is a guardrail, not a cost to cut.

## Decision

- **No Tauri.** The desktop draws natively with **GPUI or Slint**, picked by a measured bake-off (below).
  Office files, PDFs and the answer editor open in a **wry webview only while in use**, as its own top-level
  window, and close with it.
- **Sign-in** is a wry top-level window on a throwaway session, as in Electron: Edunex's `localStorage.auth`
  by script, SIX's `khongguan` by `cookies_for_url` once a Logout link shows. Proven with Microsoft MFA on
  WebKitGTK 2.52 on 2026-12-01 (`crates/signin-spike`, see `docs/rust/board.md`). Sessions live in the OS
  keyring (`keyring` crate: Secret Service, Keychain, Credential Manager), which replaces `native/` (0003)
  once the update path below reads the old vault.
- **Crates** (one Cargo workspace at the repository root):
  - `crates/core`: models (serde, the same JSON as `src/core/models`), insights, dates, strings data.
  - `crates/engine`: transport, pace, clock, scheduler, store, sources (Edunex, SIX, ITB), alerts, report.
  - `crates/desktop`: the app (windows, tray, menus, notifications, single instance, update).
  - `crates/mobile-ffi`: the UniFFI layer the Expo app's native module loads (Android `.so`, iOS static lib).
  - `crates/pretend` (dev only): what tests need from `test/pretend` on the Rust side.
- **Async model: threads and blocking I/O, no tokio.** Each host's pace line (`Line`) admits requests the way
  `src/engine/http/pace.ts` does (SIX and the catalog one at a time with their gaps; Edunex's API two at once);
  feeds are timers on one scheduler thread; HTTP is `ureq` over rustls. Measured 2026-12-01: a stripped hello
  doing one HTTPS GET is 1.61 MB with `ureq` 3 + rustls and 2.08 MB with `reqwest` 0.12 + `tokio`, so threads +
  `ureq` save 0.47 MB and keep the pace easy to prove.
- **JSON is written with `edunex_core::json::to_string`**, never `serde_json::to_string`: JS writes a whole
  number as `1`, not `1.0`, and saved hashes depend on it (serde_json's `float_roundtrip` is on).
- **Error kinds** are the bridge's, by the same names: `Offline`, `Unauthorized`, `VendorChanged`, `Rejected`,
  `Failed`, `ActionNeeded`, `ReadOnly` (`src/core/contract.ts`).
- **Saved data is unchanged.** Datasets keep their JSON shape and `{ name, value, fetchedAt, hash }` file
  format, with the same `hashOf` (sorted keys, cyrb53, base 36), so an Electron install's saved data opens
  in the Rust app as is, and the differential harness can compare the two byte for byte after normalising.
- **The write wall.** `crates/engine`'s transport has a cargo feature `real-writes`, off in every build but a
  CI packaging job. Without it, any request to a real host that isn't a `GET` or one of the read-only `POST`s
  listed in `crates/engine/src/http/reads.rs` (none today: the TS engine reads with GET only) is refused before
  it leaves; in practice every non-loopback write is refused. `tests/write_wall.rs` proves it.
- **Strings stay single-sourced in `src/core/strings`** (the `copywriting` skill works there). A build step,
  `scripts/rust/strings.mjs`, writes them as `crates/core/strings.json` (generated, checked in, and a test
  fails when it's stale); Rust embeds that file. Placeholders and plural forms keep their meaning.
- **Parity is proven by a differential harness**, not by reading code: the TS engine and the Rust engine
  read the same pretend world (`test/pretend` served over loopback HTTP, with control endpoints for its clock
  and builders), and every dataset they publish must match as normalised JSON for every scenario in
  `docs/scenarios.md` and every fixture in `test/fixtures`.
- **Every bug ever fixed is a property test** listed in `docs/rust/bugs.toml`; `bugs_ledger.rs` fails when a
  fix has no row or a row names a missing test.
- **TS goes only when** its Rust replacement passes the harness **and** the phone runs on it.

## Bake-off (GPUI vs Slint)

The same slice in both: the shell (sidebar, top bar, both sources' status), Beranda on the demo snapshot,
light/dark, id/en, one transition, the sign-in window opened from the app, a PDF in an on-demand wry window.
Weights, written before measuring: RAM 30, binary size 15, smoothness 20, accessibility (AT-SPI names rows;
keyboard) 15, effort (lines and hours for the slice; a path to a WYSIWYG answer editor) 20. Scoring, also fixed
before measuring: per criterion the better toolkit gets the full weight and the other gets weight × better/worse
(lower is better for RAM, bytes, frame time, lines and hours; for accessibility, named rows and keyboard reach,
higher is better). Release builds, headless sway on the Intel GPU, 1280×800, demo data, 3 runs, median. Numbers and the
pick: `docs/rust/board.md`. The loser's code is deleted.

## Consequences

- One engine for desktop and phone; the phone's JS bundle loses what the native module replaces.
- The desktop no longer ships Chromium; webviews exist only while a file or the editor is open.
- GPUI has no released screen-reader support yet; if it wins, that is a known gap written in the PR.
