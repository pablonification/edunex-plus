import { createRequire } from "node:module";
import path from "node:path";
import { _electron } from "playwright-core";

const root = path.resolve(import.meta.dirname, "..", "..");
const electronBinary = createRequire(import.meta.url)("electron");
const env = { ...process.env, EDUNEX_DEMO: "signed-in" };
delete env.ELECTRON_RUN_AS_NODE;
const app = await _electron.launch({
  executablePath: electronBinary,
  args: ["--ozone-platform=wayland", path.join(root, "dist/desktop/demo-main.cjs")],
  env,
  timeout: 180000,
});
const page = await app.firstWindow({ timeout: 180000 });
await page.waitForFunction(() => (document.getElementById("root")?.children.length ?? 0) > 0, null, { timeout: 180000 });
await page.waitForTimeout(3000);
console.log("sidebar:", await page.locator("aside nav button").allInnerTexts());
console.log("links with file-ish names:", (await page.locator("a, button").allInnerTexts()).filter((t) => /pdf|docx|modul|materi/i.test(t)).slice(0, 15));
await app.close();
