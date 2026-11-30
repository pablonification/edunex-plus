// The repo's vitest settings, with every SIX reader call noted (six_parity_setup.ts) for tests/six_parity.rs,
// over the tests that read SIX's pages.
//   SIX_PARITY_OUT=<file> npx vitest run --config crates/engine/tests/six_parity.vitest.mts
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
    setupFiles: [path.join(here, "six_parity_setup.ts")],
    include: [
      "test/engine/six-*.test.ts",
      "test/engine/check-in.test.ts",
      "test/engine/not-a-student.test.ts",
      "test/engine/network-sign-in.test.ts",
      "test/engine/report-scrub.test.ts",
    ],
  },
});
