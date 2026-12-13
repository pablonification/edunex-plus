# 19. Kilas is one web page the phone and the desktop both show

Status: accepted (2026-12-14). The phone shows it (`mobile/src/screens/recap`), and so does the desktop
window (`src/app/screens/recap.tsx`).

## Context

Kilas (the semester recap) is a story of twelve chapters: drawn characters, moving numbers, a poster to
share. It was built as a page of its own (`src/recap`: plain DOM and CSS, no React) that tells the
numbers `src/core/recap.ts` works out. The phone app is React Native, which draws none of that. Built
a second time as native screens, the drawings, the motion and the poster would each exist twice and
drift apart, and the picture a Student shares from the phone would differ from the desktop's.

The page shows what lecturers typed (course names, Task titles) and a Student's numbers, so wherever
it runs it must not be able to reach the web, the phone's files or the app's sessions.

## Decision

- **Kilas is one page, shown inside each host.** The phone carries it as a single document
  (`mobile/scripts/recap-page.mjs` builds the script, the styles and the pictures into one file, at
  build time) and shows it in a web view over the whole screen. The story's numbers come from one pure
  builder both hosts use (`src/core/recap-story.ts`).
- **The desktop window builds the page into itself, with no frame.** The window's content policy
  (`src/desktop/security.ts`) allows no frame and no web view, and it stays exactly as it is: the
  window is already a place that can't reach the web, so the page needs no second wall there. The
  screen draws one element and hands it to the page (`mountRecap`), which builds the story in it and
  takes it out again when the screen goes. The page's styles all sit under `.recap`, so they change
  nothing of the window's. The window's base styles do reach in (its type, its box and border
  defaults, its focus ring, its rule that rests a loop nobody can see), so `.recap` says its own type
  and boxes outright: the story is the same in the window as alone on the phone. What the page needs, the policy already allows: the app's own script and
  styles, and `data:` pictures (the poster is drawn from an SVG `data:` picture onto a canvas). The
  story goes in as an object, never as markup. The page fills the screen's place, under the top bar
  and beside the sidebar, so the window's own ways out stay where they are. Its keys (arrows, space,
  Escape) are its own only while the keyboard is in it: one pressed in a dialog open over the story
  is that dialog's.
- **The story goes in as data.** The host puts it in the document as JSON in a block that never runs
  (`src/recap/document.ts`). Nothing a lecturer typed is ever built into script or markup.
- **The page may ask its host for four things, and nothing else** (`src/recap/messages.ts`): to say it
  is ready, to say it has no story, to close, and to share or save a picture. The host reads only
  those messages and drops anything else.
- **The page is shut in.** Its policy (a `Content-Security-Policy` in the document) lets its own one
  script run and nothing connect. The phone's web view loads that document and no other address,
  opens no window, reads no file and keeps no storage (`mobile/src/screens/recap/logic.ts`).
- **The page makes its own picture.** The poster on screen is drawn again as shapes and text, then as
  a PNG of 1080 by 1920 (`src/recap/picture.ts`), with only the parts the Student switched on. The
  host gets the finished PNG and only hands it on: the phone writes it to its cache and opens the
  share sheet. An IPK is in it only when the Student switched it on, and never while grades are
  hidden, since the story then carries none.
- **On the desktop the picture leaves through the main process.** A computer has no share sheet, so
  "Share" copies the picture to the clipboard and a toast says to paste it, and "Save image" writes
  it where the Student chooses in the system's save dialog. The window may not write files or fill
  the clipboard itself, so it hands the PNG over the bridge (`recap.copyPicture`, `recap.savePicture`
  in `src/core/actions/recap.ts`). The main process (`src/desktop/handlers/recap.ts`) takes only a
  `data:image/png;base64,` address of a capped size whose bytes start as a PNG's do (its signature and header), builds the file's
  name itself from the Term ("kilas-2026-1.png": the window names no place), offers Downloads, and
  writes only where the dialog said.
- **The page stays English only, and silent.** The app's words around it (the card on Beranda, what
  the screen says when there is no story) are in both languages in `src/core/strings`.

## Consequences

- One story, one poster, one picture, whichever device. A change to a chapter is made once.
- The phone's build has a step of its own (`npm run recap:page` in `mobile/`, run by `npm start` and
  by the Mobile workflows) and one more build tool (`esbuild`, a dev dependency). The built file isn't
  committed.
- The page draws with the phone's own fonts, so the poster's letters differ a little between an
  iPhone and an Android phone, on screen and in the picture alike.
- On the phone "Save image" opens the share sheet too, which offers saving. Saving straight to the gallery would
  need a library and access to the Student's photos, so it is left out.
- The page can't be seen in the phone's tests (they draw no web view). It is proven in headless Chrome
  with a stand-in for the web view (`mobile/qa/recap-document.mjs`, `mobile/qa/recap-picture.mjs`), and
  on a real phone by hand. The window's screen is tested with the real engine (`test/app/recap.test.tsx`),
  what the main process takes in `test/desktop/recap-picture.test.ts`, and the picture itself in the
  demo's real window.
- The desktop loads the page's code with its other screens, after the window has opened; the first
  screen's size doesn't grow.
- A web view older than the page needs (Chrome 111, Safari 16.4) is told apart by the page itself, which
  says it failed instead of drawing a broken card; one that says nothing at all for ten seconds is
  treated the same. Either way the screen says Kilas couldn't open.
