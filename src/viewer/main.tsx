// The page the native app opens in a webview window only while a file or the answer editor is open (ADR 0019):
// the app's own viewers (src/app/ui/pdf-viewer.tsx, file-viewer.tsx) and its answer editor (rich-editor.tsx),
// each filling its own window. Built into dist/viewer by src/viewer/vite.config.ts.
import { lazy, type ReactNode, Suspense, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { I18nProvider, useT } from "../app/i18n";
import { Button } from "../app/ui/controls";
import { Icons } from "../app/ui/icons";
import { Toaster, TooltipProvider, toast } from "../app/ui/overlays";
import type { RichEditorHandle } from "../app/ui/rich-editor";
import { type EditorSession, type FileSession, fileBytes, type Incoming, send, session } from "./protocol";
import "./viewer.css";

const PdfViewer = lazy(() =>
  Promise.all([import("../app/ui/pdf-viewer"), import("../app/ui/pdf-engine").then((engine) => engine.preparePdf())]).then(([module]) => ({
    default: module.PdfViewer,
  })),
);
const FileViewer = lazy(() => import("../app/ui/file-viewer").then((module) => ({ default: module.FileViewer })));
const RichEditor = lazy(() => import("../app/ui/rich-editor"));

const load = () => fileBytes().catch(() => ({ problem: "unreachable" as const }));
const close = (open: boolean) => {
  if (!open) send({ type: "close" });
};
const openLink = (url: string) => send({ type: "link", url });

function DownloadButton() {
  const t = useT();
  return (
    <Button size="sm" variant="ghost" icon={<Icons.Download className="size-3.5" />} onClick={() => send({ type: "download" })}>
      {t("material.download")}
    </Button>
  );
}

function FileWindow({ file }: { file: FileSession }) {
  const kind = file.kind;
  useEffect(() => send({ type: "ready" }), []);
  if (kind === "pdf")
    return <PdfViewer open onOpenChange={close} name={file.name} load={load} actions={<DownloadButton />} onOpenLink={openLink} platform={file.platform} />;
  return (
    <FileViewer
      open
      onOpenChange={close}
      name={file.name}
      kind={kind}
      load={load}
      actions={<DownloadButton />}
      onOpenLink={openLink}
      platform={file.platform}
    />
  );
}

function EditorWindow({ editor }: { editor: EditorSession }) {
  const t = useT();
  const box = useRef<RichEditorHandle>(null);
  const [html, setHtml] = useState(editor.html);
  const [busy, setBusy] = useState<"save" | "submit" | null>(null);
  useEffect(() => {
    window.edunexViewer = {
      receive(message: Incoming) {
        if (message.type === "reset") {
          box.current?.reset(message.html);
          setHtml(message.html);
          return;
        }
        setBusy(null);
        if (message.type === "saved") toast(t("handIn.saved"), "success");
        else if (message.type === "failed") toast(message.message, "danger");
      },
    };
    send({ type: "ready" });
  }, [t]);
  const change = (next: string) => {
    setHtml(next);
    send({ type: "change", html: next });
  };
  const act = (type: "save" | "submit") => {
    setBusy(type);
    send({ type, html });
  };
  return (
    <main className="flex h-dvh flex-col gap-3 bg-canvas p-4 text-fg">
      <h1 className="truncate text-title font-semibold">{editor.title}</h1>
      <div className="min-h-0 flex-1 overflow-auto">
        <Suspense fallback={null}>
          <RichEditor ref={box} initial={editor.html} onChange={change} label={t("handIn.yourAnswer")} placeholder={t("handIn.textPlaceholder")} />
        </Suspense>
      </div>
      <footer className="flex justify-end gap-2">
        <Button variant="secondary" busy={busy === "save"} disabled={busy !== null} onClick={() => act("save")}>
          {t("handIn.saveDraft")}
        </Button>
        <Button variant="primary" busy={busy === "submit"} disabled={busy !== null} onClick={() => act("submit")}>
          {t("handIn.submit")}
        </Button>
      </footer>
    </main>
  );
}

async function start(root: HTMLElement) {
  const opened = await session();
  document.documentElement.lang = opened.lang;
  document.documentElement.dataset.platform = opened.platform;
  let page: ReactNode;
  if (opened.mode === "file") page = <FileWindow file={opened} />;
  else page = <EditorWindow editor={opened} />;
  createRoot(root).render(
    <I18nProvider lang={opened.lang}>
      <TooltipProvider>
        <Suspense fallback={null}>{page}</Suspense>
        <Toaster />
      </TooltipProvider>
    </I18nProvider>,
  );
}

void start(document.getElementById("root") as HTMLElement);
