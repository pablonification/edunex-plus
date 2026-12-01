// Bug-ledger rule (docs/rust/bugs.toml 9e40a479) about the phone's own calendar (mobile/src/screens/schedule/
// phone-calendar.ts), held as a property against the same pretend phone calendar as test/mobile/phone-calendar.test.ts:
// added, the app reinstalled (its record of what it put there gone), added again in any order, a date is there once.
// Made-up events only.
import { beforeEach, describe, expect, it, vi } from "vitest";

const phone = vi.hoisted(() => {
  interface Event {
    id: string;
    calendarId: string;
    title: string;
    startDate: Date;
    endDate: Date;
  }
  const state = {
    access: "granted" as "granted" | "denied" | "undetermined",
    /** Times the system was asked for calendar access. */
    asked: 0,
    calendars: [] as { id: string; title: string }[],
    events: new Map<string, Event>(),
    files: new Map<string, string>(),
    next: 1,
  };
  const eventOf = (event: Event) => ({
    ...event,
    update: async (details: Partial<Event>) => void Object.assign(state.events.get(event.id) ?? {}, details),
    delete: async () => void state.events.delete(event.id),
  });
  const calendarOf = (calendar: { id: string; title: string }) => ({
    ...calendar,
    allowsModifications: true,
    source: { id: "local", isLocalAccount: true },
    listEvents: async () => [...state.events.values()].filter((e) => e.calendarId === calendar.id).map(eventOf),
    createEvent: async (details: { title: string; startDate: Date; endDate: Date }) => {
      const event = { id: `event-${state.next++}`, calendarId: calendar.id, title: details.title, startDate: details.startDate, endDate: details.endDate };
      state.events.set(event.id, event);
      return eventOf(event);
    },
    delete: async () => {
      state.calendars = state.calendars.filter((c) => c.id !== calendar.id);
      for (const event of [...state.events.values()]) if (event.calendarId === calendar.id) state.events.delete(event.id);
    },
  });
  const permission = () => ({ granted: state.access === "granted", canAskAgain: state.access === "undetermined" });
  return { state, eventOf, calendarOf, permission };
});

vi.mock("../../../mobile/node_modules/expo-calendar", () => ({
  EntityTypes: { EVENT: "event" },
  Availability: { FREE: "free", BUSY: "busy" },
  CalendarAccessLevel: { OWNER: "owner" },
  getCalendarPermissions: async () => phone.permission(),
  requestCalendarPermissions: async () => {
    phone.state.asked++;
    return phone.permission();
  },
  getCalendars: async () => phone.state.calendars.map(phone.calendarOf),
  getDefaultCalendarSync: () => ({ source: { id: "local" } }),
  createCalendar: async (details: { title: string }) => {
    const calendar = { id: `calendar-${phone.state.next++}`, title: details.title };
    phone.state.calendars.push(calendar);
    return phone.calendarOf(calendar);
  },
  ExpoCalendarEvent: {
    get: async (id: string) => {
      const event = phone.state.events.get(id);
      if (!event) throw new Error("no such event");
      return phone.eventOf(event);
    },
  },
}));
vi.mock("../../../mobile/node_modules/expo-file-system", () => ({
  Paths: { document: "document", cache: "cache" },
  File: class {
    private readonly path: string;
    constructor(dir: string, name: string) {
      this.path = `${dir}/${name}`;
    }
    get exists() {
      return phone.state.files.has(this.path);
    }
    textSync() {
      return phone.state.files.get(this.path) ?? "";
    }
    writeSync(text: string) {
      phone.state.files.set(this.path, text);
    }
    delete() {
      phone.state.files.delete(this.path);
    }
  },
}));
vi.mock("../../../mobile/node_modules/expo-sharing", () => ({}));
vi.mock("../../../mobile/node_modules/react-native", () => ({ Platform: { OS: "ios" }, Linking: {} }));

import { itbItem } from "../../../mobile/src/screens/schedule/calendar-plan";
import { addToPhoneCalendar, removePhoneCalendar } from "../../../mobile/src/screens/schedule/phone-calendar";
import { type Arbitrary, gen, Random } from "../../differential/properties/check";

const NOTHING = { from: 0, until: 0 };
const DATES = Array.from({ length: 6 }, (_, i) =>
  itbItem(
    {
      id: `made-up-${i}`,
      title: `Tanggal ${i % 3}`,
      firstDay: `2026-12-${String(10 + i).padStart(2, "0")}`,
      lastDay: `2026-12-${String(10 + i).padStart(2, "0")}`,
    },
    "Dari Kalender ITB",
  ),
);

/** `holds` for a predicate that awaits: same seeds, same message. */
async function holdsAsync<T>(name: string, arbitrary: Arbitrary<T>, predicate: (value: T) => Promise<unknown>, runs = 100): Promise<void> {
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

beforeEach(async () => {
  phone.state.access = "granted";
  await removePhoneCalendar();
  phone.state.calendars = [];
  phone.state.events.clear();
  phone.state.files.clear();
});

describe("the phone's calendar after a reinstall (bugs.toml 9e40a479)", () => {
  it("adding to the phone's calendar reuses an unrecorded event with the same title and start, never copies it", async () => {
    // Rounds of adding some dates, with the app's record lost before some of them (a reinstall).
    const rounds = gen.array(gen.tuple(gen.array(gen.integer({ min: 0, max: DATES.length - 1 }), { minLength: 1, maxLength: 4 }), gen.boolean()), {
      minLength: 2,
      maxLength: 5,
    });
    await holdsAsync("calendar reinstall", rounds, async (plan) => {
      await removePhoneCalendar();
      phone.state.calendars = [];
      phone.state.events.clear();
      phone.state.files.clear();
      const added = new Set<number>();
      for (const [picks, reinstalled] of plan) {
        if (reinstalled) phone.state.files.clear();
        await addToPhoneCalendar(
          picks.map((i) => DATES[i]!),
          new Set(),
          NOTHING,
        );
        for (const i of picks) added.add(i);
        // Each date added, once, however often added and whatever the app forgot.
        const events = [...phone.state.events.values()];
        const keys = events.map((e) => `${e.title}|${e.startDate.getTime()}`);
        expect(new Set(keys).size).toBe(keys.length);
        expect(events).toHaveLength(added.size);
      }
    });
  });
});
