// The pretend world (test/pretend/world.ts) served over loopback HTTP, for an engine in another process (the Rust
// engine, the sync bench). The wire and the control endpoints are written down in ./README.md; in short:
// - a request for Edunex, SIX, ITB, GitHub or the storage arrives with `x-pretend-host: <real host>` and the real
//   path and query, and goes to the same handlers the TS engine's tests use (PretendWorld.request);
// - `/__control/*` picks a scenario, runs its change, moves the clock, reads the world's log, calls a builder.
import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { type HttpMethod, NetworkError } from "../../src/engine/http/transport";
import { PretendWorld } from "../pretend/world";
import { DEFAULT_NOW, type Memo, SCENARIOS, type Scenario, scenarioById } from "./scenarios";

const METHODS = new Set<HttpMethod>(["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"]);

/** Where a builder call (`POST /__control/call`) may reach: the world and its systems, nothing else. */
const TARGETS = ["world", "edunex", "six", "itb", "github"] as const;
const UNSERVED = new Set(["setLatency", "setNetwork", "request", "fetch"]);

interface State {
  world: PretendWorld;
  scenario: Scenario | null;
  memo: Memo;
  t0: number;
}

const body = (req: IncomingMessage) =>
  new Promise<Buffer>((resolve, reject) => {
    const chunks: Buffer[] = [];
    req.on("data", (chunk: Buffer) => chunks.push(chunk));
    req.on("end", () => resolve(Buffer.concat(chunks)));
    req.on("error", reject);
  });

const json = (res: ServerResponse, status: number, value: unknown) => {
  res.writeHead(status, { "content-type": "application/json" });
  res.end(JSON.stringify(value));
};

/** A builder argument: `{ "$re": "^/home$", "flags": "" }` is a RegExp (fail, mangle, editPage paths). */
const revive = (value: unknown): unknown =>
  value && typeof value === "object" && "$re" in value
    ? new RegExp(String((value as { $re: string }).$re), String((value as { flags?: string }).flags ?? ""))
    : value;

const at = (value: unknown, fallback: number): number => (typeof value === "number" ? value : typeof value === "string" ? Date.parse(value) : fallback);

async function fresh(scenario: Scenario | null, now?: unknown): Promise<State> {
  const world = new PretendWorld({ now: typeof now === "string" ? now : (scenario?.now ?? DEFAULT_NOW) });
  await moveTo(world, at(now, NaN));
  const memo: Memo = {};
  scenario?.before?.(world, memo);
  return { world, scenario, memo, t0: world.clock.now() };
}

/** Moves the world's clock forward to `to` (never back: the world's timers and logs only go one way). */
async function moveTo(world: PretendWorld, to: number): Promise<void> {
  if (Number.isFinite(to) && to > world.clock.now()) await world.clock.advance(to - world.clock.now());
}

async function control(state: { current: State }, req: IncomingMessage, res: ServerResponse, path: string): Promise<void> {
  const input = req.method === "POST" ? JSON.parse((await body(req)).toString("utf8") || "{}") : {};
  const { world } = state.current;
  switch (`${req.method} ${path}`) {
    case "GET /__control/health":
      return json(res, 200, { ok: true });
    case "GET /__control/scenarios":
      return json(
        res,
        200,
        SCENARIOS.map((s) => ({
          id: s.id,
          rows: s.rows,
          now: s.now ?? DEFAULT_NOW,
          edunex: s.edunex !== false,
          six: s.six !== false,
          checkForUpdates: s.checkForUpdates ?? false,
          change: Boolean(s.change),
          refresh: s.change ? (s.refresh ?? "all") : null,
          act: s.act ? "ts-only" : null,
          tailMs: s.tailMs ?? 0,
          inMemoryOnly: s.inMemoryOnly ?? null,
        })),
      );
    case "POST /__control/reset": {
      state.current = await fresh(input.scenario ? scenarioById(String(input.scenario)) : null, input.now);
      return json(res, 200, { scenario: state.current.scenario?.id ?? null, t0: state.current.t0 });
    }
    case "POST /__control/change": {
      const { scenario, memo } = state.current;
      if (input.now !== undefined) await moveTo(world, at(input.now, NaN));
      scenario?.change?.(world, memo);
      return json(res, 200, { changed: Boolean(scenario?.change), refresh: scenario?.change ? (scenario.refresh ?? "all") : null });
    }
    case "GET /__control/clock":
      return json(res, 200, { now: world.clock.now(), t0: state.current.t0 });
    case "POST /__control/clock": {
      if (input.advance !== undefined) await world.clock.advance(Number(input.advance));
      if (input.set !== undefined) await moveTo(world, at(input.set, NaN));
      return json(res, 200, { now: world.clock.now(), t0: state.current.t0 });
    }
    case "GET /__control/log":
      return json(
        res,
        200,
        world.log.map((r) => {
          const url = new URL(r.url);
          return { at: r.at, sinceT0: r.at - state.current.t0, method: r.method, host: url.host, path: `${url.pathname}${url.search}`, status: r.status };
        }),
      );
    case "POST /__control/call": {
      const target = String(input.target ?? "world") as (typeof TARGETS)[number];
      if (!TARGETS.includes(target)) return json(res, 400, { error: `no target "${target}"` });
      const on = (target === "world" ? world : world[target]) as unknown as Record<string, unknown>;
      const method = String(input.method ?? "");
      // A wait played on the world's own clock would hold every request behind it: the engine's clock can't move it.
      if (UNSERVED.has(method)) return json(res, 400, { error: `${method} can't be served over HTTP: the engine's clock doesn't drive the world's waits` });
      if (method.startsWith("_") || typeof on[method] !== "function") return json(res, 400, { error: `no builder ${target}.${method}` });
      const args = Array.isArray(input.args) ? input.args.map(revive) : [];
      const value = await (on[method] as (...a: unknown[]) => unknown).apply(on, args);
      return json(res, 200, { value: value ?? null });
    }
    case "POST /__control/set": {
      // A builder field (`github.latestTag`, `itb.calendar`, `world.signInFirst`).
      const target = String(input.target ?? "world") as (typeof TARGETS)[number];
      if (!TARGETS.includes(target)) return json(res, 400, { error: `no target "${target}"` });
      const on = (target === "world" ? world : world[target]) as unknown as Record<string, unknown>;
      const field = String(input.field ?? "");
      if (!(field in on) || typeof on[field] === "function") return json(res, 400, { error: `no field ${target}.${field}` });
      on[field] = input.value;
      return json(res, 200, { value: on[field] ?? null });
    }
    default:
      return json(res, 404, { error: `no control ${req.method} ${path}` });
  }
}

