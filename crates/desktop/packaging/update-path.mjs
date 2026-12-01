// The Electron → native update path, end to end on this computer, against a feed on loopback (never GitHub):
//
// 1. A release folder with the native AppImage and its update info (package.mjs's output) is served on 127.0.0.1.
// 2. alpha.41's own update plan (src/desktop/self-update.ts's createUpdater and partial-update.ts's
//    downloadPartial, loaded as they are) finds it, downloads it, checks it against latest-linux.yml and puts it
//    in place of a stand-in "installed Electron AppImage" in a temp folder, as updater.ts's AppImage step does.
//    Only the network is a stand-in: updater.ts's Electron `net` layer accepts GitHub's hosts alone, so each
//    GitHub address the plan asks for is answered from the loopback feed by the file's name.
// 3. The AppImage now in place starts (extracted, no FUSE needed) in carry-over-only mode: it carries a made-up
//    Electron data folder over, opening a session locked as Electron's safeStorage locks it (v11) with a key
//    in the Secret Service under a made-up app name, made for the run and deleted after.
//
//   node crates/desktop/packaging/update-path.mjs <release folder> [--from 0.1.0-alpha.41]
//
// Nothing of the real Electron app (its folder, its keyring entry) is read; nothing leaves loopback.
import { execFileSync } from "node:child_process";
import { createCipheriv, createHash, pbkdf2Sync, randomBytes } from "node:crypto";
import {
  chmodSync,
  copyFileSync,
  createReadStream,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const repo = path.resolve(here, "../../..");
const { createJiti } = await import(path.join(repo, "node_modules/jiti/lib/jiti.mjs"));
// Electron's own fs is node's fs outside Electron.
const jiti = createJiti(import.meta.url, { alias: { "original-fs": path.join(here, "original-fs.mjs") } });
const { createUpdater, isDownloadUrl } = await jiti.import(path.join(repo, "src/desktop/self-update.ts"));
const { downloadPartial } = await jiti.import(path.join(repo, "src/desktop/partial-update.ts"));

const release = path.resolve(process.argv[2] ?? "");
const from = process.argv.includes("--from") ? process.argv[process.argv.indexOf("--from") + 1] : "0.1.0-alpha.41";
const yml = readFileSync(path.join(release, "latest-linux.yml"), "utf8");
const version = /^version:\s*(.+)$/m.exec(yml)[1].trim();
const work = mkdtempSync(path.join(os.tmpdir(), "edunex-update-path-"));
const say = (line) => console.log(`[update-path] ${line}`);

// ---------------------------------------------------------------- the feed on loopback
let served = 0;
const server = http.createServer((request, response) => {
  const name = decodeURIComponent(new URL(request.url, "http://x").pathname.slice(1));
  const file = path.join(release, name);
  if (!/^[\w.-]+$/.test(name) || !statSync(file, { throwIfNoEntry: false })?.isFile()) return response.writeHead(404).end();
  const size = statSync(file).size;
  const range = /^bytes=(\d+)-(\d+)$/.exec(request.headers.range ?? "");
  if (range) {
    const [start, end] = [Number(range[1]), Number(range[2])];
    response.writeHead(206, { "content-length": end - start + 1, "content-range": `bytes ${start}-${end}/${size}` });
    served += end - start + 1;
    return createReadStream(file, { start, end }).pipe(response);
  }
  response.writeHead(200, { "content-length": size });
  served += size;
  createReadStream(file).pipe(response);
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const base = `http://127.0.0.1:${server.address().port}/`;
say(`feed ${base} serving ${release}`);

/** A GitHub address of this release, answered from the loopback feed by the file's name. */
function local(url) {
  if (!isDownloadUrl(url)) throw new Error(`not a GitHub download address: ${url}`);
  return base + encodeURIComponent(decodeURIComponent(url.slice(url.lastIndexOf("/") + 1)));
}
async function get(url, headers = {}) {
  const response = await fetch(local(url), { headers });
  if (!response.ok) throw new Error(`${url}: ${response.status}`);
  return response;
}

// ---------------------------------------------------------------- the installed Electron app (a stand-in)
const installed = path.join(work, "Edunex-Plus.AppImage");
writeFileSync(installed, randomBytes(4 * 1024 * 1024));
chmodSync(installed, 0o755);
say(`installed ${from} stands in at ${installed}`);

// ---------------------------------------------------------------- alpha.41's plan
const states = [];
let finished;
const done = new Promise((resolve) => (finished = resolve));
const tag = `v${version}`;
const updater = createUpdater({
  way: async () => ({ kind: "appImage", arch: "x64" }),
  notice: () => ({ version, url: `https://github.com/pablonification/edunex-plus/releases/tag/${tag}` }),
  // GitHub's API answers with the release's files at their download addresses.
  api: async () => ({
    tag_name: tag,
    draft: false,
    assets: readdirSync(release)
      .filter((name) => /^[\w.-]+$/.test(name))
      .map((name) => ({
        name,
        size: statSync(path.join(release, name)).size,
        browser_download_url: `https://github.com/pablonification/edunex-plus/releases/download/${tag}/${name}`,
      })),
  }),
  text: async (url) => (await get(url)).text(),
  patch: async (update, progress) => {
    const into = path.join(work, "patch");
    rmSync(into, { recursive: true, force: true });
    mkdirSync(into, { recursive: true });
    return downloadPartial(
      { ...update, have: installed, into, progress },
      {
        bytes: async (file) => Buffer.from(await (await get(file.url)).arrayBuffer()),
        range: async (file, start, end, onData) => onData(Buffer.from(await (await get(file.url, { range: `bytes=${start}-${end - 1}` })).arrayBuffer())),
      },
    );
  },
  download: async (file, progress) => {
    const target = path.join(work, "download", file.name);
    mkdirSync(path.dirname(target), { recursive: true });
    const bytes = Buffer.from(await (await get(file.url)).arrayBuffer());
    writeFileSync(target, bytes);
    progress(1);
    return { path: target, sha512: createHash("sha512").update(bytes).digest("base64"), size: bytes.length };
  },
  unpack: async () => {
    throw new Error("not a Mac");
  },
  // updater.ts's AppImage step, as it is: the new file put where the running one is.
  install: async (_kind, staged) => {
    const next = `${installed}.update`;
    copyFileSync(staged, next);
    chmodSync(next, 0o755);
    renameSync(next, installed);
  },
  openPage: async (url) => {
    throw new Error(`would open ${url}: the release has no file for this computer`);
  },
  send: (state) => {
    states.push(state.step);
    if (state.step === "ready" || state.step === "failed") finished(state);
  },
  log: (level, line) => say(`${level}: ${line}`),
});
await updater.download();
const state = await done;
if (state.step !== "ready") throw new Error(`the update didn't download: ${JSON.stringify(state)}`);
await updater.install();
const want = readdirSync(release).find((name) => name.endsWith("-x86_64.AppImage"));
const same =
  createHash("sha512").update(readFileSync(installed)).digest("base64") ===
  createHash("sha512")
    .update(readFileSync(path.join(release, want)))
    .digest("base64");
say(`steps ${[...new Set(states)].join(" → ")}; ${served} bytes came over loopback; installed is now ${want}: ${same}`);
if (!same) throw new Error("the installed AppImage isn't the native one");

// ---------------------------------------------------------------- its first start: the carry-over
const application = `Edunex Plus Update Path Test ${process.pid}`;
const password = randomBytes(16).toString("base64");
const secret = (code) => execFileSync("python3", ["-I", "-c", code, application, password], { encoding: "utf8" }).trim();
const SCHEMA = `import sys, gi
gi.require_version("Secret", "1")
from gi.repository import Secret
schema = Secret.Schema.new("chrome_libsecret_os_crypt_password_v2", Secret.SchemaFlags.NONE, {"application": Secret.SchemaAttributeType.STRING})
`;
secret(
  `${SCHEMA}Secret.password_store_sync(schema, {"application": sys.argv[1]}, Secret.COLLECTION_DEFAULT, "Edunex Plus update-path test (made up)", sys.argv[2], None)`,
);
try {
  const electron = path.join(work, "Edunex Plus");
  mkdirSync(path.join(electron, "v2/data/datasets"), { recursive: true });
  mkdirSync(path.join(electron, "v2/vault"), { recursive: true });
  writeFileSync(path.join(electron, "v2/data/state.json"), JSON.stringify({ format: 1, settings: { lang: "id" }, statuses: [], feeds: {} }));
  writeFileSync(
    path.join(electron, "v2/data/datasets/edunex.account.json"),
    JSON.stringify({ name: "edunex.account", value: { nim: "13599999", name: "Mahasiswa Contoh" }, fetchedAt: 1791428400000, hash: "madeup" }),
  );
  // As Chromium's os_crypt locks on Linux: "v11", AES-128-CBC, IV of spaces, the key PBKDF2-SHA1(password, "saltysalt", 1).
  const key = pbkdf2Sync(password, "saltysalt", 1, 16, "sha1");
  const cipher = createCipheriv("aes-128-cbc", key, Buffer.alloc(16, " "));
  const locked = Buffer.concat([Buffer.from("v11"), cipher.update('{"accessToken":"made.up.token"}'), cipher.final()]);
  writeFileSync(path.join(electron, "v2/vault/edunex.session.bin"), locked.toString("base64"));
  const native = path.join(work, "edunex-plus-native");
  const out = execFileSync(installed, [], {
    encoding: "utf8",
    env: {
      ...process.env,
      APPIMAGE_EXTRACT_AND_RUN: "1",
      EDUNEX_CARRY_OVER_ONLY: "1",
      EDUNEX_ELECTRON_DIR: electron,
      EDUNEX_DATA_DIR: native,
      EDUNEX_ELECTRON_KEYRING_APP: application,
    },
  });
  const carried = JSON.parse(out.trim().split("\n").at(-1));
  say(
    `first start of ${carried.version}: ${carried.files} files carried over, sessions ${JSON.stringify(carried.sessions)}, not carried ${JSON.stringify(carried.unread)}`,
  );
  const sameData =
    readFileSync(path.join(native, "datasets/edunex.account.json"), "utf8") ===
    readFileSync(path.join(electron, "v2/data/datasets/edunex.account.json"), "utf8");
  if (!sameData || carried.sessions[0] !== "edunex.session") throw new Error("the carry-over didn't bring the data and the session");
  say("the dataset is byte for byte Electron's; the session opened with the Secret Service's key");
} finally {
  secret(`${SCHEMA}Secret.password_clear_sync(schema, {"application": sys.argv[1]}, None)`);
  say(`the made-up Secret Service entry "${application}" is deleted`);
  server.close();
  rmSync(work, { recursive: true, force: true });
}
