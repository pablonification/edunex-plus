// Edunex Plus, main process. Loads saved data before anything else, opens the
// window hidden and shows it once the page has drawn that data, starts
// syncing only then, and answers the window through the typed bridge.

import { promises as fsp } from "node:fs";
import module from "node:module";
import path from "node:path";
import { app, BrowserWindow, dialog, powerMonitor, session, shell } from "electron";
import { CHANNEL_EVENT } from "../core/channels";
import type { Event } from "../core/contract";
import { gradesHidden } from "../core/hide-grades";
import { isOfficialUrl, isWebLink } from "../core/links";
import type { Settings } from "../core/models";
import { DEFAULT_SETTINGS, UpdateNotice } from "../core/models";
import type { Route } from "../core/route";
import { translate } from "../core/strings";
import { AppLog, errorLine } from "../engine/app-log";
import { systemClock } from "../engine/clock";
import { createEngine, type Engine } from "../engine/engine";
import { type Away, awayFromApp } from "./away";
import { demo, demoPhone } from "./demo";
import { createDownloadedFiles, DOWNLOADED_FILES_FOLDER } from "./downloaded-files";
import { createFileCache, FILE_CACHE_FOLDER } from "./file-cache";
import { handingInNow } from "./hand-in";
import { alertsHandlers } from "./handlers/alerts";
import { authHandlers } from "./handlers/auth";
import type { DesktopContext } from "./handlers/context";
import { coreHandlers } from "./handlers/core";
import { coursePageHandlers } from "./handlers/course-page";
import { edunexNim, filesHandlers, forgetOtherStudentsFiles } from "./handlers/files";
import { phoneHandlers } from "./handlers/phone";
import { recapHandlers } from "./handlers/recap";
import { reportHandlers, systemName } from "./handlers/report";
import { scheduleHandlers } from "./handlers/schedule";
import { openCheckIn, sixHandlers } from "./handlers/six";
import { tasksHandlers } from "./handlers/tasks";
import { updatesHandlers } from "./handlers/updates";
import { type Handlers, registerBridge } from "./ipc";
import { helperPath, readVaultKey } from "./keychain-helper";
import { installMenu } from "./menu";
import { createNotifier } from "./notifications";
import { ntfyClient } from "./ntfy";
import { openOfficialPage } from "./open-page";
import { registerAppScheme, serveApp } from "./protocol";
import { APP_HOST, APP_ORIGIN, APP_SCHEME, contentSecurityPolicy, denyPermissions, guardAppWindow, hardenAllContents } from "./security";
import { followAutoUpdates, IDLE_ENOUGH, type Moment, QUIET_START_FILE, type QuietStart, quietStart } from "./self-update";
import { FileStorage } from "./storage";
import { electronTransport } from "./transport";
import { type AppTray, createTray } from "./tray";
import { type TrayAction, trayMenu } from "./tray-menu";
import { electronUpdater } from "./updater";
import { holdsSafeStorage, openVault } from "./vault";
import { createMainWindow, currentPlatform, followTheme, loadWindowState } from "./window";

// Later launches start faster: compiled code is cached between runs.
module.enableCompileCache?.();

declare const __APP_VERSION__: string;

const packaged = app.isPackaged;
/** The Vite dev server; honoured only in development. */
const devServer = packaged ? undefined : process.env.ELECTRON_START_URL;
// Development keeps its own name, keychain entry and data folder, apart from the installed app's (the demo too).
if (!packaged) {
  app.setName(demo ? "Edunex Plus Demo" : "Edunex Plus Dev");
  app.setPath("userData", path.join(app.getPath("appData"), demo?.profile ?? "Edunex Plus Dev"));
}

registerAppScheme();
hardenAllContents();
if (process.platform === "win32") app.setAppUserModelId("id.edunexplus.desktop");

