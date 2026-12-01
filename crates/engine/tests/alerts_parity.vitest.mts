// The repo's vitest settings, with what the alerts do noted (alerts_parity_setup.ts) for tests/alerts_parity.rs,
// over the tests that raise alerts.
//   ALERTS_PARITY_OUT=<file> npx vitest run --config crates/engine/tests/alerts_parity.vitest.mts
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
    setupFiles: [path.join(here, "alerts_parity_setup.ts")],
    include: [
      "test/engine/alerts.test.ts",
      "test/engine/academic-alerts.test.ts",
      "test/engine/attendance-alerts.test.ts",
      "test/engine/changes.test.ts",
      "test/engine/check-in.test.ts",
      "test/engine/class-start.test.ts",
      "test/engine/grades-alerts.test.ts",
      "test/engine/phone.test.ts",
      "test/engine/reminders.test.ts",
      "test/engine/schedule-alerts.test.ts",
      "test/engine/task-edits.test.ts",
      "test/engine/task-threads.test.ts",
      "test/engine/tasks.test.ts",
      "test/mobile/phone-alerts.test.ts",
      "test/mobile/booking.test.ts",
      "test/mobile/alerts-past.test.ts",
      "test/mobile/cold-start.test.ts",
      "test/mobile/start-later.test.ts",
      "test/mobile/same-meeting.test.ts",
    ],
  },
});
