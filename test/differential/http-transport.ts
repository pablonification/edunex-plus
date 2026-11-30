// The engine's Transport over loopback HTTP to the pretend world's server (./world-server.ts): what the Rust
// engine's test transport does, written in TS so the TS engine can take the same road (the sync bench, and the
// test that the server answers as the world does in memory). The wire rules are in ./README.md ("The wire").
import { request as httpRequest } from "node:http";
import type { Clock } from "../../src/engine/clock";
import { type HttpRequest, type HttpResponse, NetworkError, type Transport } from "../../src/engine/http/transport";

export interface LoopbackTransport extends Transport {
  /** Requests sent and not answered yet. */
  readonly inFlight: number;
  /** Resolves once nothing is in flight. */
  idle(): Promise<void>;
}

/** `clock`: the engine's; every request carries its time, and the world's clock moves to it. */
export function loopbackTransport(port: number, clock: Clock): LoopbackTransport {
  let inFlight = 0;
  const waiting: (() => void)[] = [];
  const done = () => {
    inFlight -= 1;
    if (inFlight === 0) for (const resolve of waiting.splice(0)) resolve();
  };
  return {
    get inFlight() {
      return inFlight;
    },
    idle: () => (inFlight === 0 ? Promise.resolve() : new Promise<void>((resolve) => waiting.push(resolve))),
    request(request: HttpRequest): Promise<HttpResponse> {
      const url = new URL(request.url);
      const body = request.body === undefined ? undefined : typeof request.body === "string" ? Buffer.from(request.body, "utf8") : Buffer.from(request.body);
      const headers: Record<string, string> = {
        ...Object.fromEntries(Object.entries(request.headers ?? {}).map(([k, v]) => [k.toLowerCase(), v])),
        "x-pretend-host": url.host,
        "x-pretend-now": String(clock.now()),
        "x-pretend-redirect": request.redirect ?? "follow",
      };
      if (request.timeoutMs !== undefined) headers["x-pretend-timeout-ms"] = String(request.timeoutMs);
      if (body) {
        headers["x-pretend-body"] = typeof request.body === "string" ? "text" : "bytes";
        headers["content-length"] = String(body.length);
      }
      inFlight += 1;
      return new Promise<HttpResponse>((resolve, reject) => {
        const req = httpRequest({ host: "127.0.0.1", port, method: request.method, path: `${url.pathname}${url.search}`, headers, agent: false }, (res) => {
          const chunks: Buffer[] = [];
          res.on("data", (chunk: Buffer) => chunks.push(chunk));
          res.on("end", () => {
            const text = Buffer.concat(chunks).toString("utf8");
            const failure = res.headers["x-pretend-network-error"];
            if (typeof failure === "string") return reject(new NetworkError(failure as NetworkError["reason"], text));
            const out: Record<string, string> = {};
            for (const [k, v] of Object.entries(res.headers)) {
              if (
                v === undefined ||
                k.startsWith("x-pretend-") ||
                k === "connection" ||
                k === "date" ||
                k === "content-length" ||
                k === "transfer-encoding" ||
                k === "keep-alive"
              )
                continue;
              out[k] = Array.isArray(v) ? v.join(", ") : v;
            }
            resolve({ status: res.statusCode ?? 0, headers: out, body: text, url: String(res.headers["x-pretend-url"] ?? request.url) });
          });
          res.on("error", reject);
        });
        req.on("error", (error) => reject(new NetworkError("failed", `the pretend server: ${error.message}`)));
        if (body) req.write(body);
        req.end();
      }).finally(done);
    },
  };
}
