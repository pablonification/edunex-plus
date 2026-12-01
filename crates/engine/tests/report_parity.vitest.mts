// The repo's vitest settings, with what the problem report does noted (report_parity_setup.ts) for
// tests/report_parity.rs, over the tests that build, scrub and send reports.
//   REPORT_PARITY_OUT=<file> npx vitest run --config crates/engine/tests/report_parity.vitest.mts
import path from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

process.env.TZ = "Asia/Jakarta";
const here = path.dirname(fileURLToPath(import.meta.url));

export default defineConfig({
  root: path.resolve(here, "../../.."),
  test: {
    testTimeout: 120_000,
    environment: "node",
    alias: { "original-fs": "node:fs" },
    setupFiles: [path.join(here, "report_parity_setup.ts")],
    include: [
      "test/engine/report.test.ts",
      "test/engine/report-scrub.test.ts",
      "test/engine/report-sending.test.ts",
      "test/engine/report-json-shape.test.ts",
      "test/engine/report-replay.test.ts",
      "test/engine/kept-pages-concurrent.test.ts",
      "test/engine/six-*.test.ts",
      "test/engine/not-a-student.test.ts",
    ],
  },
});
