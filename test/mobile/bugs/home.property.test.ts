// Bug-ledger rules (docs/rust/bugs.toml) about Beranda on the phone (mobile/src/screens/home), held as properties over
// generated states of the first read. Each `it` title is the row's `test`.
import { describe, expect, it } from "vitest";
import { nowHold } from "../../../mobile/src/screens/home/now-hold";
import { gen, holds } from "../../differential/properties/check";

/** The first read moving on: each step a source joining, the official name arriving, a card showing up. */
const states = gen.array(gen.tuple(gen.boolean(), gen.boolean(), gen.boolean(), gen.boolean()), { minLength: 1, maxLength: 10 });
const draw = ([reading, official, hasCard, sixComing]: [boolean, boolean, boolean, boolean]) => ({
  state: { reading, official, hasCard, sixComing },
  hold: nowHold({ reading, official, hasCard, sixComing }),
});

describe("the now card during the first read (bugs.toml 7ce6f7a3, 44ed7eb2)", () => {
  it("during the first read the now card shows only an official course name and holds its line still", () => {
    holds("now card name and line", states, (steps) => {
      for (const { state, hold } of steps.map(draw)) {
        // A name shows while reading only when it's the official one: Edunex's never swaps to SIX's in view.
        if (state.reading && state.hasCard) expect(hold.name).toBe(!state.official);
        // The line, the minutes and the button wait until the read is in; then nothing is held.
        expect(hold.line).toBe(state.reading && state.hasCard);
        if (!state.reading) expect(hold).toEqual({ name: false, line: false, shape: false });
      }
    });
  });

  it("Beranda's now card holds its class still while the first read runs", () => {
    holds("now card holds still", states, (steps) => {
      for (const { state, hold } of steps.map(draw)) {
        // While reading, a card shown keeps its line held, whatever arrives; with no card yet but SIX coming, its shape stands.
        if (state.reading) expect(hold.line || !state.hasCard).toBe(true);
        expect(hold.shape).toBe(state.reading && !state.hasCard && state.sixComing);
        expect(hold.name && !hold.line).toBe(false);
      }
    });
  });
});
