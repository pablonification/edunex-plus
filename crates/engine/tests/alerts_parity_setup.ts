// Notes what the TypeScript alerts do while their tests run, for tests/alerts_parity.rs to do again in Rust:
// - every detector call (changed or plan): the time, the settings, the change, each dataset it read and when
//   each was read from its source, and what it proposed;
// - every alert center, op by op: what it was told (events, timers firing, start, stop, reset…), the datasets
//   and settings as they were then, and what it did (notices, history written, plans handed on);
// - the phone channel's pure parts: the message an alert makes, when a booking reaches the phone, quiet hours.
// Values are noted once each, by hash. Loaded by alerts_parity.vitest.mts; writes JSON lines to
// $ALERTS_PARITY_OUT.
import { createHash } from "node:crypto";
import { appendFileSync } from "node:fs";
import { vi } from "vitest";

const out = process.env.ALERTS_PARITY_OUT;
const lines: string[] = [];
let flushing = false;

function write(line: unknown): void {
  if (!out) return;
  lines.push(JSON.stringify(line));
  // Written in batches: thousands of small appends make the tests crawl.
  if (lines.length >= 200) flush();
  else if (!flushing) {
    flushing = true;
    setImmediate(flush);
  }
}

function flush(): void {
  flushing = false;
  if (!out || !lines.length) return;
  appendFileSync(out, `${lines.join("\n")}\n`);
  lines.length = 0;
}
process.on("exit", flush);

const hashes = new WeakMap<object, string>();
const noted = new Set<string>();

/** A value's hash, noting the value the first time it's seen. Undefined stays null. */
function ref(value: unknown): string | null {
  if (value === undefined) return null;
  if (value !== null && typeof value === "object") {
    const known = hashes.get(value);
    if (known) return known;
  }
  const text = JSON.stringify(value);
  const hash = createHash("sha1").update(text).digest("hex").slice(0, 20);
  if (value !== null && typeof value === "object") hashes.set(value, hash);
  if (!noted.has(hash)) {
    noted.add(hash);
    if (out) {
      lines.push(`{"t":"value","h":"${hash}","v":${text}}`);
    }
  }
  return hash;
}

const calls = new Set<string>();

type AnyDetector = {
  name: string;
  watches: readonly string[];
  changed?: (change: { name: string; previous: unknown; next: unknown }, context: Context) => unknown[];
  plan?: (context: Context) => unknown[];
};
type Context = { now: number; get(name: string): unknown; fetchedAt(name: string): number | null; settings: unknown };

/** The context, its reads noted. */
function watched(context: Context, gets: Record<string, string | null>, fetched: Record<string, number | null>): Context {
  return {
    now: context.now,
    settings: context.settings,
    get: (name) => {
      const value = context.get(name);
      gets[name] = ref(value);
      return value;
    },
    fetchedAt: (name) => {
      const at = context.fetchedAt(name);
      fetched[name] = at;
      return at;
    },
  };
}

function note(detector: string, fn: string, context: Context, change: unknown, run: (context: Context) => unknown): unknown {
  const gets: Record<string, string | null> = {};
  const fetched: Record<string, number | null> = {};
  let result: unknown;
  let error: string | null = null;
  try {
    result = run(watched(context, gets, fetched));
  } catch (e) {
    error = String(e);
    throw e;
  } finally {
    const line = { t: "detector", detector, fn, now: context.now, settings: ref(context.settings), change, gets, fetched, out: error ? { error } : result };
    const key = JSON.stringify([detector, fn, context.now, line.settings, change, gets, fetched]);
    if (!calls.has(key)) {
      calls.add(key);
      write(line);
    }
  }
  return result;
}

function wrapDetector(detector: AnyDetector): AnyDetector {
  if ((detector as { noted?: boolean }).noted) return detector;
  return {
    ...detector,
    noted: true,
    ...(detector.changed
      ? {
          changed: (change, context) =>
            note(detector.name, "changed", context, { name: change.name, previous: ref(change.previous), next: ref(change.next) }, (c) =>
              detector.changed!(change, c),
            ) as unknown[],
        }
      : {}),
    ...(detector.plan ? { plan: (context: Context) => note(detector.name, "plan", context, null, (c) => detector.plan!(c)) as unknown[] } : {}),
  } as AnyDetector;
}

// Every dataset name, to see which changed between two of a center's ops.
const NAMES = [
  "edunex.account",
  "edunex.courses",
  "edunex.tasks",
  "edunex.taskEdits",
  "edunex.taskThreads",
  "edunex.outline",
  "edunex.materials",
  "edunex.presence",
  "edunex.announcements",
  "edunex.exams",
  "edunex.notifications",
  "six.student",
  "six.courses",
  "six.schedule",
  "six.scheduleMonths",
  "six.scheduleUnread",
  "six.checkIn",
  "six.countLog",
  "six.classResults",
  "six.transcript",
  "six.progress",
  "six.krs",
  "six.bills",
  "itb.calendar",
  "local.done",
  "app.alerts",
];

let traces = 0;

