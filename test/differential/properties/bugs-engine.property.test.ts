// Bug-ledger rules (docs/rust/bugs.toml) whose code is still TS-only in src/engine: held here as properties until
// crates/engine has it (each row's `rust_test` is owed). Each `it` title is the row's `test`.
import { describe, expect, it } from "vitest";
import type { UpdateNotice } from "../../../src/core/models";
import type { Clock } from "../../../src/engine/clock";
import { AnswerError, EngineError } from "../../../src/engine/errors";
import type { Transport } from "../../../src/engine/http/transport";
import { type Kept, KeptPages } from "../../../src/engine/report/kept-pages";
import { buildReport } from "../../../src/engine/report/report";
import { nameForms, Replacements, studentNumbers } from "../../../src/engine/report/scrub";
import { createUpdateCheck } from "../../../src/engine/updates";
import { startEngine } from "../../engine/harness";
import { PRETEND_TOKEN } from "../../pretend/edunex";
import { MemoryStorage } from "../../pretend/memory";
import { type Arbitrary, gen, holds, Random } from "./check";

/** `holds` for a predicate that awaits: same seeds, same message. */
async function holdsAsync<T>(name: string, arbitrary: Arbitrary<T>, predicate: (value: T) => Promise<unknown>, runs = 200): Promise<void> {
  const seed = Number(process.env.PROPERTY_SEED ?? [...name].reduce((h, c) => Math.imul(h ^ c.charCodeAt(0), 16777619) >>> 0, 2166136261));
  const random = new Random(seed);
  for (let run = 0; run < runs; run++) {
    const value = arbitrary(random);
    try {
      await predicate(value);
    } catch (error) {
      expect.fail(
        `"${name}" fails on run ${run} (PROPERTY_SEED=${seed}) for ${JSON.stringify(value)}: ${error instanceof Error ? error.message : String(error)}`,
      );
    }
  }
}

const quietClock: Clock = { now: () => 1_791_421_920_000, setTimeout: () => ({ id: 0 }), clearTimeout: () => {} };
const APK = /\.apk$/i;

describe("the phone's update check (bugs.toml e6a4bb89)", () => {
  const files = gen.array(
    gen.constantFrom("EdunexPlus.apk", "edunex-plus-arm64.APK", "EdunexPlus-Setup.exe", "EdunexPlus.dmg", "edunex-plus.AppImage", "latest.yml"),
    { maxLength: 3 },
  );
  const release = gen.tuple(gen.integer({ min: 0, max: 60 }), gen.boolean(), files);
  const run = gen.tuple(gen.boolean(), gen.array(release, { minLength: 1, maxLength: 5 }), gen.integer({ min: 0, max: 30 }));

  it("an update check offers only a release that carries the app's own installable file", async () => {
    await holdsAsync("phone update", run, async ([prerelease, releases, at]) => {
      // A pre-release reads the whole list; a release reads GitHub's latest (the list's first).
      const version = prerelease ? `0.1.0-alpha.${at}` : `0.${at}.0`;
      // Each release its own tag.
      const numbered = releases.map(([n, pre, assets], i) => [n + 100 * i, pre, assets] as [number, boolean, string[]]);
      const tag = ([n, pre]: [number, boolean, string[]]) => (prerelease ? `v0.1.0-alpha.${n}` : pre ? `v0.${n}.0-rc.1` : `v0.${n}.0`);
      const body = prerelease
        ? numbered.map((r) => ({ tag_name: tag(r), draft: false, assets: r[2].map((name) => ({ name })) }))
        : { tag_name: tag(numbered[0]!), draft: false, prerelease: false, assets: numbered[0]![2].map((name) => ({ name })) };
      const transport: Transport = { request: async () => ({ status: 200, headers: {}, body: JSON.stringify(body), url: "" }) } as unknown as Transport;
      let published: UpdateNotice | null | undefined;
      const check = createUpdateCheck({
        transport,
        clock: quietClock,
        storage: new MemoryStorage(),
        version,
        userAgent: "EdunexPlus/test",
        asset: APK,
        publish: async (notice) => {
          published = notice;
        },
      });
      await check.checkNow();
      if (published) {
        // What's offered is a release that carries the phone's file.
        const offered = (prerelease ? numbered : [numbered[0]!]).find((r) => tag(r).replace(/^v/, "") === published!.version);
        expect(offered).toBeDefined();
        expect(offered![2].some((name) => APK.test(name))).toBe(true);
      }
    });
  });
});

describe("SIX's role menu in a report (bugs.toml 19b8dfa6)", () => {
  it("a report keeps no number from SIX's role menu, an applicant's number included", () => {
    // SIX's role menu: each role a link with its own number, and its label with the number again.
    const role = gen.tuple(
      gen.constantFrom(["calonmhs", "Calon Mahasiswa"], ["mahasiswa", "Mahasiswa"], ["alumni", "Alumni"]),
      gen.string({ chars: "0123456789", minLength: 6, maxLength: 12 }),
      gen.string({ chars: " \n", minLength: 0, maxLength: 3 }),
    );
    holds("role menu numbers", gen.array(role, { minLength: 1, maxLength: 3 }), (roles) => {
      const menu = roles
        .map(
          ([[context, label], n, space]) =>
            `<li ><a href="/home?context=${context}:${n}"><span class="fa fa-user fa-fw"></span> ${label}${space}- ${n}${space}</a></li>`,
        )
        .join("");
      const found = studentNumbers(`<ul class="dropdown-menu" role="menu">${menu}</ul>`);
      // Every role's number is one to take out, whatever it's shaped like.
      for (const [, n] of roles) expect(found).toContain(n);
    });
  });
});