let window: BrowserWindow | null = null;
let engine: Engine | null = null;
let quitting = false;
/** macOS: the window was closed but the app runs on, so it's out of the Dock until a window shows again. */
let closedToBackground = false;
let syncing = false;
let tray: AppTray | null = null;
/** SIX or Edunex opened in the browser, from the window or the tray menu (./away.ts). */
let away: Away | null = null;
let theme: ReturnType<typeof followTheme> | null = null;
/** "Perbarui otomatis", once the updater is there. */
let autoUpdates: ReturnType<typeof followAutoUpdates> | null = null;
/** Quitting for good: a ready update has been put in place, or there was none. */
let readyToQuit = false;
/** An update restarted the app by itself: it starts as it was, in the tray or its window shown without focus (./self-update.ts). */
let startQuietly: QuietStart | null = null;
/** The first-time tray question is on screen. */
let explaining = false;
/** Shows the window if the page never says it's ready. */
let startFallback: ReturnType<typeof setTimeout> | null = null;
/** macOS: the key the saved sign-ins are locked with, from the keychain helper (src/desktop/keychain-helper.ts); null elsewhere. */
let vaultKey: Buffer | null = null;
/** The engine's clock: the demo's runs at its own made-up moment. */
const clock = demo?.clock ?? systemClock;
/** The app's own log, in memory only: what main and the engine did in the last hour, for a problem report. */
const log = new AppLog(() => clock.now());
// What breaks in main with nobody to catch it goes in the log too. A monitor: Electron still says so as it always has.
process.on("uncaughtExceptionMonitor", (error) => log.add("error", "main", `uncaught ${errorLine(error)}`));
process.on("unhandledRejection", (reason) => {
  log.add("error", "main", `unhandled rejection ${errorLine(reason)}`);
  console.error("[main] unhandled rejection:", reason);
});
const notifier = createNotifier({
  lang: () => engine?.snapshot().settings.lang ?? DEFAULT_SETTINGS.lang,
  // Unknown until the engine is loaded: hidden wins, as on the phone.
  hideGrades: () => gradesHidden(engine?.snapshot().settings),
  open: openRoute,
  openCheckIn: checkIn,
  log: log.for("notifications"),
});

if (!app.requestSingleInstanceLock()) {
  app.quit();
} else {
  app.on("second-instance", reveal);
  // No passkeys in any of the app's windows on macOS and Linux: Electron has no prompt for them
  // there, so Microsoft's "Face, fingerprint, PIN or security key" page waited forever. Without the
  // API, Microsoft sees passkeys aren't supported and asks for the Authenticator or password instead.
  // Windows has its own system prompt for them, so it keeps them.
  if (process.platform !== "win32") app.commandLine.appendSwitch("disable-blink-features", "WebAuth");
  if (packaged && process.platform === "darwin") {
    vaultKey = readVaultKey(helperPath(process.resourcesPath));
    // Before Chromium starts: with the helper's key, Chromium is told to leave the real keychain
    // alone (it would open "Edunex Plus Safe Storage" to clear its storage on a sign-out), so
    // nothing in the app opens it and macOS has nothing to ask after an update. Not while a sign-in
    // safeStorage locked is still there: this start reads it, the last time macOS asks.
    if (vaultKey && !holdsSafeStorage(vaultFolder(app.getPath("userData")))) app.commandLine.appendSwitch("use-mock-keychain");
  }
  app.whenReady().then(start).catch(fail);
}

/** Where the saved sign-ins are, locked (src/desktop/vault.ts). */
function vaultFolder(userData: string): string {
  return path.join(userData, "v2", "vault");
}

