import path from "node:path";
import { defineConfig } from "vite";

// Kilas's workbench (src/recap/dev): the recap page with made-up students, for looking at every chapter.
// `npm run recap:dev` serves it on 127.0.0.1; `npm run recap:build` writes it to dist/recap. It is never part
// of the app: the window and the phone app take the page from src/recap, without src/recap/dev.
export default defineConfig({
  root: path.resolve(__dirname, "src/recap/dev"),
  base: "./",
  server: { host: "127.0.0.1", port: 5183, strictPort: true },
  build: { outDir: path.resolve(__dirname, "dist/recap"), emptyOutDir: true, target: "chrome140", sourcemap: false, modulePreload: { polyfill: false } },
});
