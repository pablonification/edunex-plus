// The native app's webview page (src/viewer, ADR 0019): the app's file viewers and answer editor, built into
// dist/viewer, which the webview helper (crates/desktop/src/webview.rs) serves over its own `edunex:` protocol.
//
//   npx vite build --config src/viewer/vite.config.ts
import fs from "node:fs";
import path from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";
import { PDFJS_DATA } from "../../scripts/third-party-notices.mjs";

const repo = path.resolve(__dirname, "../..");
const outDir = path.join(repo, "dist/viewer");

/** pdf.js's data files (fonts a PDF names, character maps, image decoders), beside the page as the app's window has them. */
function pdfjsAssets(): Plugin {
  const source = path.join(repo, "node_modules/pdfjs-dist");
  return {
    name: "pdfjs-assets",
    writeBundle() {
      for (const file of PDFJS_DATA) fs.cpSync(path.join(source, file), path.join(outDir, "pdfjs", file), { recursive: true });
    },
  };
}

export default defineConfig({
  root: __dirname,
  base: "./",
  plugins: [react(), tailwindcss(), pdfjsAssets()],
  // WebKitGTK, WebView2 and WKWebView all run modules; no polyfill for preloading them.
  build: { outDir, emptyOutDir: true, target: "safari16", sourcemap: false, modulePreload: { polyfill: false } },
});
