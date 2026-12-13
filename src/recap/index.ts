// Kilas, the semester recap, as a page. A host (the desktop window, the phone app's web view) hands it a story and
// an element: see story.ts for what goes in, page.ts for what it does there.
export { mountRecap } from "./page";
export { PICTURE_HEIGHT, PICTURE_WIDTH, recapPicture } from "./picture";
export type { RecapHost, RecapStory } from "./story";
