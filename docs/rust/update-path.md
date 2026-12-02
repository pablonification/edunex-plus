# From the Electron app to the native one (Hill 7)

How a Student's installed Electron app (0.1.0-alpha.41 or any earlier alpha with its own updater) becomes the
native Rust app, and how the native app then updates itself. Read with
[ADR 0019](../adr/0019-native-rust-desktop.md), [ADR 0008](../adr/0008-download-only-what-changed.md) (chunk maps)
and [ADR 0003](../adr/0003-mac-keychain-helper.md) (the Mac keychain helper).

## One feed for both apps

The native packages are named and described exactly as electron-builder names and describes the Electron app's
(`crates/desktop/packaging/package.mjs`), and published the same way, so one release serves both:

| System | File the updater takes | Its update info | Chunk map |
| --- | --- | --- | --- |
| Linux (AppImage) | `Edunex-Plus-<v>-x86_64.AppImage` | `latest-linux.yml` | `…AppImage.chunks.json` |
| Windows | `Edunex-Plus-Setup-<v>.exe` (NSIS, `packaging/installer.nsi`) | `latest.yml` | `…exe.chunks.json` |
| macOS | `Edunex-Plus-<v>-<arch>-mac.zip` (one `Edunex Plus.app`, bundle id `id.edunexplus.desktop`) | `latest-mac.yml` | none yet: the whole zip |
| Linux (.deb) | doesn't update itself (as in Electron): the release page opens | | |

Each `latest*.yml` lists the file's sha512 and size; `scripts/chunk-maps.mjs` (the release's own script) adds the
chunk maps. Both updaters check the file against that sha512 before anything is put in place.

## What a Student sees

1. **The Electron app finds the release** as it finds any (GitHub's API, `src/engine/updates.ts`): a version above
   its own. The native release is numbered above every Electron alpha (`0.2.0-alpha.N`).
2. **It downloads its file** from the release, by its usual rules (`src/desktop/self-update.ts`): the name for this
   computer, the sha512 in `latest*.yml`, only what changed when a chunk map lines up (it won't, the first time:
   an AppImage or installer that used to hold Chromium shares almost no chunks with the native one, so the whole
   file comes, ≤ 15 MB instead of ~95–126 MB).
3. **It puts it in place** as it always does, with "Perbarui otomatis" while the Student is away or on "Mulai ulang
   untuk memperbarui":
   - AppImage: the native AppImage replaces the one at `$APPIMAGE` and opens once Electron has quit.
   - Windows: the native installer runs as `--updated /S --force-run`. It installs into the same folder
     (`%LOCALAPPDATA%\Programs\edunex-plus`), removes Chromium's files there, keeps the program's name
     (`Edunex Plus.exe`, so the Start menu and desktop shortcuts keep working), rewrites the same uninstall entry
     (electron-builder's GUID for `id.edunexplus.desktop`), registers `edunex-plus://`, keeps a copy of itself for
     the next update's chunks (`%LOCALAPPDATA%\edunex-plus-updater\installer.exe`, where Electron's was), and
     opens the app.
   - macOS: Electron unpacks the zip, checks it holds one app with this bundle id at this version, and swaps it in
     once it has quit (`MAC_SWAP_SCRIPT`).
4. **The native app's first start carries the Electron app's data over** (`crates/desktop/src/os/legacy.rs`,
   called from `os::app::start` before the window):
   - Every file under Electron's `v2/data/` is copied, byte for byte, into the native data folder
     (`~/.local/share/edunex-plus-native`, `%APPDATA%\edunex-plus-native`, `~/Library/Application Support/edunex-plus-native`):
     the same JSON and `{ name, value, fetchedAt, hash }` files (ADR 0019), so Beranda draws the Student's data
     before anything is read. Nothing already in the native folder is overwritten; temporary files are left out.
   - `downloaded-files/` comes too, so a file downloaded before opens from Downloads again.
   - Each saved session (`v2/vault/<name>.bin`) is opened as Electron's `safeStorage` locked it and put in the
     OS keyring under the service `edunex-plus`:
     - **Linux**: `v11`, AES-128-CBC under PBKDF2-HMAC-SHA1 of the password Chromium keeps in the Secret Service
       (schema `chrome_libsecret_os_crypt_password_v2`, `application` = `Edunex Plus`); `v10` with Chromium's
       fixed password where there was no keyring.
     - **Windows**: `v10`, AES-256-GCM under the key in Electron's `Local State` (`os_crypt.encrypted_key`), which
       DPAPI unlocks for the same Windows user without a prompt.
     - **macOS**: sessions are sealed with the keychain helper's key (`k1:`, AES-256-GCM bound to the name). The
       native `.app` carries the helper exactly as committed, and the helper answers only an app signed as
       `id.edunexplus.desktop` with the project's certificate: a release signed as the Electron app was gets the key
       without macOS asking. A session from before the helper (`v10`) needs the "Edunex Plus Safe Storage" password,
       which this build doesn't ask for: it's named instead (below).
   - A marker (`carried-over.json`) makes it run once. The Electron folder is left as it was: going back to the
     Electron app still works.
5. **A session that can't come over** is named in the marker with why (`keyring-locked`, `no-key`, `unreadable`,
   `not-saved`), and `os::app::start` hands the list to the window (`Started.unread`), which shows one sign-in
   screen saying why. Words proposed for `src/core/strings` (the `copywriting` skill decides):
   - `carryOver.signIn.title`: "Masuk sekali lagi" / "Sign in once more"
   - `carryOver.signIn.keyringLocked`: "Edunex Plus versi baru tak bisa membuka sesimu karena keyring komputer ini
     terkunci. Datamu sudah pindah; masuk sekali lagi untuk melanjutkan." / "The new Edunex Plus couldn't open
     your session because this computer's keyring is locked. Your data has moved over; sign in once more to go on."
   - `carryOver.signIn.noKey`: "Kunci sesimu tak ada di komputer ini, jadi kamu perlu masuk lagi. Datamu sudah
     pindah." / "Your session's key isn't on this computer, so you need to sign in again. Your data has moved over."