async function forward(state: { current: State }, req: IncomingMessage, res: ServerResponse, host: string): Promise<void> {
  const { world } = state.current;
  const method = (req.method ?? "GET") as HttpMethod;
  if (!METHODS.has(method)) return json(res, 405, { error: `no method ${req.method}` });
  const now = req.headers["x-pretend-now"];
  if (typeof now === "string") await moveTo(world, Number(now));
  const raw = await body(req);
  const headers: Record<string, string> = {};
  for (const [k, v] of Object.entries(req.headers)) {
    if (v === undefined || k.startsWith("x-pretend-") || k === "host" || k === "connection" || k === "content-length" || k === "transfer-encoding") continue;
    headers[k] = Array.isArray(v) ? v.join(", ") : v;
  }
  const kind = req.headers["x-pretend-body"];
  const timeout = Number(req.headers["x-pretend-timeout-ms"]);
  try {
    const answer = await world.request({
      method,
      url: `https://${host}${req.url ?? "/"}`,
      headers,
      ...(raw.length > 0 || kind ? { body: kind === "bytes" ? new Uint8Array(raw) : raw.toString("utf8") } : {}),
      redirect: req.headers["x-pretend-redirect"] === "manual" ? "manual" : "follow",
      ...(Number.isFinite(timeout) && timeout > 0 ? { timeoutMs: timeout } : {}),
    });
    res.writeHead(answer.status, { ...answer.headers, "x-pretend-url": answer.url });
    res.end(answer.body);
  } catch (error) {
    // No answer at all (offline, timed out, a host the world doesn't have): 599 says so, and the reason.
    const reason = error instanceof NetworkError ? error.reason : "failed";
    res.writeHead(599, { "content-type": "text/plain", "x-pretend-network-error": reason });
    res.end(error instanceof Error ? error.message : String(error));
  }
}

export interface WorldServer {
  port: number;
  server: Server;
  close(): Promise<void>;
}

/** Starts the server on 127.0.0.1 (port 0: any free one), with the plain recorded world until a reset picks a scenario. */
export async function startWorldServer(port = 0): Promise<WorldServer> {
  const state = { current: await fresh(null) };
  // One request at a time, in arrival order: the world is one process's memory, and its log's order is the point.
  let queue = Promise.resolve();
  const server = createServer((req, res) => {
    queue = queue.then(async () => {
      try {
        const path = new URL(req.url ?? "/", "http://127.0.0.1").pathname;
        if (path.startsWith("/__control/")) return await control(state, req, res, path);
        const host = req.headers["x-pretend-host"];
        if (typeof host !== "string" || host === "") return json(res, 400, { error: "every request names its real host in x-pretend-host" });
        await forward(state, req, res, host);
      } catch (error) {
        if (!res.headersSent) json(res, 500, { error: error instanceof Error ? error.message : String(error) });
        else res.end();
      }
    });
  });
  return await new Promise((resolve) => {
    server.listen(port, "127.0.0.1", () =>
      resolve({
        port: (server.address() as AddressInfo).port,
        server,
        close: () => new Promise<void>((done) => server.close(() => done())),
      }),
    );
  });
}
