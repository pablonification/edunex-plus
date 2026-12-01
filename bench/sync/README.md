# The sync bench (Hill 3)

How much of the app's own CPU time a sync costs, with the network and the human pace taken out:

- **firstReadCpuMs**: a full first read (sign in to Edunex, then SIX at its 2 s pace, then ITB), from saved nothing.
- **warmStartCpuMs**: the app started again five minutes later from what it saved, as the desktop starts (every feed read
  again), for 90 s of the test clock.
- **warmStartPhoneCpuMs**: the same start as the phone starts it (`startDueOnly`, `quickRefresh`: only what's due).
- **requests**, **warmRequests**: requests the world saw in the first read and in the desktop's warm start.

Every figure is the median of 5 runs, after one run that isn't counted (Node compiling the engine). The pretend world runs
in its own process (`test/differential/serve.ts`), so its parsing of recordings and building of pages isn't counted; the
engine reaches it over loopback HTTP with no latency, and every wait (SIX's pace, timeouts, feeds' timers) plays on the
engine's test clock, so it costs neither wall time nor CPU. What's counted is `process.cpuUsage()` (user + system) around
the engine's work: its parsing, checking, diffing, hashing, saving to the in-memory disk, and the HTTP client.

```sh
PATH=/home/pabs/tools/node22/bin:$PATH node_modules/.bin/jiti bench/sync/run.ts [--runs 5]
```

## Numbers

| Date | Machine | Engine | firstReadCpuMs | warmStartCpuMs | warmStartPhoneCpuMs | requests | warmRequests |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-01 | 4-core Linux box, load 20–35 (other builds running) | ts-node, Node 22.23.5 | 567.4 | 261.2 | 273.3 | 104 | 142 |

The box was busy (other children's cargo builds), so take these as upper bounds; rerun on a quiet machine for the board.
The phone-style start costs as much as the desktop's here because the bench gives the engine no `shapes` stamp, so every
saved dataset is checked against its schema on load, which is most of a start's work.

## Plugging in other engines

The figures are the engine's own CPU while it reads the same world, so another engine plugs in by serving the same world
and measuring the same span:

- **Rust**: `crates/engine/benches/sync.rs` (or a `--bench` binary): start `test/differential/serve.ts` as here, reset to
  `first-sync`, run the first read exactly as the differential runner does (test/differential/README.md, steps 3 and 4),
  and measure with `getrusage(RUSAGE_THREAD)` summed over the engine's threads, or `RUSAGE_SELF` when the process holds
  only the engine (no server in it). Then stop, move the clock 5 minutes, start from the saved files, run 90 s. Print the
  same JSON with `"engine": "rust"`. Release build (`--release`), the median of 5 after one warm-up.
- **Hermes** (the phone's engine today): the same run inside the demo dev-client (mobile/`npm run start:demo`), the
  engine started with `startDueOnly` and `quickRefresh` against a server on the build machine reached over `adb reverse
  tcp:<port> tcp:<port>`; time with `performance.now()` around the same spans (Hermes has no `cpuUsage`), wall time on an
  idle phone standing in for CPU since the pretend world takes no time there. Print `"engine": "hermes"`.
- **Rust on the phone**: the same through `crates/mobile-ffi`, measured on the native side.

The request counts must match across engines: a different count is a difference in behaviour, and the differential
harness says which.
