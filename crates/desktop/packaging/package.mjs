// The native app's installers (ADR 0019, docs/rust/update-path.md), named and described exactly as
// electron-builder names and describes the Electron app's, so the Electron app's own updater
// (src/desktop/self-update.ts) takes them, and the Rust app's (crates/desktop/src/os/update.rs) too:
//
//   linux    Edunex-Plus-<v>-x86_64.AppImage, edunex-plus_<v>_amd64.deb, latest-linux.yml (+ chunk maps)
//   windows  Edunex-Plus-Setup-<v>.exe (NSIS, installer.nsi), latest.yml (+ chunk maps)
//   mac      Edunex-Plus-<v>-<arch>-mac.zip, Edunex-Plus-<v>-<arch>.dmg, latest-mac.yml
//
// No packager crate: cargo-packager's AppImage bundles every library the binaries link (WebKitGTK's ~70 MB
// for the webview helper) and its NSIS installer doesn't take over the Electron app's folder and arguments;
// Velopack's feed is its own, not the latest*.yml an installed Electron app reads. See update-path.md.
//
//   node crates/desktop/packaging/package.mjs linux|windows|mac --version <v> --bin <release dir> --out <dir>
//        [--viewer dist/viewer] [--runtime <AppImage type-2 runtime>] [--arch x64|arm64]
//
// Writes nothing anywhere but --out; never uploads.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, copyFileSync, cpSync, createReadStream, mkdirSync, readdirSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, "../../..");

function args(argv) {
  const [os, ...rest] = argv;
  const options = { os, arch: process.arch === "arm64" ? "arm64" : "x64", viewer: path.join(repo, "dist/viewer") };
  for (let i = 0; i < rest.length; i += 2) options[rest[i].replace(/^--/, "")] = rest[i + 1];
  for (const needed of ["version", "bin", "out"]) if (!options[needed]) throw new Error(`--${needed} is needed`);
  return options;
}

const sha512 = (file) =>
  new Promise((resolve, reject) => {
    const hash = createHash("sha512");
    createReadStream(file)
      .on("data", (d) => hash.update(d))
      .on("end", () => resolve(hash.digest("base64")))
      .on("error", reject);
  });

/** electron-builder's latest*.yml for `files` (the first is the one `path:` names). */
async function updateInfo(out, name, version, files) {
  const lines = [`version: ${version}`, "files:"];
  const listed = [];
  for (const file of files) {
    const at = path.join(out, file);
    const entry = { name: file, sha512: await sha512(at), size: statSync(at).size };
    listed.push(entry);
    lines.push(`  - url: ${file}`, `    sha512: ${entry.sha512}`, `    size: ${entry.size}`);
  }
  lines.push(`path: ${listed[0].name}`, `sha512: ${listed[0].sha512}`, `releaseDate: '${new Date().toISOString()}'`, "");
  writeFileSync(path.join(out, name), lines.join("\n"));
}

/** The chunk maps (ADR 0008), by the release's own script, so both apps download only what changed. */
async function chunkMaps(out) {
  const { chunkMapsIn } = await import(pathToFileURL(path.join(repo, "scripts/chunk-maps.mjs")).href);
  await chunkMapsIn(out);
}

const run = (command, argv, options = {}) => execFileSync(command, argv, { stdio: "inherit", ...options });

