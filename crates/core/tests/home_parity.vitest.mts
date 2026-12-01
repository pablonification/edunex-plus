// The repo's vitest settings, with every call to Beranda's reasoning noted (home_parity_setup.ts) for
// tests/home_parity.rs, over the tests that reason with it: the core's, the tray's, the phone's and Beranda's own.
//   HOME_PARITY_OUT=<file> npx vitest run --config crates/core/tests/home_parity.vitest.mts
import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

process.env.TZ = "Asia/Jakarta";
const here = path.dirname(fileURLToPath(import.meta.url));

export default defineConfig({
  root: path.resolve(here, "../../.."),
  test: {
    testTimeout: 120_000,
    // A busy machine: fewer workers, so none times out starting.
    maxWorkers: 2,
    environment: "node",
    alias: { "original-fs": "node:fs" },
    setupFiles: [path.join(here, "home_parity_setup.ts")],
    include: [
      "test/engine/needs.test.ts",
      "test/engine/home-answers.test.ts",
      "test/engine/snooze-logic.test.ts",
      "test/engine/done-logic.test.ts",
      "test/engine/task-edits.test.ts",
      "test/desktop/tray-menu.test.ts",
      "test/mobile/home-problems.test.ts",
      "test/mobile/widget-model.test.ts",
      "test/app/home.test.tsx",
    ],
  },
});