async function start(): Promise<void> {
  const userData = app.getPath("userData");
  const quietNote = path.join(userData, QUIET_START_FILE);
  startQuietly = quietStart(await fsp.readFile(quietNote, "utf8").catch(() => null), Date.now());
  await fsp.rm(quietNote, { force: true }).catch(() => undefined);
  const root = path.join(userData, "v2");
  const storage = new FileStorage(path.join(root, "data"));
  void storage.sweep();
  const { vault, mode } = await openVault(new FileStorage(vaultFolder(userData)), vaultKey);

  // The engine talks to the sources on its own in-memory session; the page gets no permissions at all.
  const engineSession = session.fromPartition("engine", { cache: false });
  denyPermissions(engineSession);
  denyPermissions(session.defaultSession);
  // The phone's messages go out on a session of their own, apart from Edunex's.
  const ntfySession = session.fromPartition("ntfy", { cache: false });
  denyPermissions(ntfySession);

  const fileCache = createFileCache(path.join(userData, FILE_CACHE_FOLDER), { owner: () => edunexNim(current) });
  const downloadedFiles = createDownloadedFiles(path.join(userData, DOWNLOADED_FILES_FOLDER), { owner: () => edunexNim(current) });
  let followAccount: (event: Event) => Promise<void> = async () => undefined;
  const current = createEngine({
    transport: demo?.transport ?? electronTransport(engineSession),
    clock,
    storage,
    vault,
    version: __APP_VERSION__,
    checkForUpdates: packaged,
    emit: (event) => {
      send(event);
      void followAccount(event);
      autoUpdates?.onEvent(event);
      tray?.changed();
    },
    // The demo's made-up alerts stay in the app: no OS notifications, nothing to a phone.
    alert: (notice) => void (demo ? undefined : notifier.show(notice)),
    phone: demo ? demoPhone : { ntfy: ntfyClient(ntfySession) },
    log,
    // The demo's pretend relay, when it asks for one, and never the real one: its reports are made up.
    relay: demo ? (demo.relay ?? "") : undefined,
    os: systemName,
    // Usage data (ADR 0016), from the installed app only: never development or the demo.
    ...(packaged && !demo ? { usage: { platform: process.platform === "darwin" ? "mac" : process.platform === "win32" ? "windows" : "linux" } as const } : {}),
  });
  engine = current;
  await current.load();
  followAccount = forgetOtherStudentsFiles([fileCache, downloadedFiles], edunexNim(current));
  // A new version downloads on a session of its own too, and only when the Student asks; the demo never updates.
  const updater = electronUpdater({
    packaged: packaged && !demo,
    userAgent: `EdunexPlus/${__APP_VERSION__} (+https://github.com/pablonification/edunex-plus)`,
    session: session.fromPartition("updates", { cache: false }),
    log: log.for("update"),
    notice: () => {
      const dataset = current.snapshot().datasets.find((entry) => entry.name === "app.update");
      const notice = dataset && UpdateNotice.safeParse(dataset.value);
      return notice?.success ? notice.data : null;
    },
    send: (update) => send({ type: "update", update }),
  });
  autoUpdates = followAutoUpdates(updater, () => current.snapshot().settings.autoUpdate);
  autoUpdates.resume();
  // Each minute: a ready update goes in place when the Student isn't using the app.
  setInterval(() => {
    if (!quitting) void autoUpdates?.whenAway(moment());
  }, 60_000);
  if (demo && (await demo.prepare(current))) syncing = true;

  const csp = contentSecurityPolicy(devServer);
  serveApp(path.join(__dirname, "..", "app"), csp);
  const devOrigin = devServer ? new URL(devServer).origin : null;
  if (devOrigin) {
    session.defaultSession.webRequest.onHeadersReceived({ urls: [`${devOrigin}/*`] }, (details, callback) =>
      callback({ responseHeaders: { ...details.responseHeaders, "Content-Security-Policy": [csp] } }),
    );
  }
  // Custom schemes have no URL origin ("null"), so the app's own page is matched by scheme and host.
  const isAppUrl = (url: string) => {
    try {
      const parsed = new URL(url);
      if (parsed.protocol === `${APP_SCHEME}:`) return parsed.host === APP_HOST;
      return parsed.origin === devOrigin;
    } catch {
      return false;
    }
  };

  // SIX or Edunex opened in the browser: back in the window, their attendance is read again.
  const trips = awayFromApp({ now: () => clock.now(), recheck: (source) => void current.recheckAttendance(source).catch(() => undefined) });
  away = trips;
  const context: DesktopContext = {
    engine: current,
    window: () => window,
    packaged,
    userData,
    engineSession,
    fetchFile: demo?.fetchFile ?? ((url, init) => engineSession.fetch(url, { ...init, bypassCustomProtocolHandlers: true })),
    fileCache,
    downloadedFiles,
    vaultMode: mode,
    platform: demo?.platform ?? currentPlatform(),
    lang: () => current.snapshot().settings.lang,
    send,
    applySettings,
    reveal: showAtStart,
    startSyncing,
    notifier,
    updater,
    log,
    away: trips,
  };
  const handlers: Handlers = {
    ...coreHandlers(context),
    ...authHandlers(context),
    ...tasksHandlers(context),
    ...coursePageHandlers(context),
    ...filesHandlers(context),
    ...sixHandlers(context),
    ...alertsHandlers(context),
    ...updatesHandlers(context),
    ...scheduleHandlers(context),
    ...phoneHandlers(context),
    ...recapHandlers(context),
    ...reportHandlers(context),
  };
  registerBridge({ window: () => window, isAppUrl, handlers, log: log.for("bridge"), counted: (action) => current.countUsage("actions", action) });
  theme = followTheme(() => window, currentPlatform());
  applySettings(current.snapshot().settings);

  window = createMainWindow({
    preload: path.join(__dirname, "preload.cjs"),
    state: await loadWindowState(storage),
    devTools: !packaged,
    storage,
    clockOffset: demo?.clockOffset(),
  });
  guardAppWindow(window, isAppUrl);
  const shown = window;
  // If the page never says it's ready (it failed to load), show the window anyway so it can be closed or reloaded.
  const fallback = setTimeout(() => {
    if (!startQuietly) reveal();
    else if (startQuietly === "behind") showBehind();
    startSyncing();
  }, 6_000);
  startFallback = fallback;
  shown.once("show", () => clearTimeout(fallback));
  if (startQuietly === "hidden") {
    // Back in the tray, as it was before the update: on a Mac, out of the Dock too.
    closedToBackground = true;
    leaveDock();
  }
  shown.on("show", () => {
    closedToBackground = false;
  });
  shown.on("focus", () => trips.back());
  tray = createTray({ menu: () => trayMenu(current.snapshot(), clock.now()), now: () => clock.now(), act: trayAction });
  shown.on("close", (event) => {
    if (quitting) return;
    const { closeToTray, trayExplained } = current.snapshot().settings;
    // Closing the window keeps the app (its sync and alerts) running, as Mac apps do; elsewhere only with a tray to come back from.
    if (closeToTray && (process.platform === "darwin" || tray)) {
      event.preventDefault();
      shown.hide();
      closedToBackground = true;
      // The first time, once its explainer is answered: an app out of the Dock can't bring that to the front.
      if (trayExplained) leaveDock();
      else void explainTray(current).finally(leaveDock);
    } else if (!closeToTray && process.platform === "darwin") {
      app.quit();
    }
  });
  shown.on("closed", () => {
    window = null;
  });
  let lastCrash = 0;
  shown.webContents.on("render-process-gone", (_event, details) => {
    if (details.reason === "clean-exit" || Date.now() - lastCrash < 60_000) return;
    lastCrash = Date.now();
    shown.webContents.reload();
  });
  void shown.loadURL(devServer ?? `${APP_ORIGIN}/index.html`);

  powerMonitor.on("resume", () => setTimeout(() => void engine?.refresh().catch(() => undefined), 5_000));
}

