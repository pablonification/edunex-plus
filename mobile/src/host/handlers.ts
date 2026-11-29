// The phone's end of the bridge: the desktop's actions (src/core/contract.ts), answered in the
// app's own JS thread instead of Electron's main process. Each mirrors its desktop handler
// (src/desktop/handlers); what only a window can do (a sign-in page, SIX's timetable) is handed
// to the screens through `ui`. An action the phone has no answer for is refused, never faked.
import { Linking, Platform } from "react-native";
import type { z } from "zod";
import { type ActionName, type ActionOutput, type ActionResult, Actions, type ErrorKind } from "../../../src/core/contract";
import { isOfficialUrl, isWebLink } from "../../../src/core/links";
import { UpdateNotice } from "../../../src/core/models";
import { UNCOUNTED_ACTIONS } from "../../../src/core/usage";
import type { AppLog } from "../../../src/engine/app-log";
import { errorLine } from "../../../src/engine/app-log";
import type { Engine } from "../../../src/engine/engine";
import { EngineError, isEngineError } from "../../../src/engine/errors";
import type { ApkUpdater } from "./apk-update";
import { whereOpens } from "./signed-pages";

export type Handlers = { [N in ActionName]: (input: z.infer<(typeof Actions)[N]["input"]>) => Promise<ActionOutput<N>> };

/** What only the screens can do: show a page the Student acts on. */
export interface HostUi {
  /** SIX's timetable with this class's popup, signed in, for "Tandai Hadir". */
  openCheckIn(meetingId: string): Promise<void>;
  /** A page of Edunex's or SIX's website in the app, signed in with the app's session (./signed-pages.ts). */
  openPage(url: string): Promise<void>;
}

export interface HandlerContext {
  engine: Engine;
  /** Signs in to one system on ITB's page, the other coming along when Microsoft lets it (src/desktop/signin-both.ts). */
  signIn(source: "edunex" | "six"): Promise<boolean>;
  stopQuietSignIn(): void;
  ui: HostUi;
  log: AppLog;
  /** The screens drew their first frame: the splash can go and syncing starts. */
  ready(): void;
  /** Everything this app kept, gone (signing out of everything). */
  forgetEverything(): Promise<void>;
  /** What one system's sign-out takes with it (the desktop's): Edunex's downloaded files, SIX's session in the web views. */
  forgetSource(source: "edunex" | "six"): Promise<void>;
  /** The phone shows notifications at all (permission given). */
  notificationsAllowed(): Promise<boolean>;
  showTestNotification(): Promise<boolean>;
  demo: boolean;
  /** Android's in-app update (./apk-update.ts); null on an iPhone, the demo and a development build. */
  updater: ApkUpdater | null;
}

/**
 * Opens a page: Edunex's and SIX's own in the app, signed in (never the browser, where the Student isn't); anything
 * else in the phone's browser. The demo opens no outside page, like the desktop's.
 */
async function openPage(context: HandlerContext, url: string): Promise<void> {
  const where = whereOpens(url, context.demo);
  if (where === "app") return context.ui.openPage(url);
  if (where === "browser") await Linking.openURL(url);
}

