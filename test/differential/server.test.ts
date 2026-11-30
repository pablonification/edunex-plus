// The loopback server answers as the world does in memory: a scenario played through the TS engine over HTTP, with
// the engine's own clock driving the world's (the Rust engine's road), gives the golden exactly. And the control
// endpoints do what README.md says.
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { goldenPath, leaveToBaseline, readBaseline, readIfThere, requestsPath } from "./goldens";
import { controlCall, loopbackWorld } from "./loopback";
import { goldenText, normalise, requestsText } from "./normalise";
import { runScenario } from "./run";
import { SCENARIOS, scenarioById } from "./scenarios";
import { startWorldServer, type WorldServer } from "./world-server";

let server: WorldServer;
beforeAll(async () => {
  server = await startWorldServer();
});
afterAll(() => server.close());

const overHttp = async (id: string) => {
  const scenario = scenarioById(id);
  const { golden, requests } = normalise(await runScenario(scenario, await loopbackWorld(server.port, id)));
  return { golden: goldenText(leaveToBaseline(golden, readBaseline())), requests: requestsText(requests) };
};

describe("the TS engine over the loopback server", () => {
  // The first full read; a change and a refresh; the Student's writes (bytes up to the storage); SIX's redirect to
  // its sign-in; a network that's down.
  for (const id of ["first-sync", "task-posted", "hand-in", "six-session-ended", "offline-from-start"])
    it(`${id}: the same as in memory, request for request`, async () => {
      const texts = await overHttp(id);
      expect(texts.golden).toBe(readIfThere(goldenPath(id)));
      expect(texts.requests).toBe(readIfThere(requestsPath(id)));
    });
});

describe("the control endpoints", () => {
  it("list the scenarios, reset to one, move the clock, call a builder and read the log", async () => {
    const list = await controlCall<{ id: string }[]>(server.port, "scenarios");
    expect(list.map((s) => s.id)).toEqual(SCENARIOS.map((s) => s.id));

    const { t0 } = await controlCall<{ t0: number }>(server.port, "reset", { scenario: "six-session-ended" });
    expect(t0).toBe(Date.parse("2026-10-08T08:12:00+07:00"));
    expect(await controlCall(server.port, "clock", { advance: 60_000 })).toEqual({ now: t0 + 60_000, t0 });

    await controlCall(server.port, "call", { target: "edunex", method: "fail", args: [{ $re: "^/login/me$" }, 503, 1] });
    const first = await fetch(`http://127.0.0.1:${server.port}/login/me`, {
      headers: { "x-pretend-host": "api-edunex.cognisia.id", authorization: "Bearer pretend-edunex-token" },
    });
    expect(first.status).toBe(503);
    const second = await fetch(`http://127.0.0.1:${server.port}/login/me`, {
      headers: { "x-pretend-host": "api-edunex.cognisia.id", authorization: "Bearer pretend-edunex-token", "x-pretend-now": String(t0 + 120_000) },
    });
    expect(second.status).toBe(200);
    expect(second.headers.get("x-pretend-url")).toBe("https://api-edunex.cognisia.id/login/me");

    const log = await controlCall<{ sinceT0: number; host: string; path: string; status: number }[]>(server.port, "log");
    expect(log.map((r) => [r.sinceT0, r.host, r.path, r.status])).toEqual([
      [60_000, "api-edunex.cognisia.id", "/login/me", 503],
      [120_000, "api-edunex.cognisia.id", "/login/me", 200],
    ]);
  });

  it("answer a host the world doesn't have, or an offline world, as no answer at all (599 and the reason)", async () => {
    await controlCall(server.port, "reset", {});
    const nowhere = await fetch(`http://127.0.0.1:${server.port}/`, { headers: { "x-pretend-host": "example.org" } });
    expect([nowhere.status, nowhere.headers.get("x-pretend-network-error")]).toEqual([599, "failed"]);
    await controlCall(server.port, "call", { method: "setOffline", args: [true] });
    const offline = await fetch(`http://127.0.0.1:${server.port}/home`, { headers: { "x-pretend-host": "six.itb.ac.id" } });
    expect([offline.status, offline.headers.get("x-pretend-network-error")]).toEqual([599, "offline"]);
  });

  it("refuse what can't be served: no host named, a wait on the world's own clock, a private method", async () => {
    expect((await fetch(`http://127.0.0.1:${server.port}/home`)).status).toBe(400);
    await expect(controlCall(server.port, "call", { method: "setLatency", args: [1000] })).rejects.toThrow(/can't be served/);
    await expect(controlCall(server.port, "call", { target: "six", method: "route" })).rejects.toThrow(/no builder/);
    await expect(controlCall(server.port, "call", { target: "process", method: "exit" })).rejects.toThrow(/no target/);
  });
});