vi.mock("../../../src/engine/alerts/center", async (original) => {
  const m = await original<typeof import("../../../src/engine/alerts/center")>();
  type Deps = ConstructorParameters<typeof m.AlertCenter>[0];

  class NotedCenter extends m.AlertCenter {
    private readonly trace: string;
    private readonly shadow = new Map<string, unknown>();
    private readonly shadowFetched = new Map<string, number | null>();
    private shadowSettings: unknown = undefined;
    private readonly realDeps: Deps;
    private self: { ledger?: string | null } = {};

    constructor(deps: Deps) {
      const trace = `${process.pid}-${++traces}`;
      const self: { center?: NotedCenter; ledger?: string | null } = {};
      const storage = deps.storage;
      const wrapped: Deps = {
        ...deps,
        // The ledger as the center reads it, noted with its load (reading it again would count as a second read).
        storage: {
          read: async (key: string) => {
            const text = await storage.read(key);
            if (key === "alerts/seen.json") self.ledger = text;
            return text;
          },
          write: (key: string, text: string) => storage.write(key, text),
          remove: (key: string) => storage.remove(key),
          list: (prefix: string) => storage.list(prefix),
        } as Deps["storage"],
        detectors: deps.detectors.map((d) => wrapDetector(d as AnyDetector) as never),
        clock: {
          now: () => deps.clock.now(),
          setTimeout: (fn, ms) =>
            deps.clock.setTimeout(() => {
              self.center?.op("timer", {});
              fn();
            }, ms),
          clearTimeout: (handle) => deps.clock.clearTimeout(handle),
        },
        deliver: (notice) => {
          write({ t: "out", trace, kind: "notice", value: notice });
          deps.deliver(notice);
        },
        set: (name, value) => {
          write({ t: "out", trace, kind: "set", name, value: ref(value) });
          return deps.set(name, value);
        },
        remove: (prefix) => {
          write({ t: "out", trace, kind: "remove", name: prefix });
          return deps.remove(prefix);
        },
        upcoming: (planned) => {
          write({ t: "out", trace, kind: "upcoming", value: ref(planned) });
          deps.upcoming?.(planned);
        },
      };
      super(wrapped);
      self.center = this;
      this.self = self;
      this.trace = trace;
      this.realDeps = deps;
      write({ t: "center", trace, detectors: deps.detectors.map((d) => d.name) });
    }

    /** Notes an op, with what changed in the datasets, their read times and the settings since the last. */
    op(op: string, args: Record<string, unknown>): void {
      const deps = this.realDeps;
      const data: Record<string, string | null> = {};
      const fetched: Record<string, number | null> = {};
      for (const name of NAMES) {
        const value = deps.get(name as never);
        if (!this.shadow.has(name) || this.shadow.get(name) !== value) {
          this.shadow.set(name, value);
          data[name] = ref(value);
        }
        const at = deps.fetchedAt(name as never);
        if (!this.shadowFetched.has(name) || this.shadowFetched.get(name) !== at) {
          this.shadowFetched.set(name, at);
          fetched[name] = at;
        }
      }
      const settings = deps.settings();
      const settingsRef = settings === this.shadowSettings ? undefined : ref(settings);
      this.shadowSettings = settings;
      write({ t: "op", trace: this.trace, op, now: deps.clock.now(), data, fetched, ...(settingsRef ? { settings: settingsRef } : {}), ...args });
    }

    override async load(before?: Promise<unknown>): Promise<void> {
      await super.load(before);
      this.op("load", { ledger: this.self.ledger ?? null });
    }
    override start(): void {
      this.op("start", {});
      super.start();
    }
    override stop(): void {
      this.op("stop", {});
      super.stop();
    }
    override planNow(): void {
      this.op("planNow", {});
      super.planNow();
    }
    override flushNow(): void {
      this.op("flushNow", {});
      super.flushNow();
    }
    override observe(event: Parameters<InstanceType<typeof m.AlertCenter>["observe"]>[0]): void {
      if (event.type === "dataset") this.op("observe", { name: event.dataset.name, value: ref(event.dataset.value) });
      else if (event.type === "dataset.removed") this.op("removed", { name: event.name });
      super.observe(event);
    }
    override touched(name: Parameters<InstanceType<typeof m.AlertCenter>["touched"]>[0]): void {
      this.op("touched", { name });
      super.touched(name);
    }
    override markRead(): Promise<void> {
      this.op("markRead", {});
      return super.markRead();
    }
    override reset(): Promise<void> {
      this.op("reset", {});
      return super.reset();
    }
  }
  return { ...m, AlertCenter: NotedCenter };
});

vi.mock("../../../src/engine/alerts/phone", async (original) => {
  const m = await original<typeof import("../../../src/engine/alerts/phone")>();
  const pure = <F extends (...args: never[]) => unknown>(fn: string, f: F): F =>
    ((...args: unknown[]) => {
      const result = (f as (...a: unknown[]) => unknown)(...args);
      write({ t: "phone", fn, args: args.map((a) => ref(a)), out: result ?? null });
      return result;
    }) as F;
  return {
    ...m,
    phoneMessage: pure("phoneMessage", m.phoneMessage),
    phoneTime: pure("phoneTime", m.phoneTime),
    quietUntil: pure("quietUntil", m.quietUntil),
    sequenceId: pure("sequenceId", m.sequenceId),
    clickUrl: pure("clickUrl", m.clickUrl),
  };
});

vi.mock("../../../src/engine/alerts/tasks", async (original) => {
  const m = await original<typeof import("../../../src/engine/alerts/tasks")>();
  return {
    ...m,
    newTasks: wrapDetector(m.newTasks as AnyDetector),
    deadlineReminders: wrapDetector(m.deadlineReminders as AnyDetector),
    newTaskAlert: (task: unknown, now: number) => {
      const result = m.newTaskAlert(task as never, now);
      write({ t: "newTaskAlert", task: ref(task), now, out: result });
      return result;
    },
  };
});

vi.mock("../../../src/engine/alerts/schedule", async (original) => {
  const m = await original<typeof import("../../../src/engine/alerts/schedule")>();
  return { ...m, classSoon: wrapDetector(m.classSoon as AnyDetector), examAlerts: wrapDetector(m.examAlerts as AnyDetector) };
});
