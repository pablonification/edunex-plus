// The bridge between the screens and the engine: one typed list of actions
// (renderer → main, request/response) and events (main → renderer). Both
// sides check every message against these schemas. Each area keeps its
// actions in its own file under ./actions; this file joins them.
import { z } from "zod";
import { alertsActions } from "./actions/alerts";
import { coreActions } from "./actions/core";
import { coursePageActions } from "./actions/course-page";
import { filesActions } from "./actions/files";
import { phoneActions } from "./actions/phone";
import { recapActions } from "./actions/recap";
import { reportActions } from "./actions/report";
import { scheduleActions } from "./actions/schedule";
import { sixActions } from "./actions/six";
import { tasksActions } from "./actions/tasks";
import { updatesActions } from "./actions/updates";
import { usageActions } from "./actions/usage";
import { Settings, SourceStatus, UpdateInstall } from "./models";
import { Route } from "./route";
import { DatasetPayload } from "./snapshot";

export { AppSnapshot, DatasetPayload, Snapshot } from "./snapshot";

/**
 * ReadOnly: a QA build of the phone app stopped the write itself (mobile/src/host/guard.ts), nothing was sent.
 * ActionNeeded: the service wants the Student to do something on its own site before it shows the page (SIX's Pengkinian Data Induk).
 */
export const ErrorKind = z.enum(["Offline", "Unauthorized", "VendorChanged", "Rejected", "Failed", "ActionNeeded", "ReadOnly"]);
export type ErrorKind = z.infer<typeof ErrorKind>;

export const BridgeError = z.object({ kind: ErrorKind, message: z.string() });
export type BridgeError = z.infer<typeof BridgeError>;

export const Actions = {
  ...coreActions,
  ...tasksActions,
  ...coursePageActions,
  ...filesActions,
  ...sixActions,
  ...alertsActions,
  ...updatesActions,
  ...scheduleActions,
  ...phoneActions,
  ...recapActions,
  ...reportActions,
  ...usageActions,
} as const satisfies Record<string, { input: z.ZodType; output: z.ZodType }>;
export type ActionName = keyof typeof Actions;
export type ActionInput<N extends ActionName> = z.input<(typeof Actions)[N]["input"]>;
export type ActionOutput<N extends ActionName> = z.infer<(typeof Actions)[N]["output"]>;

/** Where a sign-in stands without the Student: the app trying it by itself on their sign-in to the other system, finishing out of sight once their part is over, or slow and shown again. */
export const SignInStep = z.enum(["joining", "finishing", "slow"]);
export type SignInStep = z.infer<typeof SignInStep>;
const SignInSource = z.enum(["edunex", "six"]);

export const Event = z.discriminatedUnion("type", [
  z.object({ type: z.literal("dataset"), dataset: DatasetPayload }),
  z.object({ type: z.literal("dataset.removed"), name: z.string() }),
  z.object({ type: z.literal("status"), status: SourceStatus }),
  z.object({ type: z.literal("settings"), settings: Settings }),
  /** A menu item or global shortcut the window should act on ("alerts": the tray menu's new notifications open the bell). */
  z.object({ type: z.literal("command"), command: z.enum(["settings", "refresh", "search", "alerts"]) }),
  /** Open a screen: the Student clicked an OS notification. */
  z.object({ type: z.literal("navigate"), route: Route }),
  /** A sign-in's step past the Student's part (null: with the Student again, or over). */
  z.object({ type: z.literal("signIn"), source: SignInSource, step: SignInStep.nullable() }),
  /** A system connected by itself, on the Microsoft sign-in the Student just did for the other one. */
  z.object({ type: z.literal("signIn.joined"), source: SignInSource }),
  /** Updating from inside the app: how far the download got, ready to restart, or what went wrong. */
  z.object({ type: z.literal("update"), update: UpdateInstall }),
]);
export type Event = z.infer<typeof Event>;

/** What crosses the IPC boundary for an action: a result or a typed error, never a thrown Error. */
export type ActionResult<T> = { ok: true; value: T } | { ok: false; error: BridgeError };
