// Bug-ledger rules (docs/rust/bugs.toml) about the phone's shell (mobile/src/shell), held as properties over generated
// inputs. Each `it` title is the row's `test`.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { demoClock } from "../../../mobile/src/shell/demo-clock";
import { gen, holds } from "../../differential/properties/check";

const MINUTE = 60_000;

describe("the demo's clock (bugs.toml 4d7a8269)", () => {
  beforeEach(() => vi.useFakeTimers({ now: Date.parse("2026-11-03T10:00:00+07:00") }));
  afterEach(() => vi.useRealTimers());

  it("the demo build's screens read the demo clock's offset live, so a jump shows within a second", () => {
    // The demo's world moving on its own (played on fast, or jumped to a scenario's moment), the phone's time too.
    const steps = gen.array(gen.tuple(gen.integer({ min: -600, max: 600 }), gen.integer({ min: 0, max: 90 })), { minLength: 1, maxLength: 8 });
    holds(
      "demo clock",
      steps,
      (jumps) => {
        let offset = Date.parse("2026-10-08T07:30:00+07:00") - Date.now();
        const clock = demoClock(() => offset);
        const heard = vi.fn();
        const stop = clock.subscribe(heard);
        for (const [minutes, seconds] of jumps) {
          const before = clock.now();
          offset += minutes * MINUTE;
          vi.advanceTimersByTime(seconds * 1_000 + 1_000);
          const world = Date.now() + offset;
          // Within a second the screens are on the demo's minute, and told when it's a new one.
          expect(Math.floor(clock.now() / MINUTE)).toBe(Math.floor(world / MINUTE));
          if (Math.floor(world / MINUTE) !== Math.floor(before / MINUTE)) expect(heard).toHaveBeenCalled();
          heard.mockClear();
        }
        stop();
      },
      100,
    );
  });
});