function startSyncing(): void {
  if (syncing || !engine) return;
  syncing = true;
  engine.start();
}

function applySettings(settings: Settings): void {
  theme?.set(settings.theme);
  tray?.update();
  installMenu({ lang: settings.lang, devTools: !packaged, command: (command) => send({ type: "command", command }) });
}

function send(event: Event): void {
  if (window && !window.isDestroyed()) window.webContents.send(CHANNEL_EVENT, event);
}

/** The page has drawn: the window shows, unless an update restarted the app by itself (then as it was: in the tray, or without focus). */
function showAtStart(): void {
  if (startFallback) clearTimeout(startFallback);
  startFallback = null;
  if (startQuietly === "behind") showBehind();
  else if (!startQuietly) reveal();
  startQuietly = null;
}

/** The window on screen without taking focus from what the Student has there (a class on Zoom, a video). */
function showBehind(): void {
  if (window && !window.isDestroyed() && !window.isVisible()) window.showInactive();
}

/** What "Perbarui otomatis" looks at each minute: whether the Student is using the app (./self-update.ts, goodMomentToInstall). */
function moment(): Moment {
  const main = window && !window.isDestroyed() ? window : null;
  // A sign-in, Edunex or SIX window: whatever the Student is doing in it would be cut off.
  const pageOpen = BrowserWindow.getAllWindows().some((open) => open !== main && !open.isDestroyed() && (open.isVisible() || open.isMinimized()));
  return {
    // Closed into the tray; a minimized window (and a Mac app hidden) isn't "visible" either, but it's still open.
    shown: main !== null && !closedToBackground,
    focused: BrowserWindow.getFocusedWindow() !== null,
    idle: powerMonitor.getSystemIdleTime(),
    locked: powerMonitor.getSystemIdleState(IDLE_ENOUGH) === "locked",
    busy: pageOpen || explaining || handingInNow(),
  };
}

function reveal(): void {
  if (!window || window.isDestroyed()) return;
  if (window.isMinimized()) window.restore();
  if (!window.isVisible()) window.show();
  window.focus();
}

/** macOS, the window closed: the app leaves the Dock, unless another of its windows is still on screen. */
function leaveDock(): void {
  if (process.platform !== "darwin" || quitting || !closedToBackground) return;
  if (BrowserWindow.getAllWindows().some((open) => !open.isDestroyed() && open.isVisible())) return;
  app.dock?.hide();
}

