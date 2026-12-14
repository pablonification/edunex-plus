// Seam 2: the real window code (src/app) on a fake bridge. Behind the bridge
// runs the real engine against the pretend Edunex, so screens get real app
// models and events, exactly as they would through Electron's IPC.

import { createHash } from "node:crypto";
import { act } from "react";
import { createRoot } from "react-dom/client";
import { App } from "../../src/app/app";
import { type BridgeApi, createBridge } from "../../src/app/bridge";
import type { UiClock } from "../../src/app/i18n";
import { preloadAll } from "../../src/app/later";
import { AppStore } from "../../src/app/store";
import { skipAnimations } from "../../src/app/ui/motion/animate";
import { type ActionName, type ActionResult, Actions, type AppSnapshot, type Event } from "../../src/core/contract";
import { planOfflineFiles } from "../../src/core/course-materials";
import { isOfficialUrl, isWebLink } from "../../src/core/links";
import { type SourceId, type UpdateBlock, UpdateNotice } from "../../src/core/models";
import { phoneCalendar } from "../../src/core/phone-calendar";
import { handInHandlers, type LocalFile } from "../../src/desktop/hand-in";
import { readFile } from "../../src/desktop/remote-files";
import { reportHandlers } from "../../src/desktop/report";
import { createUpdater, followAutoUpdates, type UpdateKind } from "../../src/desktop/self-update";
import { signInToBoth } from "../../src/desktop/signin-both";
import { AppLog } from "../../src/engine/app-log";
import { createEngine, type Engine } from "../../src/engine/engine";
import { EngineError, isEngineError } from "../../src/engine/errors";
import { pictureFileName } from "../../src/recap/messages";
import { PRETEND_TOKEN } from "../pretend/edunex";
// The PDF viewer and pdf.js load on first use; here they're loaded already (below), so opening a PDF settles within a click.
import "../../src/app/ui/pdf-viewer";
import { preparePdf } from "../../src/app/ui/pdf-engine";
import { MemoryStorage, MemoryVault } from "../pretend/memory";
import { PretendNtfy } from "../pretend/ntfy";
import { PRETEND_RELAY } from "../pretend/relay";
import { PRETEND_SIX_COOKIE } from "../pretend/six";
import { PretendWorld } from "../pretend/world";
import { assertTidyFacts } from "./tidy-facts";

await preparePdf();

// Popovers place themselves with floating-ui, which asks every ancestor whether it
// matches ":popover-open" or ":modal". jsdom's selector engine doesn't know those and
// rebuilds itself on each call, turning one open popover into seconds of work. No
// element here is ever in the top layer, so answer them at once.
if (typeof Element !== "undefined") {
  const matches = Element.prototype.matches;
  Element.prototype.matches = function (this: Element, selector: string) {
    return selector === ":popover-open" || selector === ":modal" ? false : matches.call(this, selector);
  };
}

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
// JS animation finishes at once: a toast or a row that leaves is gone when the test looks, as
// Radix overlays already are (jsdom never runs their CSS animations).
skipAnimations(true);
// Radix positions tooltips with ResizeObserver, which jsdom lacks.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
} as unknown as typeof ResizeObserver;
// Pictures read in from Edunex's storage show from memory through object URLs, which jsdom can't make.
let objectUrls = 0;
URL.createObjectURL = () => `blob:app://edunex-plus/${++objectUrls}`;
URL.revokeObjectURL = () => undefined;

// The writing box (ProseMirror) measures text to keep the cursor in view; jsdom measures nothing.
if (typeof Range !== "undefined" && !Range.prototype.getClientRects) {
  const none = { top: 0, left: 0, right: 0, bottom: 0, width: 0, height: 0, x: 0, y: 0, toJSON: () => ({}) };
  Range.prototype.getClientRects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect = () => none as DOMRect;
}