async function linux(o) {
  const debArch = o.arch === "arm64" ? "arm64" : "amd64";
  const imageArch = o.arch === "arm64" ? "arm64" : "x86_64";
  const work = path.join(o.out, `.work-linux-${o.arch}`);
  rmSync(work, { recursive: true, force: true });
  mkdirSync(o.out, { recursive: true });

  // The AppImage: the AppDir squashed (zstd, as electron-builder's newer tools pack theirs) behind the type-2 runtime.
  const appdir = path.join(work, "AppDir");
  mkdirSync(path.join(appdir, "usr/bin"), { recursive: true });
  mkdirSync(path.join(appdir, "usr/share/edunex-plus"), { recursive: true });
  for (const bin of ["edunex-plus", "edunex-plus-webview"]) copyFileSync(path.join(o.bin, bin), path.join(appdir, "usr/bin", bin));
  cpSync(o.viewer, path.join(appdir, "usr/share/edunex-plus/viewer"), { recursive: true });
  copyFileSync(path.join(here, "AppRun"), path.join(appdir, "AppRun"));
  chmodSync(path.join(appdir, "AppRun"), 0o755);
  copyFileSync(path.join(here, "edunex-plus.desktop"), path.join(appdir, "edunex-plus.desktop"));
  copyFileSync(path.join(repo, "assets/icon.png"), path.join(appdir, "edunex-plus.png"));
  const appImage = `Edunex-Plus-${o.version}-${imageArch}.AppImage`;
  // Whatever the build machine's umask, the packages hold 0755 programs and folders and 0644 files.
  run("chmod", ["-R", "u=rwX,go=rX", appdir]);
  if (o.runtime) {
    const squash = path.join(work, "app.squashfs");
    run("mksquashfs", [appdir, squash, "-root-owned", "-noappend", "-comp", "zstd", "-Xcompression-level", "19", "-quiet"]);
    const image = path.join(o.out, appImage);
    writeFileSync(image, Buffer.concat([readFileSync(o.runtime), readFileSync(squash)]));
    chmodSync(image, 0o755);
  } else console.warn("no --runtime: no AppImage");

  // The .deb: the same package name as the Electron app's, so installing it replaces that one.
  const root = path.join(work, "deb");
  const lib = path.join(root, "usr/lib/edunex-plus");
  mkdirSync(lib, { recursive: true });
  for (const bin of ["edunex-plus", "edunex-plus-webview"]) copyFileSync(path.join(o.bin, bin), path.join(lib, bin));
  cpSync(o.viewer, path.join(lib, "viewer"), { recursive: true });
  mkdirSync(path.join(root, "usr/bin"), { recursive: true });
  symlinkSync("../lib/edunex-plus/edunex-plus", path.join(root, "usr/bin/edunex-plus"));
  mkdirSync(path.join(root, "usr/share/applications"), { recursive: true });
  copyFileSync(path.join(here, "edunex-plus.desktop"), path.join(root, "usr/share/applications/edunex-plus.desktop"));
  mkdirSync(path.join(root, "usr/share/pixmaps"), { recursive: true });
  copyFileSync(path.join(repo, "assets/icon.png"), path.join(root, "usr/share/pixmaps/edunex-plus.png"));
  mkdirSync(path.join(root, "DEBIAN"), { recursive: true });
  const installed = Math.ceil(
    Number(
      execFileSync("du", ["-sk", path.join(root, "usr")])
        .toString()
        .split(/\s/)[0],
    ),
  );
  writeFileSync(
    path.join(root, "DEBIAN/control"),
    [
      "Package: edunex-plus",
      `Version: ${o.version}`,
      `Architecture: ${debArch}`,
      "Maintainer: Edunex Plus contributors <https://github.com/pablonification/edunex-plus>",
      `Installed-Size: ${installed}`,
      // The window draws itself (Slint, OpenGL); WebKitGTK only for the file viewer, the editor and sign-in.
      "Depends: libwebkit2gtk-4.1-0, libgtk-3-0, libxkbcommon0, libxkbcommon-x11-0, libfontconfig1, libfreetype6, libgl1, libegl1, libdbus-1-3, libsecret-1-0, xdg-utils",
      "Section: education",
      "Priority: optional",
      "Homepage: https://github.com/pablonification/edunex-plus",
      "Description: Edunex and SIX in one calm desktop app",
      " Unofficial desktop app for ITB students: Edunex and SIX in one place.",
      "",
    ].join("\n"),
  );
  writeFileSync(
    path.join(root, "DEBIAN/postinst"),
    "#!/bin/sh\nset -e\n# edunex-plus:// opens the app.\ncommand -v update-desktop-database >/dev/null && update-desktop-database -q /usr/share/applications || true\n",
  );
  chmodSync(path.join(root, "DEBIAN/postinst"), 0o755);
  run("chmod", ["-R", "u=rwX,go=rX", root]);
  const deb = `edunex-plus_${o.version}_${debArch}.deb`;
  run("fakeroot", ["dpkg-deb", "-Zxz", "-z9", "--build", root, path.join(o.out, deb)]);

  if (o.runtime) {
    await updateInfo(o.out, o.arch === "arm64" ? "latest-linux-arm64.yml" : "latest-linux.yml", o.version, [appImage]);
    await chunkMaps(o.out);
  }
  rmSync(work, { recursive: true, force: true });
}

