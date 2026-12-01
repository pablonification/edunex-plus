// The Electron baseline for Hill 2 (RAM) and Hill 3 (cold start), on the demo's made-up data, under the same
// headless Wayland compositor the Rust app is measured in (WAYLAND_DISPLAY, 1280×800):
//
//   WAYLAND_DISPLAY=wayland-1 sg render -c "node bench/ram/electron.mjs [--cold-runs 5] [--idle-long 600]"
//
// RAM is PSS + SwapPss summed over the whole process tree (bench/ram/tree.mjs), at four points: 60 s idle on
// Beranda; after visiting every sidebar screen; after opening and closing a PDF and a .docx in the app's own
// viewer; and after a long idle (10 minutes by default). Cold start: process start to the window drawing the
// saved data, median of N fresh launches. Prints one JSON line.
import { createRequire } from "node:module";
import path from "node:path";
import { parseArgs } from "node:util";
import JSZip from "jszip";
import { _electron } from "playwright-core";
import { treeMemory } from "./tree.mjs";

const { values } = parseArgs({ options: { "cold-runs": { type: "string", default: "5" }, "idle-long": { type: "string", default: "600" } } });
const root = path.resolve(import.meta.dirname, "..", "..");
const electronBinary = createRequire(import.meta.url)("electron");
const main = path.join(root, "dist/desktop/demo-main.cjs");
const SIZE = { width: 1280, height: 800 };
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

async function launch(extraEnv = {}) {
  const env = { ...process.env, EDUNEX_DEMO: "signed-in", ...extraEnv };
  delete env.ELECTRON_RUN_AS_NODE;
  const started = performance.now();
  const app = await _electron.launch({ executablePath: electronBinary, args: ["--ozone-platform=wayland", main], env, timeout: 180_000 });
  const page = await app.firstWindow({ timeout: 180_000 });
  await page.waitForFunction(() => (document.getElementById("root")?.children.length ?? 0) > 0, null, { timeout: 180_000, polling: 16 });
  const firstFrameMs = performance.now() - started;
  await app.evaluate(({ BrowserWindow }, size) => BrowserWindow.getAllWindows()[0].setContentSize(size.width, size.height), SIZE);
  return { app, page, firstFrameMs, pid: app.process().pid };
}

/** A small, real .docx (one paragraph), made here so the demo has a Word file to open. */
async function sampleDocx() {
  const zip = new JSZip();
  zip.file(
    "[Content_Types].xml",
    '<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>',
  );
  zip.file(
    "_rels/.rels",
    '<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>',
  );
  zip.file(
    "word/document.xml",
    '<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Template Bab I: Pendahuluan, latar belakang, rumusan masalah.</w:t></w:r></w:p></w:body></w:document>',
  );
  return (await zip.generateAsync({ type: "nodebuffer" })).toString("base64");
}

const out = { what: "electron-demo", when: new Date().toISOString(), size: SIZE };

// Cold start: fresh launches, saved data already on disk from the demo's own setup.
const cold = [];
for (let i = 0; i < Number(values["cold-runs"]); i++) {
  const { app, firstFrameMs } = await launch();
  cold.push(Math.round(firstFrameMs));
  await app.close();
  await wait(2000);
}
out.coldStartMs = { runs: cold, median: [...cold].sort((a, b) => a - b)[Math.floor(cold.length / 2)] };

// RAM, one long session.
const { app, page, pid } = await launch({ EDUNEX_DEMO_EDIT: "1" });
await wait(60_000);
out.idle60 = treeMemory(pid).mib;

const labels = (await page.locator("aside nav button").allInnerTexts()).map((t) => t.split("\n")[0]);
/** By position, after Escape, so a popup the demo opens by itself can't stop the tour. */
const nav = async (label) => {
  await page.keyboard.press("Escape");
  const index = labels.findIndex((l) => l.startsWith(label));
  await page.locator("aside nav button").nth(Math.max(0, index)).click({ timeout: 20_000 });
  await wait(2500);
};
for (const label of labels) await nav(label);
await nav(labels[0]);
out.tour = { screens: labels, mib: treeMemory(pid).mib };

// A .docx beside the demo's PDF on Tugas 01 Bab I, then open and close each in the app's viewer.
const docx = await sampleDocx();
await app
  .evaluate((_e, base64) => {
    const world = globalThis.__edunexPlusDemoWorld;
    const url = "https://edunexfixture.blob.core.windows.net/edunex/fixture-template-bab1";
    world.putFile(url, Uint8Array.from(Buffer.from(base64, "base64")));
    const brief = "https://edunexfixture.blob.core.windows.net/edunex/fixture-brief-v2";
    world.edunex.editTask(117001, {
      files: [
        { name: "brief-v2.pdf", file: brief },
        { name: "template-bab-1.docx", file: url },
      ],
    });
  }, docx)
  .catch((error) => {
    out.docxNote = `couldn't add a .docx: ${String(error).split("\n")[0]}`;
  });
await nav("Tugas");
await page
  .getByRole("radio", { name: /^Selesai/ })
  .or(page.getByRole("tab", { name: /^Selesai/ }))
  .or(page.getByRole("button", { name: /^Selesai/ }))
  .first()
  .click();
await page.waitForTimeout(2000);
await page
  .getByText(/Tugas 01/)
  .first()
  .click();
await wait(3000);
const opened = [];
for (const name of ["brief-v2.pdf", "template-bab-1.docx"]) {
  const button = page.locator(`button[aria-label*="${name}"]`).first();
  if ((await button.count()) === 0) continue;
  await button.click();
  await wait(5000);
  await page.keyboard.press("Escape");
  await wait(3000);
  opened.push(name);
}
out.files = { opened, mib: treeMemory(pid).mib };

await wait(Number(values["idle-long"]) * 1000);
const last = treeMemory(pid);
out.idleLong = { seconds: Number(values["idle-long"]), mib: last.mib, processes: last.processes.map((p) => `${p.name}:${p.mib.toFixed(1)}`) };
await app.close();
console.log(JSON.stringify(out));