export interface Options {
  world?: PretendWorld;
  storage?: MemoryStorage;
  vault?: MemoryVault;
  /** Sign in to Edunex before the window opens. */
  signedIn?: boolean;
  /** Sign in to SIX before the window opens. */
  six?: boolean;
  /** Start the engine's own rhythm (default true). */
  start?: boolean;
  /** What the Student does in the sign-in window. */
  signInWindow?: "completes" | "closes";
  /**
   * What the app's own quiet try for the other system finds, right after the Student signs in to one:
   * Microsoft's session, so it connects by itself, or Microsoft asking for the Student, so it gives up
   * (the default, so each test connects what it means to).
   */
  microsoft?: "remembers" | "asks";
  vaultMode?: AppSnapshot["vault"];
  /** Run the packaged app's "new version available" check against the pretend GitHub. */
  checkForUpdates?: boolean;
  /** Let the first-run scan open by itself, as for a new Student (default: already seen, so it doesn't cover the screen under test). */
  firstScan?: boolean;
  /** Let the guide offer its tour, as after a new Student's first sign-in (default: already taken, so it doesn't sit over the screen under test). */
  guide?: boolean;
  /** The system the window runs on (default macOS). */
  platform?: AppSnapshot["platform"];
  /** Where the phone's messages go (default: a pretend ntfy of its own). */
  ntfy?: PretendNtfy;
  /** Why this copy can't update itself (default: it can, as an Apple-silicon Mac app in Applications). */
  updateBlocked?: UpdateBlock;
  /** "Perbarui otomatis" (default: on, as on a first start). */
  autoUpdate?: boolean;
  /** Problem reports can go to the pretend relay ("Kirim"); none by default, never the real one. */
  relay?: boolean;
}