/** electron-builder's uninstall entry GUID: UUID v5 of the appId in its own namespace (builder-util-runtime). */
function electronBuilderGuid(appId) {
  const namespace = Buffer.from("50e065bc313411e69bab38c9862bdaf3", "hex");
  const hash = createHash("sha1").update(namespace).update(appId).digest();
  hash[6] = (hash[6] & 0x0f) | 0x50;
  hash[8] = (hash[8] & 0x3f) | 0x80;
  const hex = hash.subarray(0, 16).toString("hex");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

async function windows(o) {
  const stage = path.join(o.out, ".work-windows");
  rmSync(stage, { recursive: true, force: true });
  mkdirSync(stage, { recursive: true });
  // The Electron app's name for its program, so its shortcuts keep opening the app.
  copyFileSync(path.join(o.bin, "edunex-plus.exe"), path.join(stage, "Edunex Plus.exe"));
  copyFileSync(path.join(o.bin, "edunex-plus-webview.exe"), path.join(stage, "Edunex Plus-webview.exe"));
  copyFileSync(path.join(repo, "assets/icon.ico"), path.join(stage, "icon.ico"));
  cpSync(o.viewer, path.join(stage, "viewer"), { recursive: true });
  const installer = o.arch === "arm64" ? `Edunex-Plus-${o.version}-arm64.exe` : `Edunex-Plus-Setup-${o.version}.exe`;
  run(o.makensis ?? "makensis", [
    `/DVERSION=${o.version}`,
    `/DSTAGE=${stage}`,
    `/DOUT=${path.join(o.out, installer)}`,
    `/DGUID=${electronBuilderGuid("id.edunexplus.desktop")}`,
    path.join(here, "installer.nsi"),
  ]);
  await updateInfo(o.out, o.arch === "arm64" ? "latest-win-arm64.yml" : "latest.yml", o.version, [installer]);
  await chunkMaps(o.out);
  rmSync(stage, { recursive: true, force: true });
}

async function mac(o) {
  const work = path.join(o.out, ".work-mac");
  rmSync(work, { recursive: true, force: true });
  const app = path.join(work, "Edunex Plus.app");
  const contents = path.join(app, "Contents");
  for (const dir of ["MacOS", "Resources", "Helpers"]) mkdirSync(path.join(contents, dir), { recursive: true });
  for (const bin of ["edunex-plus", "edunex-plus-webview"]) copyFileSync(path.join(o.bin, bin), path.join(contents, "MacOS", bin));
  cpSync(o.viewer, path.join(contents, "Resources/viewer"), { recursive: true });
  copyFileSync(path.join(repo, "assets/icon.icns"), path.join(contents, "Resources/icon.icns"));
  writeFileSync(path.join(contents, "Info.plist"), readFileSync(path.join(here, "Info.plist"), "utf8").replaceAll("@VERSION@", o.version));
  // The keychain helper as it was committed (ADR 0003): the same build, so macOS never asks again.
  copyFileSync(path.join(repo, "native/mac-keychain/edunex-plus-keychain"), path.join(contents, "Helpers/Edunex Plus Keychain"));
  chmodSync(path.join(contents, "Helpers/Edunex Plus Keychain"), 0o755);
  // Ad-hoc here; a release signs it with the project's certificate (scripts/package-sign.mjs), helper left as is.
  run("codesign", ["--force", "--sign", "-", path.join(contents, "MacOS/edunex-plus-webview")]);
  run("codesign", ["--force", "--sign", "-", app]);
  const zip = `Edunex-Plus-${o.version}-${o.arch}-mac.zip`;
  run("ditto", ["-c", "-k", "--keepParent", app, path.join(o.out, zip)]);
  run("hdiutil", [
    "create",
    "-volname",
    `Edunex Plus ${o.version}`,
    "-srcfolder",
    app,
    "-ov",
    "-format",
    "ULFO",
    path.join(o.out, `Edunex-Plus-${o.version}-${o.arch}.dmg`),
  ]);
  await updateInfo(o.out, "latest-mac.yml", o.version, [zip]);
  rmSync(work, { recursive: true, force: true });
}

const o = args(process.argv.slice(2));
o.out = path.resolve(o.out);
o.bin = path.resolve(o.bin);
o.viewer = path.resolve(o.viewer);
await { linux, windows, mac }[o.os](o);
for (const file of readdirSync(o.out).sort()) {
  const size = statSync(path.join(o.out, file)).size;
  console.log(`${file}\t${size}\t${(size / 1048576).toFixed(2)} MiB`);
}
