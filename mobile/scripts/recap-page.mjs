// Kilas, the semester recap, as ONE document the phone app carries: the page of src/recap (its script, its styles
// and its one picture) in a single HTML text, shown in a web view with no network and no server. The app imports it
// as a string from src/recap/page.generated.js, which this writes. Run by `npm run recap:page`; the output isn't
// kept in git (as the demo's recordings and the licences aren't).
//
// The document is locked down: its Content-Security-Policy lets exactly this script run (by its hash), lets styles
// and pictures come only from the document itself, and lets nothing connect anywhere. The Student's story goes into
// the data block (src/recap/document.ts `withStory`), which never runs.
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

const root = path.resolve(import.meta.dirname, "..", "..");
const entry = path.join(root, "src", "recap", "embed-webview.ts");
const out = path.join(import.meta.dirname, "..", "src", "recap", "page.generated.js");

/** As src/recap/document.ts has them (test/recap/document.test.ts holds the two together). */
const STORY_ID = "recap-story";
const STORY_SLOT = '{"recap":"the story goes here"}';

/** Around the page: the document fills the web view, never scrolls or zooms, and is the card's own dark before it draws. */
const FRAME =
  "html,body,#recap{height:100%;margin:0}html{background:#050506;-webkit-text-size-adjust:100%;text-size-adjust:100%}body{overflow:hidden;overscroll-behavior:none;-webkit-tap-highlight-color:transparent;-webkit-touch-callout:none}";

/** The document as text. */
export async function buildRecapPage() {
  const result = await build({
    entryPoints: [entry],
    bundle: true,
    write: false,
    outdir: path.join(root, "dist", "recap-page"),
    format: "iife",
    minify: true,
    legalComments: "none",
    // The web views the app runs in (Android's updates with Chrome; an iPhone's is iOS's own): nested rules are
    // written out flat for the older of them.
    target: ["chrome111", "safari16.4"],
    loader: { ".png": "dataurl" },
    logLevel: "silent",
  });
  const text = (ext) => result.outputFiles.filter((file) => file.path.endsWith(ext)).map((file) => file.text.trim());
  const [script, ...moreScripts] = text(".js");
  const styles = text(".css");
  if (!script || moreScripts.length || styles.length !== 1) throw new Error("Kilas's page should bundle into one script and one stylesheet");
  for (const [what, code, end] of [
    ["script", script, "</script"],
    ["stylesheet", styles[0], "</style"],
  ])
    if (code.toLowerCase().includes(end)) throw new Error(`Kilas's ${what} would close its own tag (${end})`);
  if (script.includes(STORY_SLOT)) throw new Error("Kilas's script holds the story's placeholder: the story would have two places");
  // Nothing may be fetched: a web address in the bundle is a namespace (SVG's) or it's a mistake.
  const addresses = new Set(`${script}${styles[0]}`.match(/https?:\/\/[^\s"'`)<>\\]+/g) ?? []);
  for (const address of addresses)
    if (!/^http:\/\/www\.w3\.org\/(2000\/svg|1999\/xlink|1999\/xhtml)$/.test(address)) throw new Error(`Kilas's page names a web address: ${address}`);

  const hash = createHash("sha256").update(script).digest("base64");
  const policy = [
    "default-src 'none'",
    `script-src 'sha256-${hash}'`,
    // The page sets its colors and sizes on its own elements.
    "style-src 'unsafe-inline'",
    // Its pictures are in the document (data:), and the picture to share is drawn from one made here (blob:).
    "img-src data: blob:",
    "base-uri 'none'",
    "form-action 'none'",
  ].join("; ");
  return [
    "<!doctype html>",
    '<html lang="en">',
    "<head>",
    '<meta charset="utf-8">',
    `<meta http-equiv="Content-Security-Policy" content="${policy}">`,
    '<meta name="referrer" content="no-referrer">',
    '<meta name="viewport" content="width=device-width,initial-scale=1,minimum-scale=1,maximum-scale=1,user-scalable=no,viewport-fit=cover">',
    "<title>Kilas</title>",
    `<style>${FRAME}${styles[0]}</style>`,
    "</head>",
    "<body>",
    '<div id="recap"></div>',
    `<script type="application/json" id="${STORY_ID}">${STORY_SLOT}</script>`,
    `<script>${script}</script>`,
    "</body>",
    "</html>",
    "",
  ].join("\n");
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const page = await buildRecapPage();
  fs.mkdirSync(path.dirname(out), { recursive: true });
  fs.writeFileSync(
    out,
    `// Made by mobile/scripts/recap-page.mjs from src/recap. Don't edit: run \`npm run recap:page\`.\nexport default ${JSON.stringify(page)};\n`,
  );
  console.log(`Kilas's page, ${(Buffer.byteLength(page) / 1024).toFixed(0)} KB → ${path.relative(root, out)}`);
}