export async function openApp(options: Options = {}) {
  const world = options.world ?? new PretendWorld();
  const storage = options.storage ?? new MemoryStorage();
  const vault = options.vault ?? new MemoryVault();
  const ntfy = options.ntfy ?? new PretendNtfy();
  const listeners = new Set<(event: unknown) => void>();
  /** Main's "Perbarui otomatis", once the updater is there. */
  let autoUpdates: ReturnType<typeof followAutoUpdates> | null = null;
  /** The app's own log, which main and the engine share. */
  const log = new AppLog(() => world.clock.now());
  const engine: Engine = createEngine({
    transport: world,
    clock: world.clock,
    storage,
    vault,
    version: "2.0.0-test",
    checkForUpdates: options.checkForUpdates,
    phone: { ntfy: ntfy.send, newTopic: ntfy.newTopic },
    random: () => 0.5,
    log,
    relay: options.relay ? PRETEND_RELAY : "",
    os: () => "macOS 15.3 (arm64)",
    emit: (event: Event) => {
      autoUpdates?.onEvent(event);
      for (const listener of listeners) listener(event);
    },
  });
  // A first start: the tests read the screens in Bahasa Indonesia, which a Student picks in Settings.
  const firstStart = (await storage.read("state.json")) === null;
  await engine.load();
  if (firstStart) await engine.updateSettings({ lang: "id" });
  if (options.autoUpdate !== undefined) await engine.updateSettings({ autoUpdate: options.autoUpdate });
  if (!options.firstScan) await engine.updateSettings({ firstScanDone: true });
  if (!options.guide) await engine.updateSettings({ guideDone: true });
  if (options.start !== false) engine.start();

  /** SIX is read at human pace (a page every two seconds): the fake clock runs until the work is done. */
  const meanwhile = async <T,>(work: Promise<T>): Promise<T> => {
    let done = false;
    const watched = work.finally(() => {
      done = true;
    });
    watched.catch(() => undefined);
    for (let second = 0; second < 600; second++) {
      await new Promise((resolve) => setImmediate(resolve));
      if (done) break;
      await world.clock.advance(1_000);
    }
    return watched;
  };
  const sessionFor = (source: SourceId) => (source === "six" ? { cookie: PRETEND_SIX_COOKIE } : { token: PRETEND_TOKEN });
  if (options.signedIn) await engine.signIn("edunex", sessionFor("edunex"));
  if (options.six) await meanwhile(engine.signIn("six", sessionFor("six")));

  const calls: { name: ActionName; input: unknown }[] = [];
  /** What the system file picker gives the next time it opens (the Student's choice); nothing = cancelled. */
  let nextPick: LocalFile[] = [];
  /** Calendar files the Student saved, in order. */
  const exported: string[] = [];
  /** PDFs the Student filled in and saved a copy of, in order (their content as text). */
  const savedCopies: { name: string; text: string }[] = [];
  let saveDialogCloses = false;
  let pictureFails = false;
  /** Kilas's pictures as the window handed them to the main process: saved (under the name the main process builds) or copied. */
  const recapPictures: { how: "saved" | "copied"; file?: string; picture: string }[] = [];
  /** What the Student put on the clipboard, in order. */
  const copied: string[] = [];
  /** Files downloaded so far: main opens the copy it downloaded before instead of downloading again. */
  const downloaded = new Set<string>();
  /** What "Unduh" saved, by address: on this computer from then on. */
  const downloadedNames = new Map<string, string>();
  /** The system can't open links (no browser set, the OS refused). */
  let linksFail = false;
  /** The app a file opens in is still starting, until the test lets it (`holdOpening`). */
  let opening: Promise<void> | null = null;
  /** The Student is still in the sign-in window, until the test lets them finish (`holdSignIn`). */
  let signingIn: Promise<void> | null = null;
  /** The sign-ins held meanwhile, still running. */
  let heldSignIns: Promise<unknown>[] = [];
  /** Release pages main opened in the browser for an update, in order. */
  const openedPages: string[] = [];
  /** "Laporkan masalah": the files main saved to Downloads, the addresses it opened, the files it showed in their folder. */
  const reports = { files: [] as { name: string; path: string; text: string }[], opened: [] as string[], revealed: [] as string[] };
  /** Updates main put in place, in order: restarted for (`reopen`), or as the app quit. */
  const installed: { kind: UpdateKind; staged: string; reopen: boolean }[] = [];
  /** The update download under way: it has reached 40% and waits for the test to finish it. */
  let downloading: { finish: () => void; fail: (message: string) => void } | null = null;
  // Main's real update plan, on the pretend GitHub; only downloading, unpacking and restarting are pretend.
  const updater = createUpdater({
    way: async () => (options.updateBlocked ? { blocked: options.updateBlocked } : { kind: "mac", arch: "arm64" }),
    notice: () => {
      const notice = UpdateNotice.safeParse(engine.snapshot().datasets.find((d) => d.name === "app.update")?.value);
      return notice.success ? notice.data : null;
    },
    api: async (url) => JSON.parse((await world.request({ method: "GET", url })).body),
    text: async (url) => {
      const file = world.github.download(url);
      return file ? new TextDecoder().decode(file) : "";
    },
    // The pretend releases have no chunk maps: the whole file is downloaded, as from a release before them.
    patch: async () => null,
    download: (file, progress) =>
      new Promise((resolve, reject) => {
        progress(0.4);
        downloading = {
          finish: () => {
            const content = world.github.download(file.url) ?? Buffer.alloc(0);
            resolve({ path: `/tmp/${file.name}`, sha512: createHash("sha512").update(content).digest("base64"), size: content.byteLength });
          },
          fail: (message) => reject(new Error(message)),
        };
      }),
    unpack: async () => "/tmp/update/Edunex Plus.app",
    install: async (kind, staged, reopen) => void installed.push({ kind, staged, reopen }),
    openPage: async (url) => void openedPages.push(url),
    send: (update) => {
      for (const listener of listeners) listener({ type: "update", update });
    },
  });
  autoUpdates = followAutoUpdates(updater, () => engine.snapshot().settings.autoUpdate);
  autoUpdates.resume();
  const inFlight = new Set<Promise<unknown>>();
  const track = (work: Promise<unknown>) => {
    inFlight.add(work);
    void work.catch(() => undefined).finally(() => inFlight.delete(work));
  };
  // Main's real sign-in logic (one Microsoft sign-in for both systems), on pretend sign-in windows.
  const signIns = signInToBoth({
    engine: { snapshot: () => engine.snapshot(), signIn: (source, session) => meanwhile(engine.signIn(source, session)) },
    send: (event) => {
      for (const listener of listeners) listener(event);
    },
    windows: {
      open: async (source, { quiet, onStep }) => {
        const session = source === "edunex" ? PRETEND_TOKEN : PRETEND_SIX_COOKIE;
        if (quiet) return options.microsoft === "remembers" ? session : null;
        await signingIn;
        if (options.signInWindow === "closes") return null;
        // Microsoft hands back; the window hides while the website's session is read.
        onStep("finishing");
        return session;
      },
      stopQuiet: () => undefined,
      forget: async () => undefined,
    },
    background: track,
  });
  const handlers: { [N in ActionName]: (input: never) => Promise<unknown> } = {
    "app.snapshot": async () => ({
      ...engine.snapshot(),
      platform: options.platform ?? "darwin",
      vault: options.vaultMode ?? "encrypted",
      update: await updater.state(),
    }),
    "app.ready": async () => ({}),
    "usage.screen": async ({ screen }: { screen: string }) => {
      engine.countUsage("screens", screen);
      return {};
    },
    "auth.signIn": async ({ source }: { source: SourceId }) => {
      if (source === "itb") throw new EngineError("Rejected", "itb has no sign-in");
      return { signedIn: await signIns.signIn(source) };
    },
    "auth.signOut": async ({ source }: { source?: SourceId }) => {
      await engine.signOut(source);
      return {};
    },
    "auth.signInDone": async () => ({}),
    // Main opens SIX's window on a class of the timetable the app read (src/desktop/handlers/six.ts).
    "six.openCheckIn": async ({ meetingId }: { meetingId: string }) => {
      const schedule = engine.snapshot().datasets.find((d) => d.name === "six.schedule")?.value as { id: string }[] | undefined;
      if (!schedule?.some((s) => s.id === meetingId)) throw new EngineError("Rejected", "That class isn't on SIX's timetable");
      return {};
    },
    "sync.refresh": async ({ source }: { source?: SourceId }) => {
      await meanwhile(engine.refresh(source));
      return {};
    },
    "settings.update": async (patch: never) => engine.updateSettings(patch),
    // Main's rules: the app's own links open only official pages; a lecturer's link, any web page.
    "shell.openExternal": async ({ url }: { url: string }) => {
      if (!isOfficialUrl(url)) throw new EngineError("Rejected", "Only official pages open from the app");
      if (linksFail) throw new EngineError("Failed", "The system couldn't open it");
      return {};
    },
    "shell.openLink": async ({ url }: { url: string }) => {
      if (!isWebLink(url)) throw new EngineError("Rejected", "Only web pages open from a lecturer's link");
      if (linksFail) throw new EngineError("Failed", "The system couldn't open it");
      return {};
    },
    // Main's real reader, on the pretend storage.
    "files.read": async ({ url, as }: { url: string; as: "image" | "pdf" }) => readFile({ fetch: (address, init) => world.fetch(address, init) }, url, as),
    "files.download": async ({ url, name }: { url: string; name: string }) => {
      const existing = downloaded.has(url);
      downloaded.add(url);
      downloadedNames.set(url, name);
      return { path: `/Downloads/${name}`, existing };
    },
    // Main's apps for a file on a Mac: the system's own (Preview), then another; the one opened last is the one offered first.
    "files.local": async ({ url }: { url: string }) => {
      const name = downloadedNames.get(url);
      if (!name) return null;
      const apps = [
        { id: "/System/Applications/Preview.app", name: "Preview", icon: null },
        { id: "/Applications/Zed.app", name: "Zed", icon: null },
      ];
      const last = engine.snapshot().settings.openWith[name.slice(name.lastIndexOf(".")).toLowerCase()];
      return { name, apps, preferred: last ?? apps[0].id, chooser: false };
    },
    "files.open": async ({ url, app }: { url: string; app?: string }) => {
      const name = downloadedNames.get(url);
      if (!name) throw new EngineError("Rejected", "That file isn't on this computer");
      await opening;
      const kind = name.slice(name.lastIndexOf(".")).toLowerCase();
      if (app) await engine.updateSettings({ openWith: { ...engine.snapshot().settings.openWith, [kind]: app } });
      return {};
    },
    "files.reveal": async ({ url }: { url: string }) => {
      if (!downloadedNames.has(url)) throw new EngineError("Rejected", "That file isn't on this computer");
      return {};
    },
    // The save dialog: the Student keeps the name offered, or closes it once (`closeSaveDialog`). Tests read `savedCopies`.
    "files.saveCopy": async ({ name, bytes }: { name: string; bytes: Uint8Array }) => {
      if (saveDialogCloses) {
        saveDialogCloses = false;
        return { file: null };
      }
      savedCopies.push({ name, text: new TextDecoder().decode(bytes) });
      return { file: name };
    },
    // Kilas's picture: the save dialog as above (kept name, or closed once), and the clipboard.
    "recap.savePicture": async ({ term, picture }: { term: string; picture: string }) => {
      if (pictureFails) throw new Error("The picture could not be written");
      if (saveDialogCloses) {
        saveDialogCloses = false;
        return { file: null };
      }
      const file = pictureFileName(term);
      recapPictures.push({ how: "saved", file, picture });
      return { file };
    },
    "recap.copyPicture": async ({ picture }: { picture: string }) => {
      if (pictureFails) throw new Error("The clipboard took no picture");
      recapPictures.push({ how: "copied", picture });
      return {};
    },
    "course.saveOffline": async ({ code, pick }: { code: string; pick: boolean }) => {
      const value = <T,>(name: string) => engine.snapshot().datasets.find((d) => d.name === name)?.value as T | undefined;
      const course = value<{ code: string; name: string; edunex: { courseId: number } }[]>("edunex.courses")?.find((c) => c.code === code);
      if (!course) throw new EngineError("Rejected", `${code} isn't one of this term's courses`);
      const plan = planOfflineFiles(
        { code, name: course.name, mainCourseId: course.edunex.courseId },
        value<Record<string, never>>("edunex.outline")?.[code],
        value<Record<string, never[]>>("edunex.materials")?.[code] ?? [],
        engine.snapshot().settings.lang,
      );
      return { folder: `${pick ? "/Picked" : "/Documents/Edunex Plus"}/${plan.folder}`, saved: plan.files.length, kept: 0, failed: 0 };
    },
    "local.set": async ({ name, value }: { name: string; value: unknown }) => {
      await engine.setLocal(name, value);
      return {};
    },
    "alerts.markRead": async () => {
      await engine.markAlertsRead();
      return {};
    },
    "alerts.test": async () => ({ shown: true }),
    "app.checkUpdate": async () => ({ found: await engine.checkForUpdates() }),
    "app.openRelease": async () => ({}),
    "app.downloadUpdate": () => updater.download(),
    "app.installUpdate": async () => {
      await updater.install();
      return {};
    },
    // Main's handlers, on the pretend ntfy; the clipboard is `copied`.
    "phone.link": async () => engine.phone.link(),
    "phone.connect": () => engine.phone.connect(),
    "phone.test": () => engine.phone.test(),
    "phone.copy": async () => {
      const link = engine.phone.link();
      if (link.connected) copied.push(link.topic);
      return {};
    },
    "phone.disconnect": () => engine.phone.disconnect(),
    // The calendar file main would write through the save dialog; tests read it from `exported`.
    "schedule.export": async (options: Parameters<typeof phoneCalendar>[3]) => {
      const calendar = phoneCalendar(
        (name) => engine.snapshot().datasets.find((d) => d.name === name)?.value as never,
        engine.snapshot().settings.lang,
        world.clock.now(),
        options,
      );
      exported.push(calendar.text);
      return { file: "Edunex Plus.ics", events: calendar.events };
    },
    "schedule.reveal": async () => ({}),
    // "Laporkan masalah" runs main's real handlers; Downloads, the browser and the file manager are pretend.
    ...reportHandlers({
      engine,
      log,
      os: () => "macOS 15.3 (arm64)",
      lang: () => engine.snapshot().settings.lang,
      save: async (name, text, replacing) => {
        const file = replacing ?? `/Users/dimas/Downloads/${name}`;
        reports.files = [...reports.files.filter((saved) => saved.path !== file), { name: file.slice(file.lastIndexOf("/") + 1), path: file, text }];
        return file;
      },
      open: async (url) => {
        if (!isOfficialUrl(url)) throw new EngineError("Rejected", "Only official pages open from the app");
        reports.opened.push(url);
      },
      reveal: (file) => void reports.revealed.push(file),
      openIssue: async (url) => void reports.opened.push(url),
    }),
    // Handing in runs main's real handlers; only the system file picker is pretend.
    ...handInHandlers(engine, async () => {
      const files = nextPick;
      nextPick = [];
      return files;
    }),
  };
  // The preload's surface, answering the way main's bridge does (input checked against the contract).
  const api: BridgeApi = {
    invoke(name, input) {
      const action = name as ActionName;
      // Whether a file is on this computer is asked by every file the window lists: not something the Student did.
      if (action !== "files.local") calls.push({ name: action, input });
      const work = (async (): Promise<ActionResult<unknown>> => {
        const parsed = Actions[action].input.safeParse(input ?? {});
        if (!parsed.success) return { ok: false, error: { kind: "Rejected", message: `Bad input for ${action}` } };
        try {
          return { ok: true, value: await handlers[action](parsed.data as never) };
        } catch (error) {
          if (isEngineError(error)) return { ok: false, error: { kind: error.kind, message: error.message } };
          throw error;
        }
      })();
      // Held (`holdOpening`, `holdSignIn`), an app starting or a sign-in isn't waited for: the test looks at the window meanwhile.
      if (action === "auth.signIn" && signingIn) heldSignIns.push(work);
      else if (!(action === "files.open" && opening)) track(work);
      return work;
    },
    onEvent(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };

  // Start-up exactly as src/app/main.tsx does it.
  const bridge = createBridge(api);
  let current: AppStore | null = null;
  const early: Event[] = [];
  bridge.onEvent((event) => (current ? current.apply(event) : early.push(event)));
  const store = new AppStore(await bridge.invoke("app.snapshot", {}));
  current = store;
  for (const event of early) store.apply(event);

  // The screens that load after the first one are in already, so every step draws its screen at once, as after the idle preload.
  await preloadAll();
  const container = document.body.appendChild(document.createElement("div"));
  const root = createRoot(container);
  // The window's clock reads the fake one; screens re-read it on `tick()`, as the real one does each minute.
  const minute = new Set<() => void>();
  const clock: UiClock = {
    now: () => world.clock.now(),
    subscribe: (listener) => {
      minute.add(listener);
      return () => minute.delete(listener);
    },
  };
  await act(async () => root.render(<App store={store} bridge={bridge} clock={clock} />));
  // Every screen, after every step a test takes: no empty fact, no dangling "·".
  assertTidyFacts();

  /** Lets every request the window made finish, and the screen catch up. */
  const settle = async () => {
    for (let round = 0; round < 50; round++) {
      await new Promise((resolve) => setImmediate(resolve));
      if (inFlight.size === 0) return;
      await Promise.allSettled([...inFlight]);
    }
  };
  /**
   * After a click or a key: also what the window does on its next tick. A menu
   * or dialog that closes hands focus back a tick later (Radix), and focus on a
   * tab switches to it: on a slow machine that hand-back could land after the
   * test's next step and undo it.
   */
  const settleStep = async () => {
    await settle();
    await new Promise((resolve) => setTimeout(resolve, 0));
    await settle();
  };

  const find = <T extends Element>(selector: string, name: string | RegExp): T | undefined =>
    [...document.body.querySelectorAll<T>(selector)].find((el) => {
      const label = (el.getAttribute("aria-label") ?? el.textContent ?? "").trim();
      return typeof name === "string" ? label === name : name.test(label);
    });

  const screen = {
    world,
    engine,
    store,
    storage,
    vault,
    log,
    calls,
    exported,
    savedCopies,
    recapPictures,
    ntfy,
    copied,
    openedPages,
    reports,
    installed,
    /** The Student quits the app, as main handles it: a ready update is put in place first, with "Perbarui otomatis" on. */
    async quit(): Promise<void> {
      await act(async () => {
        await autoUpdates?.beforeQuit();
        await settle();
      });
    },
    /** The update download under way finishes (with the file GitHub has), or fails with Chromium's `message`. */
    async finishUpdateDownload(failure?: string): Promise<void> {
      const download = downloading;
      if (!download) throw new Error("No update is downloading");
      downloading = null;
      await act(async () => {
        if (failure) download.fail(failure);
        else download.finish();
        await settle();
      });
      assertTidyFacts();
    },
    text: () => document.body.textContent ?? "",
    /** A button (or radio, or switch) by its accessible name. */
    button(name: string | RegExp): HTMLButtonElement {
      const found = find<HTMLButtonElement>("button, [role=radio], [role=switch]", name);
      if (!found) throw new Error(`No button named ${String(name)} in: ${screen.text().slice(0, 400)}`);
      return found;
    },
    has: (name: string | RegExp) => Boolean(find("button, [role=radio], [role=switch]", name)),
    /** What the top bar's data-status panel says about a source ("Terhubung", "Sesi berakhir"…), read the way the Student reads it. */
    async sourceState(source: "Edunex" | "SIX" | "Kalender ITB" | "ITB calendar"): Promise<string> {
      await screen.click(/^(Status data|Data status):/);
      const line = [...document.querySelectorAll("[role=dialog] li p")].find((p) => p.textContent?.startsWith(`${source} ·`));
      const state = line?.textContent?.slice(source.length + 3).trim() ?? "";
      await screen.key("Escape");
      return state;
    },
    async click(target: string | RegExp | HTMLElement): Promise<void> {
      const element = target instanceof HTMLElement ? target : screen.button(target);
      await act(async () => {
        element.click();
        await settleStep();
      });
      assertTidyFacts();
    },
    async key(key: string): Promise<void> {
      await act(async () => {
        (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
        await settleStep();
      });
      assertTidyFacts();
    },
    /** The next save dialog is closed without saving. */
    closeSaveDialog(): void {
      saveDialogCloses = true;
    },
    /** From now on the main process can neither save nor copy Kilas's picture (a full disk, a clipboard that refuses). */
    breakPictures(): void {
      pictureFails = true;
    },
    /** The next apps to open a file take their time starting, until the function this returns is called. */
    holdOpening(): () => void {
      let done = () => {};
      opening = new Promise((resolve) => {
        done = resolve;
      });
      return () => {
        opening = null;
        done();
      };
    },
    /** The next sign-ins stay in their window (the Student still typing), until the function this returns is called (pass it to `engineDoes`). */
    holdSignIn(): () => Promise<unknown> {
      let done = () => {};
      signingIn = new Promise((resolve) => {
        done = resolve;
      });
      return () => {
        const held = heldSignIns;
        signingIn = null;
        heldSignIns = [];
        done();
        return Promise.all(held);
      };
    },
    /** From now on the system fails to open links in the browser. */
    failLinks(): void {
      linksFail = true;
    },
    /** The files the Student will choose the next time the system file picker opens. */
    willPick(files: { name: string; content?: string; size?: number; type?: string; unreadable?: boolean }[]): void {
      nextPick = files.map((file) => {
        const bytes = new TextEncoder().encode(file.content ?? `%PDF ${file.name}`);
        return {
          name: file.name,
          size: file.size ?? bytes.byteLength,
          type: file.type ?? "",
          read: async () => {
            if (file.unreadable) throw new Error("ENOENT");
            return bytes;
          },
        };
      });
    },
    /** The writing box named `label` (it loads on its own, shortly after its screen), once it's there. */
    async editor(label: string | RegExp = /^(Jawabanmu|Your answer)$/): Promise<HTMLElement> {
      for (let round = 0; round < 200; round++) {
        const found = find<HTMLElement>("[role=textbox][contenteditable]", label);
        if (found) return found;
        await act(async () => {
          await new Promise((resolve) => setTimeout(resolve, 5));
        });
      }
      throw new Error(`No writing box named ${String(label)}`);
    },
    /**
     * Writes in a writing box the way a Student pastes into it: everything in it
     * is replaced by `html` (plain text pastes as itself).
     */
    async write(html: string, label?: string | RegExp): Promise<void> {
      const box = await screen.editor(label);
      await act(async () => {
        box.focus();
        box.dispatchEvent(new KeyboardEvent("keydown", { key: "a", ctrlKey: true, bubbles: true, cancelable: true }));
        const paste = new window.Event("paste", { bubbles: true, cancelable: true });
        const text = new DOMParser().parseFromString(html, "text/html").body.textContent ?? "";
        Object.defineProperty(paste, "clipboardData", {
          value: {
            types: ["text/html", "text/plain"],
            files: [],
            getData: (type: string) => (type === "text/html" ? html : type === "text/plain" ? text : ""),
          },
        });
        box.dispatchEvent(paste);
        await settle();
      });
    },
    /** Lets engine time pass (its rhythm, back-off) and the screen catch up. */
    async wait(ms = 5_000): Promise<void> {
      await act(async () => {
        await world.clock.advance(ms);
        await settle();
      });
      assertTidyFacts();
    },
    /** The window's minute tick: screens re-read the time (after `wait`, say). */
    async tick(): Promise<void> {
      await act(async () => {
        for (const listener of minute) listener();
        await settle();
      });
      assertTidyFacts();
    },
    /** Runs engine work (a refresh, a sign-out) as if it came from elsewhere. */
    async engineDoes(work: () => Promise<unknown>): Promise<void> {
      await act(async () => {
        await meanwhile(work());
        await settle();
      });
      assertTidyFacts();
    },
    /** An engine event arriving at the window (for what the engine itself never sends). */
    async apply(event: Event): Promise<void> {
      await act(async () => store.apply(event));
      assertTidyFacts();
    },
    close(): void {
      act(() => root.unmount());
      container.remove();
      document.body.replaceChildren();
    },
  };
  return screen;
}
