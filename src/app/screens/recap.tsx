// Kilas, the semester recap, in the window: the Student's Term told as a story, behind Beranda's card in the last
// weeks of a Term. The story is one web page the phone and the desktop both show (docs/adr/0019). Here it isn't a
// document in a frame (the window's content policy allows none, and stays as it is): the page is built straight
// into one element of this screen (src/recap `mountRecap`), with the Student's own numbers (src/app/recap.ts), and
// taken out again when the screen goes. Its styles all sit under `.recap`, so the window's own don't meet them.
//
// The page is dark in both themes and fills the screen's place, under the top bar and beside the sidebar: the
// window's own ways out (Back, the sidebar, ⌘[) stay where they are. Its keys (arrows, space, Escape) are its own
// while focus is in it, which is where focus lands when it opens. Its close button and Escape go back to where the
// Student came from. "Share" copies the picture the page drew, "Save image" saves it where the Student chooses:
// both go through the main process (src/desktop/handlers/recap.ts), and a toast says what happened.
// While there is no story (nothing read yet, a Term with too little in it) the screen says so on the app's own page.
import { useLayoutEffect, useRef } from "react";
import { gradesHidden } from "../../core/hide-grades";
import { type RecapStoryResult, withoutGrades } from "../../core/recap-story";
import { mountRecap, type RecapStory, recapPicture } from "../../recap";
import { errorKey } from "../bridge";
import { type Translate, useT } from "../i18n";
import { useNav } from "../nav";
import { useRecapStory } from "../recap";
import { useRefresh } from "../shell/source-status";
import { useBridge, useSettings } from "../store";
import { Button } from "../ui/controls";
import { EmptyState } from "../ui/display";
import { Icons } from "../ui/icons";
import { Page, PageHeader } from "../ui/layout";
import { pauseUnseen } from "../ui/motion/visible";
import { toast } from "../ui/overlays";

export function RecapScreen() {
  const told = useRecapStory();
  const hidden = gradesHidden(useSettings());
  // The story as it was when the screen opened: what the app reads meanwhile doesn't start it over under the
  // Student. Unless they hide their grades while it shows (Settings opens over it): the story with an IPK in it
  // gives way at once to the one without, or loses its IPK where the app has no story to tell any more.
  const first = useRef<RecapStory | null>(null);
  if (told.kind === "story" && (!first.current || (first.current.ipk !== null && told.story.ipk === null))) first.current = told.story;
  if (hidden && first.current) first.current = withoutGrades(first.current);
  const story = first.current;
  return story ? <Story story={story} /> : <NoStory why={told.kind === "none" ? told.why : "not-synced"} />;
}

/** The story: the page, built into this screen's one element. */
function Story({ story }: { story: RecapStory }) {
  const t = useT();
  const nav = useNav();
  const bridge = useBridge();
  const root = useRef<HTMLDivElement>(null);
  // What the page's buttons do is read when they are pressed: a new language or history doesn't start the story over.
  const latest = useRef({ t, nav, bridge });
  latest.current = { t, nav, bridge };

  // Before the window draws, so the screen never shows empty first.
  useLayoutEffect(() => {
    const el = root.current;
    if (!el) return;
    /** The picture takes a moment to draw, and a dialog may be open: a second press meanwhile isn't a second one. */
    let busy = false;
    const withPicture = (failed: "recap.copyFailed" | "recap.saveFailed", hand: (picture: string) => Promise<void>) => {
      if (busy) return;
      busy = true;
      recapPicture(el)
        .then(hand)
        .catch((error: unknown) => void toast(latest.current.t(errorKey(error, failed)), "danger"))
        .finally(() => {
          busy = false;
        });
    };
    const remove = mountRecap(el, story, {
      close() {
        const { nav } = latest.current;
        if (nav.canGoBack) nav.back();
        else nav.go({ screen: "home" });
      },
      // Every chapter shares the one picture, the last chapter's poster, as the Student set it there. A computer has
      // no share sheet: the picture goes to the clipboard, to paste where they share it.
      share: () =>
        withPicture("recap.copyFailed", async (picture) => {
          await latest.current.bridge.invoke("recap.copyPicture", { picture });
          toast(latest.current.t("recap.copied"), "success");
        }),
      savePicture: () =>
        withPicture("recap.saveFailed", async (picture) => {
          const { file } = await latest.current.bridge.invoke("recap.savePicture", { term: story.facts.term, picture });
          if (file) toast(latest.current.t("pdf.savedAs", { file }), "success");
        }),
    });
    // The page's keys are its own while focus is in it: it starts there.
    el.focus({ preventScroll: true });
    return remove;
  }, [story]);
  // The story moves on its own (docs/design-system.md names it as an exception): like every loop in the window, it
  // rests while the window is hidden.
  useLayoutEffect(() => pauseUnseen(root.current), []);

  // The story is one stage, not a text to scroll: named for a screen reader, and the keyboard's place while it shows.
  // Its words are English in either language of the app, and marked so for whoever has them read aloud.
  return <section ref={root} lang="en" tabIndex={-1} aria-label={t("mobile.recap.title")} data-recap="" data-loop="" className="h-full outline-none" />;
}

type Why = Extract<RecapStoryResult, { kind: "none" }>["why"];

/** Why there is no story, in words: a title, and what to do about it where there is something. */
function whyWords(why: Why, t: Translate): { title: string; body?: string } {
  if (why === "signed-out") return { title: t("mobile.recap.signedOut") };
  if (why === "not-synced") return { title: t("mobile.recap.notSynced"), body: t("mobile.recap.notSyncedBody") };
  return { title: t("mobile.recap.nothing"), body: t("mobile.recap.nothingBody") };
}

/** No story to tell: why, on the app's own page, with the one next step where there is one. */
function NoStory({ why }: { why: Why }) {
  const t = useT();
  const { refresh, busy } = useRefresh();
  const { title, body } = whyWords(why, t);
  return (
    <Page>
      <PageHeader title={t("mobile.recap.title")} />
      <EmptyState icon={<Icons.Star className="size-5" />} title={title} description={body}>
        {why === "not-synced" && (
          <Button size="sm" busy={busy} onClick={() => void refresh()}>
            {t("sync.refreshNow")}
          </Button>
        )}
      </EmptyState>
    </Page>
  );
}