export function phoneHandlers(context: HandlerContext): Partial<Handlers> {
  const { engine } = context;
  return {
    "app.snapshot": async () => ({
      ...engine.snapshot(),
      // Android is a Linux: the phone draws no desktop chrome from it.
      platform: "linux",
      vault: "encrypted",
      // Android's release builds update themselves (./apk-update.ts); elsewhere "Unduh" opens the release page.
      update: context.updater?.state() ?? { blocked: "notPackaged", step: "idle", version: null, progress: null, problem: null },
    }),
    "app.ready": async () => {
      context.ready();
      return {};
    },
    "sync.refresh": async ({ source }) => {
      await engine.refresh(source);
      return {};
    },
    "settings.update": (patch) => engine.updateSettings(patch),
    "usage.screen": async ({ screen }) => {
      engine.countUsage("screens", screen);
      return {};
    },
    "shell.openExternal": async ({ url }) => {
      if (!isOfficialUrl(url)) throw new EngineError("Rejected", "Only official pages open from the app");
      await openPage(context, url);
      return {};
    },
    "shell.openLink": async ({ url }) => {
      if (!isWebLink(url)) throw new EngineError("Rejected", "Only web pages open from a lecturer's link");
      await openPage(context, url);
      return {};
    },
    "local.set": async ({ name, value }) => {
      await engine.setLocal(name, value);
      return {};
    },
    "auth.signIn": async ({ source }) => {
      if (source === "edunex" || source === "six") return { signedIn: await context.signIn(source) };
      throw new EngineError("Rejected", `${source} has no sign-in`);
    },
    "auth.signOut": async ({ source }) => {
      context.stopQuietSignIn();
      await engine.signOut(source);
      if (!source) await context.forgetEverything();
      else if (source === "edunex" || source === "six") await context.forgetSource(source).catch(() => undefined);
      return {};
    },
    "auth.signInDone": async () => ({}),
    "six.openCheckIn": async ({ meetingId }) => {
      await context.ui.openCheckIn(meetingId);
      return {};
    },
    "alerts.markRead": async () => {
      await engine.markAlertsRead();
      return {};
    },
    "alerts.test": async () => ({ shown: await context.showTestNotification() }),
    "app.checkUpdate": async () => ({ found: await engine.checkForUpdates() }),
    // Only the page the update check built from GitHub's answer, never a link from a screen (the desktop's rule).
    "app.openRelease": async () => {
      const notice = engine.snapshot().datasets.find((dataset) => dataset.name === "app.update");
      if (!notice) throw new EngineError("Rejected", "No newer release");
      await openPage(context, UpdateNotice.parse(notice.value).url);
      return {};
    },
    "app.downloadUpdate": async () => {
      if (!context.updater) throw new EngineError("Rejected", "This copy can't update itself");
      return context.updater.download();
    },
    "app.installUpdate": async () => {
      if (!context.updater) throw new EngineError("Rejected", "This copy can't update itself");
      await context.updater.install();
      return {};
    },
  };
}

const failure = (kind: ErrorKind, message: string): ActionResult<never> => ({ ok: false, error: { kind, message } });

/** Answers one action like the desktop's registerBridge (src/desktop/ipc.ts): input checked, errors as typed values. */
export async function answer(
  handlers: Partial<Handlers>,
  log: AppLog,
  name: unknown,
  input: unknown,
  /** An action the screens asked for, by name only, for usage data (ADR 0016). */
  counted?: (action: ActionName) => void,
): Promise<ActionResult<unknown>> {
  if (typeof name !== "string" || !Object.hasOwn(Actions, name)) return failure("Rejected", "Unknown action");
  const action = name as ActionName;
  const handler = handlers[action] as ((input: unknown) => Promise<unknown>) | undefined;
  if (!handler) return failure("Rejected", `${action} isn't on the phone`);
  const parsed = Actions[action].input.safeParse(input ?? {});
  if (!parsed.success) {
    // The fields that didn't fit, by the input's own field names only: never their values, nor a key deeper in
    // (Settings keys a course's target by its code). A file Edunex links oddly is refused here, and the row says
    // only that it couldn't be had (issue #398).
    const fields = [...new Set(parsed.error.issues.map((issue) => (typeof issue.path[0] === "string" ? issue.path[0] : "input")))].join(", ");
    log.for("app")("warn", `${action} refused: bad input (${fields})`);
    return failure("Rejected", `Bad input for ${action}`);
  }
  if (!UNCOUNTED_ACTIONS.has(action)) counted?.(action);
  try {
    return { ok: true, value: await handler(parsed.data) };
  } catch (error) {
    if (isEngineError(error)) return failure(error.kind, error.message);
    console.error(`[bridge] ${action} failed:`, error);
    log.for("app")("error", `${action} failed on ${Platform.OS}: ${errorLine(error)}`);
    return failure("Failed", "Something went wrong in the app");
  }
}
