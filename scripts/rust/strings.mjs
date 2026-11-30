#!/usr/bin/env node
// The app's words for the Rust crates (ADR 0019): src/core/strings stays the one place they're written
// (the copywriting skill works there); this writes them as crates/core/strings.json, which crates/core
// embeds. Also writes, beside it, what translate() says for a sample of keys (the Rust test compares its
// own translate() with them) and a fingerprint of the sources, so `cargo test` fails once they change
// and this wasn't run again.
//
//   node scripts/rust/strings.mjs          (Node 22; bundles the TypeScript with esbuild)
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { loadTs } from "../../crates/core/gen/load-ts.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const { STRINGS, translate, phoneWording } = await loadTs(
  root,
  "strings",
  'export { STRINGS, translate } from "./src/core/strings.ts";\nexport { phoneWording } from "./src/core/strings/mobile.ts";',
);

/** The files the words come from, in a fixed order: what the fingerprint covers. */
export function sources() {
  const dir = path.join(root, "src/core/strings");
  const files = readdirSync(dir)
    .filter((name) => name.endsWith(".ts"))
    .map((name) => `src/core/strings/${name}`);
  return ["src/core/strings.ts", "src/core/intl.ts", ...files].sort();
}

/**
 * FNV-1a (64-bit) over each source's path and text (line endings as "\n"), so a checkout with CRLF still
 * matches. crates/core/src/strings.rs computes the same.
 */
export function fingerprint() {
  let hash = 0xcbf29ce484222325n;
  const prime = 0x100000001b3n;
  const feed = (bytes) => {
    for (const byte of bytes) hash = ((hash ^ BigInt(byte)) * prime) & 0xffffffffffffffffn;
  };
  for (const file of sources()) {
    feed(Buffer.from(`${file}\n`, "utf8"));
    feed(Buffer.from(readFileSync(path.join(root, file), "utf8").replaceAll("\r\n", "\n"), "utf8"));
    feed([0]);
  }
  return hash.toString(16).padStart(16, "0");
}

const sortedKeys = (record) =>
  Object.fromEntries(
    Object.keys(record)
      .sort()
      .map((key) => [key, record[key]]),
  );

const out = path.join(root, "crates/core");
// One entry a line, so a changed word is a one-line diff.
const lines = (record) =>
  Object.entries(sortedKeys(record))
    .map(([key, entry]) => `  ${JSON.stringify(key)}: ${JSON.stringify(entry)}`)
    .join(",\n");
writeFileSync(path.join(out, "strings.json"), `{\n "strings": {\n${lines(STRINGS)}\n },\n "phone": {\n${lines(phoneWording)}\n }\n}\n`);
writeFileSync(path.join(out, "strings.sources"), `${fingerprint()}\n`);

// What translate() says, in both languages, for every key with plural forms and every fifth other key,
// with counts that pick each form and every placeholder filled (numbers too, so their writing is compared).
const samples = [];
for (const [index, key] of Object.keys(STRINGS).sort().entries()) {
  if (typeof STRINGS[key].en === "string" && index % 5 !== 0) continue;
  const names = new Set();
  for (const text of [STRINGS[key].id, ...(typeof STRINGS[key].en === "string" ? [STRINGS[key].en] : Object.values(STRINGS[key].en))])
    for (const match of text.matchAll(/\{(\w+)\}/g)) names.add(match[1]);
  const varSets = [undefined];
  if (names.size > 0 || typeof STRINGS[key].en !== "string") {
    for (const count of [0, 1, 2, -1, 1.5, "1"]) {
      const vars = { count };
      let i = 0;
      for (const name of names) if (name !== "count") vars[name] = i++ % 2 === 0 ? `<${name}>` : 1234.5 + i;
      varSets.push(vars);
    }
  }
  for (const lang of ["id", "en"]) for (const vars of varSets) samples.push({ lang, key, vars: vars ?? null, text: translate(lang, key, vars) });
}
writeFileSync(path.join(out, "tests/samples/strings.json"), `${JSON.stringify(samples)}\n`);
console.log(`strings.json: ${Object.keys(STRINGS).length} keys, ${Object.keys(phoneWording).length} phone wordings; ${samples.length} samples`);
