// Bug-ledger rules (docs/rust/bugs.toml) about how the phone says a day inside a sentence
// (mobile/src/parts/day-word.ts), held as properties over generated moments. Each `it` title is the row's `test`.
import { describe, expect, it } from "vitest";
import { dayAt, dayWord, together } from "../../../mobile/src/parts/day-word";
import { makeFormat } from "../../../src/core/format";
import { type StringKey, translate, type Vars } from "../../../src/core/strings";
import { gen, holds } from "../../differential/properties/check";

const NOW = Date.parse("2026-10-08T10:00:00+07:00");
const MINUTE = 60_000;
const NBSP = " ";
const moment = gen.tuple(gen.constantFrom("id" as const, "en" as const), gen.integer({ min: -60 * 24 * 60, max: 60 * 24 * 60 }));

describe("a date's words on one line (bugs.toml 90047288)", () => {
  it("a date's words never split across two lines", () => {
    holds("date together", moment, ([lang, minutes]) => {
      const f = makeFormat(lang, NOW);
      const t = (key: StringKey, vars?: Vars) => translate(lang, key, vars);
      const at = NOW + minutes * MINUTE;
      const said = dayWord(f, t, at);
      // Beyond yesterday, today and tomorrow it's a date: no space a line could break at, the same words.
      if (Math.abs(f.dayOffset(at)) > 1) {
        expect(said).not.toContain(" ");
        expect(said.replaceAll(NBSP, " ")).toBe(f.relativeDay(at));
      }
      const date = f.relativeDay(at);
      expect(together(date)).not.toContain(" ");
      expect(together(date).replaceAll(NBSP, " ")).toBe(date);
    });
  });
});

describe("a day and its time on one line (bugs.toml c79c07e1)", () => {
  it("a day and its time said in a sentence are held together and never split across lines", () => {
    holds("day and time together", moment, ([lang, minutes]) => {
      const f = makeFormat(lang, NOW);
      const at = NOW + minutes * MINUTE;
      const day = `${f.weekdayShort(at)} ${f.dayMonth(at)}`;
      const held = dayAt(day, f.time(at));
      expect(held).not.toContain(" ");
      expect(held.replaceAll(NBSP, " ")).toBe(`${day}, ${f.time(at)}`);
    });
  });
});
