// The repo's vitest settings, with every ITB reader call noted (itb_parity_setup.ts) for tests/itb_parity.rs,
// over the tests that read ITB's calendar and SIX's public catalog.
//   ITB_PARITY_OUT=<file> npx vitest run --config crates/engine/tests/itb_parity.vitest.mts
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
    setupFiles: [path.join(here, "itb_parity_setup.ts")],
    include: [
      "test/engine/itb-*.test.ts",
      "test/engine/network-sign-in.test.ts",
      "test/engine/reachability.test.ts",
    ],
  },
});