## The native app updating itself (N → N+1)

`crates/desktop/src/os/update.rs`, started in the background after the window (`os::app::update_in_background`),
put in place as the app quits (`os::app::install_on_quit`):

- Reads the same `latest*.yml` from the release (or `EDUNEX_UPDATE_FEED` when that's a loopback address: tests).
  Redirects are followed only to GitHub's download hosts (or, for a loopback feed, only within it).
- When the release has a chunk map and this computer has the running AppImage (or the last installer), it cuts
  that file exactly as `src/desktop/chunks.ts` does (ported, and checked against it), downloads only the missing
  chunks as HTTP ranges (each checked by its sha256), and puts the new file together; then checks its sha512.
  Anything off, or more than 70% to download, and the whole file comes instead, checked the same way.
- AppImage: replaced in place, opened after quit. Windows: the installer, silent. macOS: the zip unpacked with
  `ditto` and swapped in after quit.

### How small N → N+1 is: measured, and what that means

Two release builds a single changed string apart (`0.2.0-alpha.0` and `0.2.0-alpha.1`, packaged by
`package.mjs`, 2026-12-02):

| What an update downloads | Bytes | Share |
| --- | ---: | ---: |
| The whole AppImage | 14,182,904 | 100% |
| Only what changed, by the chunk maps (ADR 0008) | 10,125,283 would come, so the whole file does | 71.4% |
| zstd `--patch-from` of the old AppImage | 8,700,126 | 61% |
| zstd `--patch-from` of the old **program file** (`edunex-plus`, 27.1 MB unpacked) | **63,756** | 0.4% |

The chunk maps can't help here, unlike Electron's: there, Chromium (85% of the file) is the same bytes from one
release to the next. The native app is one program built with fat LTO and one codegen unit, and a one-string
change moves 66.6% of its chunks (`edunex-plus`: 18.0 of 27.1 MB differ; the webview helper: 0%), and the
AppImage packs it compressed, so nearly every block differs. A binary diff of the program file is 150 times
smaller than the AppImage. So:

- **Windows and macOS** install the app as files: an update should ship `<program>.patch-from-<N>.zst` per
  recent N, listed in `latest*.yml` with its sha512, applied to the installed program and checked against the new
  program's sha512 (the whole installer stays the fallback). This is what Velopack's deltas are (zstd/bsdiff per
  file inside its package); Velopack itself would bring a second feed (`releases.*.json`, `.nupkg`) beside the
  `latest*.yml` the Electron app reads, and its own installer, which doesn't take over the Electron app's folder.
  Recommended: our own patch files in the one feed. Not built yet.
- **Linux AppImage**: a patched program can't be packed back into an AppImage on the Student's computer (no
  `mksquashfs` there), so it stays the whole file, 13.5 MiB. The chunk maps stay in the feed (they cost 11 kB
  and help whenever only the viewer page or the helper changes).
- The `.deb` doesn't update itself (as with Electron).

## What was tested here (Linux, 2026-12-02)

- `cargo test -p edunex-desktop --test os`: the carry-over from a made-up Electron folder in a temp dir (datasets
  byte for byte, `v11` and `v10` sessions, one from another computer named `unreadable`, a locked keyring naming
  every `v11`, the second start doing nothing); the Mac helper's `k1:` and Windows' `v10` opened with test keys;
  an AppImage updating from a feed on loopback, downloading only what changed (made-up bytes), then the whole
  file without a map; a tampered file refused; a redirect off the feed refused.
- `-- --ignored`: the Secret Service path with a made-up app name's entry (made, read, deleted); the chunker
  against `src/desktop/chunks.ts` (the same cuts and sha256s); the two real AppImages above (whole file, as measured).
- `node crates/desktop/packaging/update-path.mjs <release folder>`: alpha.41's own update plan
  (`src/desktop/self-update.ts`'s `createUpdater` and `partial-update.ts`, loaded as they are) found
  `0.2.0-alpha.0` on a loopback feed, downloaded the native AppImage (14,194,640 bytes over loopback: the file and
  its update info), checked it against `latest-linux.yml` and put it where the "installed" AppImage was. That
  AppImage then started (extracted, `EDUNEX_CARRY_OVER_ONLY=1`) and carried a made-up Electron folder over: the
  dataset byte for byte, a `v11` session opened with a Secret Service key made for the run under a made-up app
  name and deleted after. Only the network was a stand-in: `updater.ts`'s Electron `net` layer accepts GitHub's
  hosts alone, so each GitHub address the plan asked for was answered from the loopback feed by file name.
- The packaged AppImage starts the app (`--demo --screenshot`, Xvfb): Beranda as the window draws it.

Not tested on this machine: Windows' and macOS's installers (built by the `package` job in `rust.yml`), DPAPI and
the keychain helper against a real Electron install, the NSIS installer taking over the Electron app's folder,
and the uninstall entry's GUID (computed as electron-builder does it, `package.mjs`'s `electronBuilderGuid`,
unchecked against a real install).

Before a release: `crates/desktop/Cargo.toml`'s `version` must be the release's (`0.0.0` today), since the native
updater compares the feed's version with `CARGO_PKG_VERSION`.
