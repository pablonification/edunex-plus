// Bug-ledger rule (docs/rust/bugs.toml 05c3a57f) about SIX's status when one of its pages changes, held as a property
// over the real TS engine reading the pretend SIX until crates/engine's runtime has the source status (`rust_test` owed).
import { describe, expect, it } from "vitest";
import { z } from "zod";
import type { DatasetName } from "../../../src/core/models";
import { createEngine } from "../../../src/engine/engine";
import { EngineError } from "../../../src/engine/errors";
import type { SixPages } from "../../../src/engine/sources/six/pages";
import { registerSixRecordFeeds } from "../../../src/engine/sources/six/records";
import type { Source } from "../../../src/engine/sources/source";
import { MemoryStorage, MemoryVault } from "../../pretend/memory";
import { PRETEND_SIX_COOKIE, SIX_ORIGIN } from "../../pretend/six";
import { PretendWorld } from "../../pretend/world";
import { gen, Random } from "./check";

const IDENTITY = { nim: "18223901", studentId: "2021000001", term: "2026-1" };

/** SIX's pages, each with a change to its layout the app can't read, and the datasets the page fills. */
const PAGES = [
  { path: /\/transkrip\/historis\/\d+$/, from: "<th>Kode</th>", to: "<th>Kode MK</th>", fills: ["six.transcript", "six.progress"] },
  { path: /\/keuangan$/, from: "<th class='text-left'>Semester</th>", to: "<th>Periode</th>", fills: ["six.bills"] },
] as const;
const ALL: DatasetName[] = ["six.transcript", "six.progress", "six.bills", "six.krs", "six.curriculum"];

async function signedIn() {
  const world = new PretendWorld({ now: "2026-10-11T09:00:00+07:00" });
  const pages: SixPages = {
    who: async () => IDENTITY,
    async page(path) {
      const response = await world.request({ method: "GET", url: `${SIX_ORIGIN}${path}`, headers: { cookie: PRETEND_SIX_COOKIE }, redirect: "manual" });
      if (response.status !== 200) throw new EngineError("Failed", `SIX answered ${response.status} for ${path}`);
      return response.body;
    },
  };
  const six: Source<{ cookie: string }> = {
    id: "six",
    session: z.object({ cookie: z.string() }),
    liveness: null,
    start: (context) => registerSixRecordFeeds(context, pages),
  };
  const engine = createEngine({
    transport: world,
    clock: world.clock,
    storage: new MemoryStorage(),
    vault: new MemoryVault(),
    version: "2.0.0-test",
    emit: () => undefined,
    random: () => 0.5,
    sources: [six],
  });
  await engine.load();
  engine.start();
  await engine.signIn("six", { cookie: PRETEND_SIX_COOKIE });
  return { world, engine, status: () => engine.snapshot().statuses.find((s) => s.source === "six")! };
}

describe("one changed SIX page (bugs.toml 05c3a57f)", () => {
  it("one changed SIX page marks only its own datasets changed, never the whole of SIX", async () => {
    const random = new Random(53_057);
    for (let run = 0; run < 8; run++) {
      // Which pages change, and whether a later read finds them back as they were.
      const [changed, back] = gen.tuple(gen.array(gen.integer({ min: 0, max: PAGES.length - 1 }), { maxLength: 2 }), gen.boolean())(random);
      const picked = [...new Set(changed)];
      const h = await signedIn();
      const before = h.engine.snapshot().datasets;
      for (const i of picked) h.world.six.changeLayout(PAGES[i]!.path, PAGES[i]!.from, PAGES[i]!.to);
      await h.engine.refresh("six");
      // SIX stays connected; each changed page names its own datasets, and nothing else is said to have changed.
      const status = h.status();
      expect(status.state, `run ${run}`).toBe("live");
      const named = (status.changedPages ?? []).flatMap((page) => page.datasets).sort();
      expect(named).toEqual(picked.flatMap((i) => PAGES[i]!.fills).sort());
      // Every dataset still holds what it showed.
      for (const name of ALL)
        expect(
          h.engine.snapshot().datasets.some((d) => d.name === name),
          name,
        ).toBe(before.some((d) => d.name === name));
      if (back) {
        for (const i of picked) h.world.six.changeLayout(PAGES[i]!.path, PAGES[i]!.to, PAGES[i]!.from);
        await h.engine.refresh("six");
        expect(h.status().changedPages).toBeUndefined();
      }
      h.engine.stop();
    }
  });
});
