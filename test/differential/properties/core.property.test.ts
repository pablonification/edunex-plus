// The first rules from the bug ledger (docs/rust/bugs.toml) held as properties over the TS core, before any Rust: each
// `it` title is the row's `test`, and the Rust port reuses the same rule (and, through the differential harness, the
// same cases) once crates/core has the function. Pure functions only: no clock, no network.
import { describe, expect, it } from "vitest";
import { unreadDaysAhead } from "../../../src/core/attendance";
import { COURSE_PALETTE, isCourseColorId, type PaletteId, resolveCourseColors, withRemembered } from "../../../src/core/course-colors";
import { materialKind, uploadExtension } from "../../../src/core/course-materials";
import { firstScan } from "../../../src/core/first-scan";
import * as desktop from "../../../src/core/intl";
import * as phone from "../../../src/core/intl.native";
import type { CourseColors, SourceState } from "../../../src/core/models";
import type { Saved } from "../../../src/core/saved";
import { gen, holds } from "./check";

const IDS = COURSE_PALETTE.map((c) => c.id) as PaletteId[];
const code = gen.map(gen.tuple(gen.constantFrom("II", "PL", "DK", "KU", "MA", "FI"), gen.integer({ min: 1000, max: 1012 })), ([p, n]) => `${p}${n}`);

/** A term's codes and what's saved: some picks, some remembered colors (a few not in the palette any more). */
const term = gen.map(
  gen.tuple(
    gen.array(code, { minLength: 0, maxLength: 14 }),
    gen.array(gen.tuple(code, gen.constantFrom<string>(...IDS, "teal")), { maxLength: 4 }),
    gen.array(gen.tuple(code, gen.constantFrom<string>(...IDS, "grey")), { maxLength: 8 }),
  ),
  ([codes, picks, automatic]) => ({
    codes,
    saved: {
      picks: Object.fromEntries(picks.map(([c, color], at) => [c, { color, at }])),
      automatic: Object.fromEntries(automatic),
    } as CourseColors,
  }),
);

describe("course colors (bugs.toml 6be6b48f)", () => {
  it("a course keeps its colour unless the Student picks one, and no two courses of a term share one while colours last", () => {
    holds("course colours", term, ({ codes, saved }) => {
      const { colors } = resolveCourseColors(codes, saved);
      expect([...colors.keys()].sort()).toEqual([...new Set(codes)].sort());
      for (const [c, color] of colors) {
        const pick = saved.picks[c]?.color;
        if (isCourseColorId(pick)) expect(color).toEqual({ id: pick, picked: true });
        else expect(color.picked).toBe(false);
      }
      // No picks to collide with and no more courses than colours: every course its own colour.
      const unpicked = [...colors.entries()].filter(([, color]) => !color.picked).map(([, color]) => color.id);
      const pickedIds = new Set([...colors.values()].filter((color) => color.picked).map((color) => color.id));
      if (colors.size <= IDS.length) expect(new Set(unpicked).size).toBe(unpicked.length);
      if (colors.size <= IDS.length) for (const id of unpicked) expect(pickedIds.has(id)).toBe(false);
      // Once remembered, nothing moves by itself: the same term resolves to the same colours and remembers nothing new.
      const remembered = withRemembered(codes, saved);
      const again = resolveCourseColors(codes, remembered);
      expect(again.colors).toEqual(colors);
      expect(again.remember).toEqual({});
      // A course added later takes a colour of its own and moves no other.
      const added = resolveCourseColors([...codes, "ZZ9999"], remembered);
      for (const [c, color] of colors) expect(added.colors.get(c)).toEqual(color);
    });
  });
});

describe("phone words equal Intl's (bugs.toml 71f33c85)", () => {
  const value = gen.integer({ min: -30, max: 30 });
  const unit = gen.constantFrom("minute" as const, "hour" as const, "day" as const);
  it("plural, relative-time and list words on the phone equal Intl's for both languages", () => {
    holds(
      "phone intl",
      gen.tuple(gen.constantFrom("id" as const, "en" as const), value, unit, gen.array(gen.string({ minLength: 1, maxLength: 6 }), { maxLength: 5 })),
      ([lang, n, u, items]) => {
        expect(phone.pluralOf(lang)(n)).toBe(desktop.pluralOf(lang)(n));
        expect(phone.relativeTime(lang)(n, u)).toBe(desktop.relativeTime(lang)(n, u));
        const locale = lang === "id" ? "id-ID" : "en-GB";
        expect(phone.listOf(locale)(items)).toBe(desktop.listOf(locale)(items));
      },
    );
  });
});

