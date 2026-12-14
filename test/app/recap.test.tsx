// @vitest-environment jsdom
// Kilas, the semester recap, in the window: Beranda offers it in the last weeks of a Term, by the same rule as the
// phone; the story is the page itself (src/recap), built into the screen with the Student's own numbers; its close
// button and Escape go back where the Student came from; "Share" copies the picture and "Save image" saves it,
// both through the main process, and a toast says so; the page's keys stay out of a dialog open over it; and with
// grades hidden the story carries no IPK. The real window code on the real engine and the pretend Edunex and SIX.
import { act } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { isPicture } from "../../src/recap/messages";
import { PretendWorld } from "../pretend/world";
import { openApp } from "./harness";

// jsdom draws nothing: the picture is a stand-in (a real, tiny PNG), as the page would hand it over.
const PICTURE = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYGBgAAAABQABh6FO1AAAAABJRU5ErkJggg==";
const drawn = vi.hoisted(() => ({ fails: false }));
vi.mock("../../src/recap/picture", async (original) => ({
  ...(await original<typeof import("../../src/recap/picture")>()),
  recapPicture: async () => {
    if (drawn.fails) throw new Error("recap: no canvas to draw on");
    return PICTURE;
  },
}));

let screen: Awaited<ReturnType<typeof openApp>> | null = null;
afterEach(() => {
  screen?.close();
  screen = null;
  drawn.fails = false;
});

/** The last week of lectures of the made-up Student's Term, and a morning in the middle of it. */
const IN_SEASON = "2026-12-07T09:00:00+07:00";
const MID_TERM = "2026-10-08T09:00:00+07:00";

const open = async (now: string) => {
  screen = await openApp({ world: new PretendWorld({ now }), signedIn: true, six: true });
  return screen;
};
const row = () => document.getElementById("home-kilas");
const page = () => document.querySelector<HTMLElement>("main [data-recap]");
const chapter = () => page()?.querySelector(".slide.active")?.getAttribute("data-id");
const title = () => document.querySelector("main h1")?.textContent;
/** A press on one of the page's own buttons: the page listens for clicks itself, outside React. */
async function press(selector: string) {
  const button = page()?.querySelector<HTMLElement>(selector);
  if (!button) throw new Error(`The page has no ${selector}`);
  await act(async () => {
    button.click();
    await screen!.wait(0);
  });
}
async function openKilas(now = IN_SEASON) {
  await open(now);
  await screen!.click(row()!);
  return screen!;
}

describe("Beranda's way in", () => {
  it("is there in the last weeks of the Term, in the phone's words, and opens the story", async () => {
    await open(IN_SEASON);
    expect(row()?.textContent).toContain("Kilas semester ini");
    expect(row()?.textContent).toContain("Semestermu dalam angka");
    await screen!.click(row()!);
    expect(page()?.classList.contains("recap")).toBe(true);
    expect(chapter()).toBe("cover");
    // The made-up Student's own name and Term, from the app's data.
    expect(page()?.textContent).toContain("Dimas");
    expect(page()?.textContent).toContain("2026/27");
  });

  it("isn't there in the middle of the Term", async () => {
    await open(MID_TERM);
    expect(screen!.text()).toContain("Mata kuliah semester ini");
    expect(row()).toBeNull();
  });
});

describe("the story in the window", () => {
  it("takes the keyboard when it opens, and its own keys move it", async () => {
    await openKilas();
    expect(document.activeElement).toBe(page());
    await screen!.key("ArrowDown");
    await screen!.key("ArrowDown");
    expect(chapter()).not.toBe("cover");
  });

  it("goes back to Beranda on Escape, and on its close button, leaving nothing of the page behind", async () => {
    await openKilas();
    await screen!.key("Escape");
    expect(page()).toBeNull();
    expect(row()).not.toBeNull();
    await screen!.click(row()!);
    await press("[data-act=close]");
    expect(page()).toBeNull();
    expect(document.querySelector(".recap")).toBeNull();
    expect(title()).toContain("Dimas");
  });

  it("leaves a dialog open over it its own keys: typing in quick search doesn't turn the story's chapters, and Escape closes only the search", async () => {
    await openKilas();
    await act(async () => {
      window.dispatchEvent(new KeyboardEvent("keydown", { key: "k", metaKey: true, bubbles: true }));
      await screen!.wait(0);
    });
    const box = document.querySelector<HTMLInputElement>("[role=dialog] input");
    expect(box).not.toBeNull();
    box!.focus();
    for (const key of [" ", "ArrowDown", "ArrowRight"]) {
      const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true });
      await act(async () => {
        box!.dispatchEvent(event);
        await screen!.wait(0);
      });
      // A space typed in the box stays a space.
      if (key === " ") expect(event.defaultPrevented).toBe(false);
    }
    expect(chapter()).toBe("cover");
    await screen!.key("Escape");
    // Escape closed the search, and only the search.
    expect(document.querySelector("[role=dialog] input")).toBeNull();
    expect(page()).not.toBeNull();
  });

  it("the sidebar keeps Beranda marked, and the top bar offers the way back", async () => {
    await openKilas();
    expect(document.querySelector("aside nav [aria-current=page]")?.textContent).toContain("Beranda");
    await screen!.click("Kembali ke Beranda");
    expect(page()).toBeNull();
  });
});

