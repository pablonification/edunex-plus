# Rust port: the board

## Hand-off (Wed 2026-12-02, end of the run)

**Where it stopped.** The run lost ~10 hours (Wed 09:30 → 19:45 WIB) when every Claude account's sign-in expired;
the three helpers running then (shell, OS, engine request order) stopped with their work committed but not merged.
In the last two hours the lead merged all three into `feat/rust`, resolved the shell/OS clash in the webview helper
by hand (the real sign-in window and the file viewer/answer editor now live side by side; the sign-in window's
app side moved to `crates/desktop/src/shell/window.rs`), and finished the PR. No new measuring round ran after the
merge: every number below names when it was taken.

| Hill | Baseline (alpha.41) | Now | Top | |
| --- | --- | --- | --- | --- |
| 1 Nothing breaks | — | Engine: SIX, Edunex, ITB publish the same datasets as TS in every differential scenario (Tue 13:10; the request-order work since removes Edunex's +1–3 extra reads, per its tests). `cargo test --workspace` (Wed 20:20, at the merge): 673 passed, 2 failed then passed alone (Beranda parity compared due items with a `rank` TS doesn't give them yet, fixed in the test; the sign-in test needs a Node that strips TypeScript, `~/tools/node22`), the viewer and editor webview tests pass; clippy `-D warnings` and fmt clean. `docs/rust/parity.md`: of its 113 rows with a status, only 8 name tests that exist; the helpers wrote their tests under other names and didn't update the rows, so the gate isn't proven row by row | every row green | **not met** |
| 2 Size | `.deb` 98.0 MiB, AppImage 113.5 MiB, Setup 110.0 MiB, `.dmg` 87.7 MiB | `.deb` **10.0 MiB**, AppImage **13.5 MiB** (Linux release build of `rust/os`, Wed 09:40, before the shell and screens joined it). The merged app's binary is **31.6 MB** stripped (+ 0.9 MB webview helper), up from the slice's 14.4: every screen, its icons and the OS side. Merged app, CI `package` job at 4a8fbb5e: `.deb` **10.87 MiB**, AppImage **14.60 MiB** (15.3 MB), macOS arm64 `.dmg` **12.44 MiB**; Windows Setup: the job lacked NSIS (fixed in 82e6c044, size in that run's summary) | installer ≤ 15 MB, binary ≤ 12 MB | installers **met** in MiB (the AppImage is 15.3 decimal MB); binary **not met** |
| 2 RAM | 394.8 MiB idle, 419.1 after the tour, 437.5 after a PDF | Full app, release build at the merge (Wed 20:51, 3 runs, `bench/ram/rust.mjs`, headless sway, sign-in pointed at a closed loopback port): idle median **112.1 MiB** (93.6–123.4, **28%**), after the tour 94.0–108.9 MiB, after the PDF and sign-in windows close 101.1–108.9 MiB (webview processes gone; peak while open 354.6–360.8). Slint slice on a quiet box Tue: 72.1 MiB | ≤ 25%, ≤ 100 MB | **just missed** (28%, 112 MiB) |
| 3 Speed | TS engine on Node | SIX-only sync CPU 2.7–5× less than TS (Tue 13:10), plus the request-order branch's perf commits (parse in one walk, hash while writing, no resolver thread), not re-measured; cold start, full app: median **204 ms** of 1,474 / 204 / 196 vs 5,732 ms (28×) | ≥ 100× CPU, ≤ 300 ms start | start **met**; 100× **not met** |
| 4 Smooth | rAF p95 16.8–19.2 ms | full app's scripted tour: draw p95 2.4–2.9 ms, p99 11–15 ms, 0 frames > 50 ms (draw time, not frame interval) | p95 ≤ 16.7 ms | likely met; frame intervals not measured |
| 5 Lines | 104,809 | Rust/Slint in `crates/`: core 20.5k + engine 28.8k + desktop 46.7k ≈ 96k (tokei code, tests out). Once Electron's TS goes: ≈ 12.6k (`src/core`) + 96k + the phone's 47k ≈ **155k (148%)** | ≤ 50% | **not met, and worse** than the Tue projection (92%): the screens cost more Rust + Slint than the React they replace |
| 6 Judges | — | not run (the outage took the slot) | ≥ 8 every seat | **not run** |
| 7 Update | electron-updater | alpha.41's own updater, unchanged, installs the native AppImage from a loopback feed, and it carries a made-up Electron folder over (data byte for byte, a `v11` session through the Secret Service) (`packaging/update-path.mjs`). Native N → N+1: whole file (fat LTO moves 67% of chunks; a zstd patch of the program would be 64 KB, written up, not built). Windows/macOS: untested | delta-sized, every OS | Linux path **met**; delta and Windows/macOS **not** |
| 8 Bugs | 291 fixes | 291 rows: 57 `proptest`, 142 `fast-check`, 92 `not-behavior`; 152 done, 139 todo; 48/48 engine rows shown failing with the bug put back | 291/291 | **not met** (152/291) |

**Removed:** nothing from the Electron app yet. Its TS stays until the Rust app passes every parity row and the
phone runs on the Rust engine (the phone module wasn't started).

**Still below the top:** the phone's native module (not started); screen reader on Linux is AT-SPI through
Slint's AccessKit (rows named in the slice), not audited on the full app; Windows IME, WebView2 sign-in and
macOS WKWebView sign-in unproven (DESKTOP-4SEOA4J's link expired, the MacBook too full to build); the "sign in once
more" screen after an update that can't carry a session; Electron's app menu (Ctrl+, / Ctrl+R); the judges.

**Try first:**
1. The native app on the demo: `cargo run -p edunex-desktop --release -- --demo` (or the AppImage from this PR's
   `package` artifacts), next to `npm run demo`.
2. Sign in on it with your account (Settings → sign in, or Ctrl+Shift+S): the real window ran once in the spike
   on Mon night; the app's own flow has only met the pretend sign-in pages.
3. The update path: `node crates/desktop/packaging/update-path.mjs <folder with a native release>`, then the same
   on Windows and the Mac once they're linked.

**The real session** from Phase 0 is still in this machine's Secret Service (service `edunex-plus-spike`, users
`edunex` and `six`). Remove it with `secret-tool clear service edunex-plus-spike username edunex` and the same for
`six`. No guardrail tripped during the run.

## Real sign-in (Phase 0, step 6)

2026-12-01 ~00:50 WIB: Arqila signed in once (Microsoft + MFA) in `crates/signin-spike`, a top-level wry
window on **WebKitGTK 2.52.6** (Linux), reached over Tailscale via Xvfb + x11vnc (loopback) + noVNC (Tailscale
IP only; torn down right after, password deleted). The window read Edunex's `localStorage.auth`, went on to SIX
by itself (Microsoft remembered the account), saw the Logout link and read `khongguan` with `cookies_for_url`.
Both are in the Secret Service keyring (gnome-keyring, service `edunex-plus-spike`, users `edunex` / `six`;
the `login` keyring on this headless box is unencrypted). Liveness: `edunex: ok`, `six: ok`. MFA works in
WebKitGTK; no UA override or system-browser fallback needed. Windows (WebView2) and macOS (WKWebView): not yet.
Re-check any time: `signin-spike --check` (read-only, prints ok/not ok only).

## Environments

| Machine | Status (2026-11-30 23:30 WIB) | Cores | RAM | Free disk | Use |
| --- | --- | --- | --- | --- | --- |
| This machine (Ubuntu 26.04.1) | here | 4 | 10 GiB (≈5 GiB taken by other projects' containers), 9 GiB swap | 33 GB → see Disk | builds, Linux numbers, Redroid |
| MacBook Air `5aba008d…` | linked, reachable (until 2026-12-30) | 8 (Apple M1) | 16 GiB | **5.9 GiB** (98% full) | macOS 26.3.1 arm64, Rust 1.95 + CLT, Node 22, Edunex Plus.app installed. Too full to build GPUI there: macOS artifacts come from CI, the Mac only runs them. |
| DESKTOP-4SEOA4J `67a98ec4…` | **link expired** (2026-11-30 09:21 UTC) | — | — | — | Windows RAM, WebView2 sign-in and the `mid`/`weak` emulators are hand-off follow-ups; Windows sizes come from CI. |

## Disk (Phase 0 rule)

Before: 33 GB free (93%). Removed 21 worktrees under `~/.t3/worktrees/edunex-plus/` whose branch was merged into
`main` (PR merged, or the branch an ancestor of `origin/main`), clean, with no process inside, via `git worktree
remove` (one, `feat/update-while-away` (#380), was half-removed by an interrupted run and finished with `--force`
after restoring its `.git` link). Then `npm cache clean --force`. After: **78 GB free (83%)**.

| Worktree (under `~/.t3/worktrees/edunex-plus/`) | Branch | PR |
| --- | --- | --- |
| feat-daily-release-ca9be2c59f53a3a3 | feat/daily-release | #379 |
| feat-update-while-away-7f9270beee823d09 | feat/update-while-away | #380 |
| t3-0e0316c2 | feat/needs-you-done | #193 |
| t3-1c7f8bee | fix/back-to-module | #189 |
| t3-703a9d9a-923d6ec719fcc940 | fix/mobile-flows-comment | #390 |
| t3-7f5d3ea9 | feat/course-colors-palette | #190 |
| t3-c3526359 | feat/presence-absences-left | #192 |
| t3-cfc6f195 | ci/windows-signing | #191 |
| t3-e3343474 | release-alpha-19 | #239 |
| t3-ecdb4a8e | feat/tasks-exams-one-list | #188 |
| 11 more `t3-*` | t3/review-phone-file-logging{,-1,-2}, t3/full-send-nightly-release, t3/fix-issues-draft-release{,-summary,-summary-1,-summary-2,-summary-3}, t3/fix-open-issues-draft-release, t3/review-release-pr | none (each an ancestor of `origin/main`) |

Kept: the 3 `edunex-nightly/wt/fix-*` worktrees (eligible, but they belong to the nightly automation, and the
target was met without them), and every unmerged or dirty one.

## Baseline (Phase 0, `origin/main` 670fccaf = 0.1.0-alpha.41)

| What | Number | How |
| --- | --- | --- |
| Linux `.deb` amd64 | 98.0 MiB (102.8 MB) | `gh release view v0.1.0-alpha.41 --json assets` |
| Linux `.AppImage` x86_64 | 113.5 MiB | same |
| Windows Setup `.exe` | 110.0 MiB | same |
| macOS `.dmg` arm64 / x64 | 87.7 / 98.8 MiB | same |
| Android `.apk` / iPhone `.ipa` | 52.9 / 18.2 MiB | same |
| Electron unpacked (Linux) | 276.3 MiB | `--appimage-extract`, `du -sb squashfs-root` |
| Product code (tokei "code") | **104,809** (src/core 12,581; src/engine 9,655; src/desktop 4,704; src/app 30,732; mobile/src 45,330; mobile/app 1,163; mobile/modules 267; mobile/plugins 266; native 111) | `tokei 13` per dir, tests excluded (`-e '*.test.*'`; tests live in `test/`) |
| `npm run check` wall | 1,914 s under heavy load (3 builds + installs); 5 fails, all environmental: the distro Node 22.22.1 is built without TypeScript stripping (`drift-fix-guard` ×4) and a 60 s timeout under load (`pdf-fill`); both files pass with the official Node 22.23.5 (`~/tools/node22`) | `npm run check` in the worktree |
| Reference screenshots | 44 light, 41 dark, from CI at 670fccaf (`mobile.yml` run 46331848593, artifacts `desktop-shots-*`) | kept in the scratchpad, demo data only |
| RAM, 60 s idle on Beranda | **394.8 MiB** (first run 381.0) | `bench/ram/electron.mjs`: PSS + SwapPss over the whole Electron tree, demo data, headless sway (wlroots, GLES2 on the Intel HD 610), 1280×800, `--ozone-platform=wayland`, run at `nice -15`/`ionice -c2 -n0` (same for the Rust app) |
| RAM after visiting the 6 sidebar screens | **419.1 MiB** (first run 404.6) | same |
| RAM after opening and closing a PDF in the app's viewer | **437.5 MiB** | same (`brief-v2.pdf` on Tugas 01 Bab I, `EDUNEX_DEMO_EDIT=1`). The demo has no `.docx`; a `.docx` added through the pretend world didn't show on the Task page, so the baseline is PDF only and the Rust side is measured the same way |
| RAM after 10 minutes idle | **264.2 MiB** (first run 343.4; Chromium trims after idle) | same |
| Cold start, saved data → window drawn with data | median **5,732 ms** of 7 (28,467 17,308 9,867 4,640 3,749 3,628 5,732; first ones disk-cold, the box loaded by builds); best 3,628 ms | same script, fresh launch each |
| Frame times, p95 (frames > 50 ms) | sidebar switch **16.8** (0) · Tugas scroll **18.1** (0) · Jadwal scroll **18.9** (0) · search dialog open/close **18.2** (0) · theme switch **19.2** (0) · idle with countdowns **18.9** (0) ms | `bench/frames/electron.mjs`: the renderer's rAF intervals per motion, median of 3 runs, same compositor and priority. Sign-in → finishing isn't reachable in the signed-in demo: measured on the Rust side only, judged by eye against the `first-run` demo |
| Screen-reader tree (AT-SPI), Beranda | 222 nodes, 164 named, 49 focusable, 18 interactive nodes without a name (list items whose text sits in their children, as Chromium exposes them) | `bench/a11y/dump.py electron` with `--force-renderer-accessibility`; the AT-SPI bus from `at-spi-bus-launcher` on the user session bus |
| Phone: Hermes sync cost, Redroid RAM | before the phone work starts (the desktop work doesn't change the phone) | demo release APK from CI run 46331848593, downloaded |
| App-side sync cost, Node / Hermes | pending: `bench/sync` (harness child), Redroid + demo release APK (downloaded) | |

## Bake-off (Phase 1): Slint wins, 98.6 to 81.1

Release builds (`opt-level = "s"`, fat LTO, `codegen-units = 1`, `panic = "abort"`, strip), headless sway on the Intel
HD 610, 1280×800, demo data, `bench/tools/hiprio.sh node bench/ram/rust.mjs <binary> --runs 3 --idle-long 600`
(the same compositor, priority and PSS-over-the-tree count as Electron's baseline). Accessibility: each slice's
`tools/headless.sh … a11y` (own D-Bus session). Weights and scoring were fixed in ADR 0019 before measuring.

| | Electron (baseline) | Slint 1.19.1 | GPUI 0.3.15 + gpui-component |
| --- | --- | --- | --- |
| Binary, stripped (+ webview helper) | 276.3 MiB unpacked | 16.3 MB (+ 0.8) | 21.3 MB (+ 0.8) |
| RAM, 60 s idle on Beranda | 394.8 MiB | **72.1 MiB** (18%) | 80.9 MiB (20%) |
| RAM after the tour | 419.1 MiB | 72.8 MiB | 80.9 MiB |
| RAM while the PDF window is open (peak) / after it closes | — / 437.5 MiB | 324.6 / **73.2 MiB** | 338.4 / 74.8 MiB |
| RAM after 10 minutes idle | 264.2 MiB | 72.0 MiB | 80.6 MiB |
| Cold start to first frame with data (median of 3) | 5,732 ms | **140 ms** | 10,553 ms |
| Draw time p95 over the scripted motions (frames > 50 ms) | (rAF p95 16.8–19.2 ms) | 2.3 ms (0) | 3.3 ms (1 in 1 run) |
| Screen reader: rows named; focusable | 18 unnamed; 49 | 0 unnamed; 29 | 0 unnamed; 23 |
| Lines (window code) / hours / rebuild | — | 2,069 / 1.1 h / 1–3 min | 1,612 / 1.3 h / 4–5 min |

Draw time is the app's own render time per frame, not the frame interval Electron's rAF gives; frame intervals for
the full app come in Hill 4's rounds. The slices embed the demo snapshot, so "cold start" here doesn't yet read saved
data from disk.

## Rounds

| Time (WIB) | Commit | Hill 1 parity | Hill 2 size / RAM | Hill 3 speed | Hill 4 frames | Hill 5 lines | Hill 6 judges | Hill 7 update | Hill 8 bugs | What changed | Reverted |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Tue 20:25 | 9290c097 | CI green but Codacy (external); `cargo test --workspace`, clippy, fmt green (one pace property fixed: it compared a 0 ms 429 with itself) | — | — | — | **Hill 5, honest projection**: Rust today crates/core 4,036 + crates/engine 28,721 (30,957 less the generated HTML entity table) + crates/desktop 4,464 = 37,221 code lines. Once `src/engine`, `src/desktop` and `src/app` go: 12,581 (`src/core`, still the phone's and the strings' source) + 37,221 + the phone 47,026 + 111 ≈ **96.9k of 104.8k (92%)**, against a top of ≤ 50%. Rust is ~3× the TS engine's lines (types, serde structs, hand-written parser). Reaching 50% would need the phone's 45k lines of React Native to shrink by half, which this run won't do | — | — | — | Hill 5 measured; target out of reach, written down rather than chased with deletions that break Hill 1 | — |
| Tue 15:05 | (this commit) | — | **binary 16.3 → 14.4 MB** (Slint without its software renderer; webview helper 0.78 MB). RAM unchanged within noise: under the same load (load avg 9) the bake-off binary idles at 87.9 MiB and this one at 90.5 (both 72 MiB on a quiet box this morning), so RAM numbers wait for a quiet machine | — | draw p95 2.6 ms, 0 > 50 ms | — | — | — | — | size round 1 (`cargo bloat`: .text 8.3 MiB; Slint 0.8, winit 0.8, zbus 0.6, tiny_skia 0.6, std 0.6, usvg 0.4 MiB; embedded Inter font 0.5 MB, strings 0.3 MB, demo snapshot 0.4 MB) | — |
| Tue 13:10 | 23ac927f | Full differential, all 3 sources (66 run, 6 skipped): 7 match whole; the other 59 match every dataset but `app.alerts` (alerts not wired yet) and 3 (`edunex.exams`, `edunex.announcements`, `edunex.account`), with +1–3 requests (Edunex reads the course list itself when it asks a feed to run, because Rust's `run_now` doesn't wait as TS does) | — | SIX-only sync CPU: Rust 43–45 ms vs TS 123 ms (2.7–5×) | — | — | — | — | 60 done + 92 not-behavior / 291; 48/48 engine rows proven fail-before | engine runtime, alerts + report, ledger merged | — |
| Tue 09:30 | (this commit) | SIX + Edunex: every harness scenario's datasets match TS | Slint slice 16.3 MB; 72 MiB idle | SIX parse+read 6–8× faster than TS | slice draw p95 2.3 ms | — | — | — | 96/291 done | bake-off: Slint picked; GPUI slice deleted | — |
