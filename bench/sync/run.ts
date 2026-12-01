// The sync bench: how much of the app's own CPU a full first read and a start five minutes later cost, through the TS
// engine on Node, against the recorded pretend world served from another process (test/differential/serve.ts), so the
// world's own work isn't counted. No network latency; SIX's 2 s pace and every other wait play on the engine's test
// clock, so they cost no wall time and no CPU.
//   node_modules/.bin/jiti bench/sync/run.ts [--runs 5]
// Prints {engine, firstReadCpuMs, warmStartCpuMs, warmStartPhoneCpuMs, requests, warmRequests, runs}: medians.
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { controlCall, loopbackWorld } from "../../test/differential/loopback";
import { firstRead, startTsEngine } from "../../test/differential/run";

process.env.TZ = "Asia/Jakarta";
const runs = Number(process.argv[process.argv.indexOf("--runs") + 1] || 5);
const MINUTE = 60_000;
/** Long enough for a start's every feed to have read (SIX's 7 record pages and its timetable, 2 s apart, ~35 s). */
const SETTLE_MS = 90_000;

const cpuMs = (since: NodeJS.CpuUsage) => {
  const used = process.cpuUsage(since);
  return (used.user + used.system) / 1000;
};
const median = (values: number[]) => [...values].sort((a, b) => a - b)[Math.floor(values.length / 2)];

async function startServer(): Promise<{ port: number; stop(): void }> {
  const child = spawn(process.execPath, ["node_modules/jiti/lib/jiti-cli.mjs", "test/differential/serve.ts", "--port", "0"], {
    stdio: ["ignore", "pipe", "inherit"],
  });
  const line = await new Promise<string>((resolve) => createInterface({ input: child.stdout! }).once("line", resolve));
  return { port: (JSON.parse(line) as { port: number }).port, stop: () => child.kill("SIGTERM") };
}

async function once(port: number) {
  const world = await loopbackWorld(port, "first-sync");
  // Load and module set-up are the same for both engines; the read is what's measured.
  const first = await startTsEngine(world);
  let since = process.cpuUsage();
  await firstRead(first.engine, world.clock, {}, []);
  const firstReadCpuMs = cpuMs(since);
  const requests = (await controlCall<unknown[]>(port, "log")).length;
  first.engine.stop();

  await world.clock.advance(5 * MINUTE);
  since = process.cpuUsage();
  const warm = await startTsEngine(world, { storage: first.storage, vault: first.vault });
  await world.clock.advance(SETTLE_MS);
  const warmStartCpuMs = cpuMs(since);
  warm.engine.stop();
  const warmRequests = (await controlCall<unknown[]>(port, "log")).length - requests;

  await world.clock.advance(5 * MINUTE);
  since = process.cpuUsage();
  const phone = await startTsEngine(world, { storage: warm.storage, vault: warm.vault, startDueOnly: true, quickRefresh: true });
  await world.clock.advance(SETTLE_MS);
  const warmStartPhoneCpuMs = cpuMs(since);
  phone.engine.stop();
  return { firstReadCpuMs, warmStartCpuMs, warmStartPhoneCpuMs, requests, warmRequests };
}

const server = await startServer();
try {
  // One run first that isn't counted: Node compiles the engine's code on its first pass.
  await once(server.port);
  const results: Awaited<ReturnType<typeof once>>[] = [];
  for (let i = 0; i < runs; i++) results.push(await once(server.port));
  const pick = (key: keyof (typeof results)[number]) => Math.round(median(results.map((r) => r[key])) * 10) / 10;
  console.log(
    JSON.stringify({
      engine: "ts-node",
      node: process.version,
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