describe("the Student's name in a report's file links (bugs.toml b254fbfb)", () => {
  it("a problem report never carries the student's name, even inside a file link", () => {
    // Made-up names; a file link names a file as the website saves it: the name joined by -, _, . or nothing, in any case.
    const PARTS = ["Wahyu", "Rahmat", "Sakti", "Hidayatullah", "Putri", "Ayunda", "Kusuma", "Wardhana"];
    const run = gen.tuple(
      gen.array(gen.constantFrom(...PARTS), { minLength: 2, maxLength: 3 }),
      gen.constantFrom("-", "_", ".", "", " "),
      gen.constantFrom("as" as const, "upper" as const, "lower" as const),
      gen.constantFrom("Tugas 2.pdf", "Laporan.docx", "UTS.zip"),
    );
    holds("name in a link", run, ([parts, joint, written, file]) => {
      const real = [...new Set(parts)].join(" ");
      if (!real.includes(" ")) return;
      const joined = real.split(" ").join(joint);
      const shown = written === "upper" ? joined.toUpperCase() : written === "lower" ? joined.toLowerCase() : joined;
      const link = `https://edunexfixture.blob.core.windows.net/edunex/fixture-5/${encodeURI(`${shown}_${file}`)}`;
      const replacements = new Replacements();
      for (const [form, fake] of nameForms(real, "Dimas Pratama")) replacements.add(form, fake);
      const sent = replacements.apply(decodeURI(link));
      // No form of the name is left in the link, however the file joined it.
      expect(sent.toLowerCase()).not.toContain(joined.toLowerCase());
    });
  });
});

describe("the answer a problem report keeps (bugs.toml 8305611f)", () => {
  it("a problem report keeps the Edunex answer that failed its check, not the last answer read", async () => {
    // The Tasks feed reads every course's list; one answer fails its check, and the read goes on past it.
    const run = gen.tuple(gen.integer({ min: 1, max: 6 }), gen.integer({ min: 0, max: 5 }));
    await holdsAsync("kept answer", run, async ([courses, at]) => {
      const failed = Math.min(at, courses - 1);
      const answers = Array.from({ length: courses }, (_, i) => ({
        url: `https://api-edunex.cognisia.id/course/tasks?course_id=${9000 + i}`,
        status: 200,
        body: JSON.stringify({ data: [{ id: i, attributes: i === failed ? { name: null } : { name: `Tugas ${i}` } }] }),
        check: () => undefined,
      }));
      const kept = new KeptPages();
      await kept
        .during({ feed: "edunex.tasks", shows: ["edunex.tasks"], now: () => 1, current: () => true }, async (notes) => {
          for (const answer of answers) notes.saw(answer);
          throw new AnswerError(new EngineError("VendorChanged", `/course/tasks: 0.name Expected string, received null`), answers[failed]!);
        })
        .catch(() => undefined);
      // The one answer that failed, whatever came after it.
      expect(kept.list()[0]?.pages.map((page) => page.url)).toEqual([answers[failed]!.url]);
    });
  });
});

describe("a cut row in a report (bugs.toml 7aeb271b)", () => {
  it("a report's cut row ends in '…' with no half word or number before it", async () => {
    // A row the app kept cut at its length: words, then a cell cut inside a number or a word.
    const run = gen.tuple(
      gen.array(gen.constantFrom("Tagihan", "menunggu", "verifikasi", "1 - Ganjil", "Rp"), { minLength: 1, maxLength: 4 }),
      gen.constantFrom("5.4", "10.500", "Fakul", "3,2", "2026-0", "AB"),
      gen.constantFrom(" · ", " "),
    );
    await holdsAsync("cut row", run, async ([words, half, gap]) => {
      const row = `${words.join(" ")}${gap}${half}…`;
      const kept: Kept = {
        feed: "six.bills",
        kind: "skipped",
        check: "x",
        rows: [{ row, why: "x" }],
        datasets: ["six.bills"],
        affects: ["six.bills"],
        pages: [],
        at: 1,
        lastGoodAt: null,
      } as unknown as Kept;
      const report = await buildReport({
        kept: [kept],
        about: {},
        get: () => undefined,
        fetchedAt: () => null,
        statuses: [],
        log: [],
        version: "test",
        now: 1,
        seed: 1,
      } as never);
      const sent = report.problems[0]!.rows[0]!.row;
      // Still cut, and the half that no scrubbing rule knows is gone: only whole words before the "…".
      expect(sent.endsWith("…")).toBe(true);
      expect(sent).not.toContain(`${half}…`);
      expect(/[\s·]…$/.test(sent)).toBe(true);
    });
  });
});

describe("the first-run scan after signing out (bugs.toml 83f36e50)", () => {
  it("signing out of everything resets the first-run scan for the next Student", async () => {
    // A Student's settings, signed out of one source at a time or all at once.
    const run = gen.tuple(
      gen.array(gen.constantFrom("edunex" as const, "six" as const), { maxLength: 2 }),
      gen.boolean(),
      gen.constantFrom("light", "dark", "system"),
    );
    await holdsAsync(
      "first scan after sign-out",
      run,
      async ([oneByOne, scanned, theme]) => {
        const h = await startEngine();
        await h.engine.signIn("edunex", { token: PRETEND_TOKEN });
        await h.engine.updateSettings({ firstScanDone: scanned, theme: theme as never });
        // Signing out of one source is the same Student: their first scan stays done.
        for (const source of oneByOne) {
          await h.engine.signOut(source);
          expect(h.engine.snapshot().settings.firstScanDone).toBe(scanned);
        }
        // Out of everything: the next Student gets their own first scan; what isn't the Student's stays.
        await h.engine.signOut();
        expect(h.engine.snapshot().settings).toMatchObject({ firstScanDone: false, theme });
        h.engine.stop();
      },
      12,
    );
  });
});