describe("upload extensions (bugs.toml ff1c26c6)", () => {
  it("an Edunex upload typed by its extension downloads with that extension", () => {
    const type = gen.string({ chars: "abcdefghijklmnopqrstuvwxyz0123456789-", minLength: 1, maxLength: 7 });
    holds("upload extension", type, (t) => {
      const ext = uploadExtension(t);
      if (materialKind(t) === "file" && t !== "file") expect(ext).toBe(`.${t}`);
      else expect(ext).toBeNull();
      // An extension is a file's: never one of Edunex's own kinds (a note, a link, a class call).
      if (ext !== null) expect(["text", "url", "zoom", "ms-teams", "google-meet", "webex", "cloudx", "video"]).not.toContain(t);
    });
  });
});

describe("unread SIX days (bugs.toml 11e0ed6c)", () => {
  const DAY = 86_400_000;
  const base = Date.parse("2026-10-05T00:00:00+07:00");
  const dayOf = (ms: number) => new Date(ms + 7 * 3_600_000).toISOString().slice(0, 10);
  it("a day with a class SIX shows but the app can't read is never called free", () => {
    const run = gen.tuple(gen.integer({ min: 0, max: 13 * 24 }), gen.array(gen.integer({ min: 0, max: 13 }), { maxLength: 6 }));
    holds("unread days", run, ([hour, days]) => {
      const now = base + hour * 3_600_000;
      const unread = days.map((d) => ({ day: dayOf(base + d * DAY), row: "Kuliah", code: null }));
      const ahead = unreadDaysAhead(unread, [], now);
      const today = dayOf(now);
      // Sorted, each once, each one of the unread days, none before today.
      expect(ahead).toEqual([...new Set(ahead)].sort());
      for (const day of ahead) expect(day >= today && unread.some((u) => u.day === day)).toBe(true);
      // Every unread day after today is said: the app never calls it free.
      for (const u of unread) if (u.day > today) expect(ahead).toContain(u.day);
    });
  });
});

describe("the first scan's unread line (bugs.toml 57d4183452)", () => {
  it("a changed page of SIX's public catalog is named as the catalog in the first scan, never ITB's calendar", () => {
    const states: SourceState[] = ["live", "offline", "changed", "expired"];
    const run = gen.tuple(gen.constantFrom(...states), gen.boolean(), gen.array(gen.constantFrom("ok", "changed", "missing"), { maxLength: 4 }));
    holds("unread catalog", run, ([state, calendar, programs]) => {
      const saved = {
        ...(calendar ? { "itb.calendar": { events: [] } } : {}),
        "itb.catalog": { programs: programs.map((p, at) => ({ code: String(at), state: p })) },
      } as unknown as Saved;
      const statuses = [{ source: "itb" as const, state, updatedAt: 0, detail: null }];
      const unread = firstScan({ saved, statuses, targets: { attendanceTarget: 80, attendanceTargets: {} }, now: 0 }).find((f) => f.kind === "unread");
      const itb = unread?.kind === "unread" ? unread.parts.find((p) => p.source === "itb") : undefined;
      const catalogChanged = programs.includes("changed");
      // With the calendar read, a changed catalog page is what the line names: the catalog, never the calendar.
      if (calendar && itb) expect(itb.missing).toEqual([]);
      if (calendar && itb && catalogChanged) expect(itb).toMatchObject({ catalog: true });
      // Without the calendar, the calendar is what's missing, and the catalog isn't blamed for it.
      if (!calendar && itb) expect([itb.missing, "catalog" in itb]).toEqual([["itb.calendar"], false]);
      // A source that reads fine says nothing.
      if (state === "live" && calendar) expect(itb).toBeUndefined();
    });
  });
});
