// The repo's vitest settings, with what Edunex's TypeScript readers are given noted (edunex_parity_setup.ts) for
// tests/edunex_parity.rs, over the tests that read Edunex.
//   EDUNEX_PARITY_OUT=<file> npx vitest run --config crates/engine/tests/edunex_parity.vitest.mts
import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

process.env.TZ = "Asia/Jakarta";
const here = path.dirname(fileURLToPath(import.meta.url));

export default defineConfig({
  root: path.resolve(here, "../../.."),
  test: {
    testTimeout: 60_000,
    environment: "node",
    alias: { "original-fs": "node:fs" },
    setupFiles: [path.join(here, "edunex_parity_setup.ts")],
    include: [
      "test/engine/tasks.test.ts",
      "test/engine/tasks-hand-in.test.ts",
      "test/engine/tasks-guard.test.ts",
      "test/engine/task-threads.test.ts",
      "test/engine/task-changes.test.ts",
      "test/engine/task-edits.test.ts",
      "test/engine/edunex-*.test.ts",
      "test/engine/answer-html.test.ts",
      "test/engine/course-page.test.ts",
      "test/engine/not-a-student.test.ts",
      "test/engine/network-sign-in.test.ts",
      "test/engine/todo.test.ts",
    ],
  },
});
