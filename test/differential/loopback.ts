// A run's world behind the loopback server (./world-server.ts): what the Rust engine's runner does, from TS. The engine
// keeps its own clock; every request carries that clock's time, and the clock moves on only once every request in
// flight has its answer.

import { loopbackTransport } from "./http-transport";
import type { RawRequest } from "./normalise";
import type { WorldHandle } from "./run";
import { StepClock } from "./step-clock";

const immediate = () => new Promise<void>((resolve) => setImmediate(resolve));

export async function controlCall<T = unknown>(port: number, path: string, input?: unknown): Promise<T> {
  const response = await fetch(`http://127.0.0.1:${port}/__control/${path}`, {
    method: input === undefined ? "GET" : "POST",
    headers: { "content-type": "application/json" },
    ...(input === undefined ? {} : { body: JSON.stringify(input) }),
  });
  const value = (await response.json()) as T & { error?: string };
  if (!response.ok) throw new Error(`/__control/${path}: ${value.error ?? response.status}`);
  return value;
}

/** Resets the server's world to the scenario (its `before` runs there) and hands back a world for runScenario. */
export async function loopbackWorld(port: number, scenarioId: string): Promise<WorldHandle> {
  const { t0 } = await controlCall<{ t0: number }>(port, "reset", { scenario: scenarioId });
  let transport: ReturnType<typeof loopbackTransport> | null = null;
  const clock = new StepClock(t0, async () => {
    await immediate();
    while (transport && transport.inFlight > 0) {
      await transport.idle();
      await immediate();
    }
  });
  transport = loopbackTransport(port, clock);
  return {
    transport,
    clock,
    change: async () => {
      await controlCall(port, "change", { now: clock.now() });
    },
    log: async () =>
      (await controlCall<{ at: number; method: string; host: string; path: string; status: RawRequest["status"] }[]>(port, "log")).map((r) => ({
        at: r.at,
        method: r.method,
        url: `https://${r.host}${r.path}`,
        status: r.status,
      })),
  };
}
