// bench/sync/run.ts with only some sources (those the Rust engine has so far), so the Rust bench
// (crates/engine/benches/sync.rs) has a TS figure to stand next to:
//   node_modules/.bin/jiti crates/engine/benches/sync-subset.ts --sources six [--runs 5]
// Same world, same spans, same medians as bench/sync/run.ts; the engine built with only those sources.
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import type { SourceId } from "../../../src/core/models";
import { controlCall, loopbackWorld } from "../../../test/differential/loopback";
import { firstRead, startEngine } from "../tests/differential/subset";

process.env.TZ = "Asia/Jakarta";
const arg = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at === -1 ? undefined : process.argv[at + 1];
};
const runs = Number(arg("runs") || 5);
const sources = (arg("sources") ?? "edunex,six,itb").split(",") as SourceId[];
const MINUTE = 60_000;
const SETTLE_MS = 90_000;

const cpuMs = (since: NodeJS.CpuUsage) => {
  const used = process.cpuUsage(since);
  return (used.user + used.system) / 1000;
};
const median = (values: number[]) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)]!;

async function startServer(): Promise<{ port: number; stop(): void }> {
  const child = spawn(process.execPath, ["node_modules/jiti/lib/jiti-cli.mjs", "test/differential/serve.ts", "--port", "0"], {
    stdio: ["ignore", "pipe", "inherit"],
  });
  const line = await new Promise<string>((resolve) => createInterface({ input: child.stdout! }).once("line", resolve));
  return { port: (JSON.parse(line) as { port: number }).port, stop: () => child.kill("SIGTERM") };
}

async function once(port: number) {
  const world = await loopbackWorld(port, "first-sync");
  const first = await startEngine(world, { sources });
  let since = process.cpuUsage();
  await firstRead(first.engine, world.clock, sources);
  const firstReadCpuMs = cpuMs(since);
  const requests = (await controlCall<unknown[]>(port, "log")).length;
  first.engine.stop();

  await world.clock.advance(5 * MINUTE);
  since = process.cpuUsage();
  const warm = await startEngine(world, { sources, storage: first.storage, vault: first.vault });
  await world.clock.advance(SETTLE_MS);
  const warmStartCpuMs = cpuMs(since);
  warm.engine.stop();
  const warmRequests = (await controlCall<unknown[]>(port, "log")).length - requests;

  await world.clock.advance(5 * MINUTE);
  since = process.cpuUsage();
  const phone = await startEngine(world, { sources, storage: warm.storage, vault: warm.vault, startDueOnly: true, quickRefresh: true });
  await world.clock.advance(SETTLE_MS);
  const warmStartPhoneCpuMs = cpuMs(since);
  phone.engine.stop();
  return { firstReadCpuMs, warmStartCpuMs, warmStartPhoneCpuMs, requests, warmRequests };
}

const server = await startServer();
try {
  await once(server.port);
  const results: Awaited<ReturnType<typeof once>>[] = [];
  for (let i = 0; i < runs; i++) results.push(await once(server.port));
  const pick = (key: keyof (typeof results)[number]) => Math.round(median(results.map((r) => r[key])) * 10) / 10;
  console.log(
    JSON.stringify({
      engine: "ts-node",
      node: process.version,
      sources,
      firstReadCpuMs: pick("firstReadCpuMs"),
      warmStartCpuMs: pick("warmStartCpuMs"),
      warmStartPhoneCpuMs: pick("warmStartPhoneCpuMs"),
      requests: pick("requests"),
      warmRequests: pick("warmRequests"),
      runs,
    }),
  );
} finally {
  server.stop();
}
