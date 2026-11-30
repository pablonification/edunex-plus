# Rust port: the board

## Where things stand

Phase 0 (Mon 2026-11-30 23:20 WIB →). Worktree `feat/rust` at `/home/pabs/coding/edunex-plus-rust` from
`origin/main` 670fccaf (0.1.0-alpha.41). Toolchain: rustc/cargo 1.100.1. Shared target dir
`/home/pabs/.cache/edunex-rust-target`.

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

Removed worktrees (merged into `main`, clean, no open files), via `git worktree remove`: see the list below once done.

## Rounds

| Time (WIB) | Commit | Hill 1 parity | Hill 2 size / RAM | Hill 3 speed | Hill 4 frames | Hill 5 lines | Hill 6 judges | Hill 7 update | Hill 8 bugs | What changed | Reverted |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
