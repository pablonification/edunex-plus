// What the native app's webview helper (crates/desktop/src/webview.rs) and this page say to each other.
// The helper serves the page, `session.json` and the file's bytes over its own `edunex:` protocol (never a
// network port); the page answers through wry's `window.ipc.postMessage`, one JSON message at a time, and
// the helper calls `window.edunexViewer.receive(…)` with the app's replies. Nothing here writes to Edunex:
// the app's engine does, behind its write wall.
import type { FileKind } from "../app/ui/file-viewer";
import type { Lang } from "../core/strings";

/** A file shown in its own window: a PDF, a Word, Excel or PowerPoint file, a picture, text. */
export interface FileSession {
  mode: "file";
  name: string;
  /** What it's shown as, by its name (`crates/desktop/src/os/files.rs`, as src/app/pdf.tsx's viewerKind). */
  kind: "pdf" | FileKind;
  lang: Lang;
  platform: "darwin" | "win32" | "linux";
}

/** The answer editor: a Task's answer, its draft in, Save draft and Submit out. */
export interface EditorSession {
  mode: "editor";
  /** The Task's title, over the box. */
  title: string;
  /** The draft to start from (HTML). */
  html: string;
  lang: Lang;
  platform: "darwin" | "win32" | "linux";
}

export type Session = FileSession | EditorSession;

/** The page to the app. */
export type Outgoing =
  | { type: "ready" }
  | { type: "change"; html: string }
  | { type: "save"; html: string }
  | { type: "submit"; html: string }
  | { type: "download" }
  | { type: "link"; url: string }
  | { type: "close" };

/** The app to the page: how a save or a submit went, or a new draft to start from. */
export type Incoming = { type: "saved" } | { type: "submitted" } | { type: "failed"; message: string } | { type: "reset"; html: string };

declare global {
  interface Window {
    ipc?: { postMessage(message: string): void };
    edunexViewer?: { receive(message: Incoming): void };
  }
}

export function send(message: Outgoing): void {
  window.ipc?.postMessage(JSON.stringify(message));
}

/** The session the helper serves beside the page. */
export async function session(): Promise<Session> {
  const response = await fetch("session.json");
  return (await response.json()) as Session;
}

/** The file's bytes, served by the helper from the copy on this computer. */
export async function fileBytes(): Promise<Uint8Array> {
  const response = await fetch("file");
  if (!response.ok) throw new Error(`file: ${response.status}`);
  return new Uint8Array(await response.arrayBuffer());
}
