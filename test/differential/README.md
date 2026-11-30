# The differential harness

The TS engine and the Rust engine read the same pretend Edunex, SIX and ITB (`test/pretend`), and must publish the same
thing: every dataset, every source's status, what each action returned, and the same requests at the same pace
([ADR 0019](../../docs/adr/0019-native-rust-desktop.md), Hill 1). The TS engine's run is written down once, as a golden;
the Rust engine's run is compared with it.

| File | What it is |
| --- | --- |
| `scenarios.ts` | Every row of `docs/scenarios.md` and every recorded report page in `test/fixtures/six/report-*` as a scenario: a world state (`before`), a change after the first read (`change`, then a refresh) and the Student's actions (`act`). `NOT_AN_ENGINE_RUN` says why the few others have none. |
| `golden/<id>.json` | What the TS engine published for scenario `<id>`, in the golden form (`normalise.ts`). A dataset left without a `value` has the same hash, so the same value, as in `first-sync.json`. |
| `golden/<id>.requests.json` | Every request the world saw: method, host, path with query, status, ms after the start. `first-sync` is the full first read (104 requests on the pretend world; the real account's ~154 has more courses). |
| `golden-1.test.ts`, `golden-2.test.ts` | Play every scenario through the TS engine again and fail when a golden is stale. |
| `scenarios.test.ts` | Every scenarios.md row and report page is covered; every scenario has its goldens. |
| `server.test.ts` | The TS engine over loopback HTTP gives the goldens exactly (the Rust engine's road), and the control endpoints work. |
| `serve.ts`, `world-server.ts` | The pretend world over loopback HTTP. |
| `compare.ts` | `golden` vs a run: a short diff, dataset by dataset, then statuses, actions and requests. |
| `regenerate.ts` | Writes the goldens again: `node_modules/.bin/jiti test/differential/regenerate.ts [id…]`. Read the diff before committing. |
| `properties/` | Rules from the bug ledger held as properties over the TS core (`check.ts` is a small seeded runner in fast-check's shape: fast-check isn't installed). |

## The wire

`node_modules/.bin/jiti test/differential/serve.ts --port 8787` prints `{"port":8787}` once it listens on 127.0.0.1.

A request for a real host goes to `http://127.0.0.1:<port>` with its real path and query, its own headers, and:

| Request header | Meaning |
| --- | --- |
| `x-pretend-host` | The real host (`api-edunex.cognisia.id`, `six.itb.ac.id`, `api.github.com`, `<account>.blob.core.windows.net`, …). Required. |
| `x-pretend-now` | The engine's clock (ms since the epoch). The world's clock moves forward to it first (never back). Send it on every request. |
| `x-pretend-redirect` | `manual` returns SIX's 302 to `/login` as is; `follow` (default) lets the world follow it. Never follow a `location` yourself: it names the real host. |
| `x-pretend-body` | `text` or `bytes`: how the world gets the body (Edunex's JSON writes are text, storage uploads bytes). |
| `x-pretend-timeout-ms` | The request's timeout, as `HttpRequest.timeoutMs`. |

| Response | Meaning |
| --- | --- |
| status, headers, body | The world's answer as is (`HttpResponse`). |
| `x-pretend-url` | The final URL after redirects the world followed (`HttpResponse.url`). |
| 599 with `x-pretend-network-error: offline\|timeout\|failed` | No answer at all: map it to `NetworkError` (its body is the message). |

The server answers one request at a time, in arrival order. Requests the engine has in flight together may reach it in
any order; the golden form orders requests started in the same millisecond by method, host and path, so that doesn't count.

## Control endpoints (JSON)

| Endpoint | Does |
| --- | --- |
| `GET /__control/scenarios` | Every scenario: `id`, `rows`, `now`, whether to sign in to `edunex`/`six`, `checkForUpdates`, `change`, `refresh` (what to read again after it), `act` (`ts-only` for now), `tailMs`, `inMemoryOnly`. |
| `POST /__control/reset {scenario?, now?}` | A fresh world at the scenario's `now` with its `before` applied (none: the plain recordings). Returns `{scenario, t0}`. |
| `POST /__control/change {now?}` | Moves the world's clock to `now`, then runs the scenario's `change`. |
| `GET` / `POST /__control/clock {advance?, set?}` | Reads or moves the world's clock (forward only). Returns `{now, t0}`. |
| `GET /__control/log` | Every request the world saw: `{at, sinceT0, method, host, path, status}`. |
| `POST /__control/call {target, method, args}` | Calls a builder (`target`: `world`, `edunex`, `six`, `itb`, `github`), e.g. `{"target":"six","method":"rateLimit","args":[1]}`. `{"$re":"^/home$"}` in `args` is a RegExp. Waits on the world's own clock (`setLatency`, `setNetwork`) are refused. |
| `POST /__control/set {target, field, value}` | Sets a builder field (`github.latestTag`, `itb.calendar`, `world.signInFirst`). |
| `GET /__control/health` | `{ok: true}`. |

## Plugging in the Rust engine (the contract for the engine children)

`crates/engine/tests/differential.rs`, behind a cargo feature or `#[ignore]` so plain `cargo test` needs no Node:

1. Start `node_modules/.bin/jiti test/differential/serve.ts --port 0`; read its first stdout line for the port.
2. `GET /__control/scenarios`. For each scenario without `inMemoryOnly` (and, until Rust has the writes, without `act`):
3. `POST /__control/reset {"scenario": id}` → `t0`. Build the engine with a test clock at `t0`, in-memory storage and
   vault, version `2.0.0-test`, randomness fixed at 0.5, settings `lang: "id"` on first start, and a transport that
   sends every request to the server per "The wire" (no redirects followed, no real host ever).
4. Sign in to Edunex with `{ token: "pretend-edunex-token" }` (if `edunex`), then SIX with
   `{ cookie: "khongguan=pretend-six-session" }` (if `six`), each awaited while the clock moves 1 s at a time, and only
   once every request in flight has its answer. Then 5 s more.
5. If `change`: `POST /__control/change {"now": <clock>}`, refresh `refresh` (or every source), wait it out the same way,
   then 5 s more. Then `tailMs` more (0 for most).
6. Dump a RawDump (`normalise.ts`) as JSON: `{scenario, t0, now, datasets: [{name, value, fetchedAt, hash}], statuses,
   settings, actions: [{name, result: {ok, value} | {ok: false, kind, message}}], requests}` with `requests` from
   `GET /__control/log` (`url` = `https://<host><path>`). Action names as the TS runner writes them: `signIn edunex`,
   `signIn six`, `refresh <source|all>`.
7. `node_modules/.bin/jiti test/differential/compare.ts test/differential/golden/<id>.json <dump.json>
   test/differential/golden/<id>.requests.json`: prints `same` and exits 0, or the diff and exits 1.

Values and `hash` are compared as the engine wrote them (hashOf: sorted keys, cyrb53, base 36), so a Rust dataset must be
the same JSON, not just equal data. Only the top-level clock stamps (`fetchedAt`, `updatedAt`, a request's `at`) become
ms after `t0`.

`run.ts` and `loopback.ts` are the same run written in TS (`server.test.ts` proves it gives the goldens); read them
when a step above is unclear.