/** macOS: any window of the app on screen puts it back in the Dock, brought to the front once it's there. */
function backInDock(shown: BrowserWindow): void {
  if (process.platform !== "darwin" || !app.dock || app.dock.isVisible()) return;
  void app.dock.show().then(() => {
    if (!shown.isDestroyed()) shown.focus();
  });
}

/** A notification was clicked: the window comes forward on the alert's screen. */
function openRoute(route: Route): void {
  reveal();
  send({ type: "navigate", route });
}

/** "Tandai Hadir" (a notification, the tray menu): SIX on the class's popup. */
function checkIn(meetingId: string): void {
  if (!engine) return;
  // The class went off SIX's timetable meanwhile: Beranda, where its attendance is.
  openCheckIn({ engine, lang: () => engine?.snapshot().settings.lang ?? DEFAULT_SETTINGS.lang, packaged }, meetingId).catch(() =>
    openRoute({ screen: "home" }),
  );
}

/** A line of the tray menu was clicked (./tray-menu.ts). */
function trayAction(action: TrayAction): void {
  switch (action.kind) {
    case "window":
      reveal();
      break;
    case "route":
      openRoute(action.route);
      break;
    case "command":
      reveal();
      send({ type: "command", command: action.command });
      break;
    case "url":
      // Only official pages, as the window's own links ("shell.openExternal"): Edunex and SIX in their window.
      if (isOfficialUrl(action.url) && engine)
        void openOfficialPage({ engine, lang: () => engine?.snapshot().settings.lang ?? DEFAULT_SETTINGS.lang, packaged, away }, action.url).catch(
          () => undefined,
        );
      break;
    case "link":
      // A lecturer's link, as the window's "shell.openLink": any web page, in the browser.
      if (isWebLink(action.url)) void shell.openExternal(action.url).catch(() => undefined);
      break;
    case "checkIn":
      checkIn(action.meetingId);
      break;
    case "refresh":
      // The window's own refresh, so its top bar says what's being read; with no window, the engine's.
      if (window && !window.isDestroyed()) send({ type: "command", command: "refresh" });
      else void engine?.refresh().catch(() => undefined);
      break;
    case "quit":
      app.quit();
  }
}

/** The first time the window closes into the tray: say so once, and offer to quit instead. */
async function explainTray(current: Engine): Promise<void> {
  const t = (key: Parameters<typeof translate>[1]) => translate(current.snapshot().settings.lang, key);
  explaining = true;
  const { response } = await dialog
    .showMessageBox({
      type: "info",
      message: t("tray.explainer.title"),
      detail: t("tray.explainer.body"),
      buttons: [t("tray.explainer.keep"), t("tray.explainer.quit")],
      defaultId: 0,
      cancelId: 0,
    })
    .finally(() => {
      explaining = false;
    });
  const quit = response === 1;
  await current.updateSettings(quit ? { trayExplained: true, closeToTray: false } : { trayExplained: true });
  if (quit) app.quit();
}

function fail(error: unknown): void {
  console.error("[main] start failed:", error);
  log.add("error", "main", `start failed: ${errorLine(error)}`);
  dialog.showErrorBox(
    translate(engine?.snapshot().settings.lang ?? DEFAULT_SETTINGS.lang, "app.startFailed"),
    error instanceof Error ? error.message : String(error),
  );
  app.exit(1);
}

app.on("activate", reveal);
app.on("browser-window-created", (_event, created) => {
  created.on("show", () => backInDock(created));
  // A page window (Edunex, SIX) closed after the main one: the app leaves the Dock with it.
  created.on("closed", leaveDock);
});
app.on("before-quit", (event) => {
  quitting = true;
  engine?.stop();
  // "Perbarui otomatis": a downloaded version goes in place first (it waits for this copy to quit), then the app quits.
  if (readyToQuit || !autoUpdates) return;
  event.preventDefault();
  readyToQuit = true;
  // Quit again on the next turn, not inside this one: with no update to put in place, beforeQuit settles before
  // Electron has finished this before-quit, and Electron, seeing this one stopped, would forget the quit that
  // already closed the window, so the app kept running with no window to show.
  void autoUpdates.beforeQuit().finally(() => setImmediate(() => app.quit()));
});
app.on("window-all-closed", () => {
  // On a Mac the app stays with its window closed, unless it was quitting: then it does, whatever got in the way.
  if (process.platform !== "darwin" || quitting) app.quit();
});