describe("sharing from the window", () => {
  it('Share copies the picture through the main process and says so, never "Sharing isn\'t ready yet"', async () => {
    await openKilas();
    await press("[data-act=share]");
    expect(screen!.recapPictures).toEqual([{ how: "copied", picture: PICTURE }]);
    expect(isPicture(screen!.recapPictures[0].picture)).toBe(true);
    expect(screen!.text()).toContain("Gambar disalin. Tempel di mana saja.");
    expect(page()?.querySelector(".toast.on")).toBeNull();
  });

  it("Save image saves it under a name made from the Term, and says the name; a closed dialog says nothing", async () => {
    await openKilas();
    await press("[data-act=save]");
    expect(screen!.recapPictures).toEqual([{ how: "saved", file: "kilas-2026-1.png", picture: PICTURE }]);
    expect(screen!.text()).toContain("Tersimpan: kilas-2026-1.png");
    expect(screen!.calls.find((call) => call.name === "recap.savePicture")?.input).toEqual({ term: "2026-1", picture: PICTURE });
    screen!.closeSaveDialog();
    await press("[data-act=save]");
    expect(screen!.recapPictures).toHaveLength(1);
    expect(page()?.querySelector(".toast.on")).toBeNull();
  });

  it("says so when the picture can't be drawn, and hands nothing over", async () => {
    await openKilas();
    drawn.fails = true;
    await press("[data-act=share]");
    expect(screen!.text()).toContain("Gambar tidak bisa disalin. Coba lagi.");
    await press("[data-act=save]");
    expect(screen!.text()).toContain("Gambar tidak bisa disimpan. Coba lagi.");
    expect(screen!.recapPictures).toEqual([]);
  });

  it("says so when the main process can't save or copy the picture it was handed", async () => {
    await openKilas();
    screen!.breakPictures();
    await press("[data-act=share]");
    expect(screen!.text()).toContain("Gambar tidak bisa disalin. Coba lagi.");
    expect(screen!.text()).not.toContain("Gambar disalin.");
    await press("[data-act=save]");
    expect(screen!.text()).toContain("Gambar tidak bisa disimpan. Coba lagi.");
    expect(screen!.text()).not.toContain("Tersimpan:");
    expect(screen!.calls.filter((call) => call.name.startsWith("recap.")).map((call) => call.name)).toEqual(["recap.copyPicture", "recap.savePicture"]);
    expect(screen!.recapPictures).toEqual([]);
  });
});

describe("hidden grades", () => {
  it("the story carries no IPK while grades are hidden, also when they are hidden while it shows", async () => {
    await openKilas();
    const shown = page()?.querySelector(".slide[data-id=share]")?.innerHTML ?? "";
    expect(shown).toMatch(/IPK/);
    await screen!.engineDoes(() => screen!.engine.updateSettings({ hideGrades: true }));
    expect(page()?.querySelector(".slide[data-id=share]")?.innerHTML ?? "").not.toMatch(/IPK/);
    // And opened again with grades still hidden.
    await screen!.key("Escape");
    await screen!.click(row()!);
    expect(page()?.querySelector(".slide[data-id=share]")?.innerHTML ?? "").not.toMatch(/IPK/);
  });

  it("the story on screen loses its IPK when grades are hidden, even once the app has no story to tell any more", async () => {
    // No Task this Term: the story is SIX's alone (attendance, SKS, the IPK), and goes with SIX.
    const world = new PretendWorld({ now: IN_SEASON });
    for (const id of world.edunex.tasks.keys()) world.edunex.tasks.set(id, []);
    screen = await openApp({ world, signedIn: true, six: true });
    await screen.apply({ type: "navigate", route: { screen: "recap" } });
    await screen.engineDoes(() => screen!.engine.signOut("six"));
    // The story the screen opened with stays, as it was.
    expect(page()?.querySelector(".slide[data-id=share]")?.innerHTML ?? "").toMatch(/IPK/);
    await screen.engineDoes(() => screen!.engine.updateSettings({ hideGrades: true }));
    expect(page()).not.toBeNull();
    expect(page()?.querySelector(".slide[data-id=share]")?.innerHTML ?? "").not.toMatch(/IPK/);
  });
});

describe("with no story to tell", () => {
  it("offers no way in, and the screen itself (an old link to it) says why on the app's own page", async () => {
    // A first-term Student with Edunex only and no Task yet.
    const world = new PretendWorld({ now: IN_SEASON });
    for (const id of world.edunex.tasks.keys()) world.edunex.tasks.set(id, []);
    screen = await openApp({ world, signedIn: true });
    expect(row()).toBeNull();
    await screen.apply({ type: "navigate", route: { screen: "recap" } });
    expect(page()).toBeNull();
    expect(title()).toBe("Kilas");
    expect(screen.text()).toContain("Belum ada yang bisa diceritakan");
    expect(screen.text()).toContain("Kilas muncul setelah semester ini punya cukup Tugas atau Kehadiran.");
  });
});
