#!/usr/bin/env node
// What the TypeScript engine makes of SIX's recorded public catalog pages (test/fixtures/pub), for
// tests/itb_parity.rs: each page's tree as cheerio/slim parses it, written as six_parity.mjs writes SIX's.
//
//   node crates/engine/tests/itb_parity.mjs <out.json>
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { load } from "cheerio/slim";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const fixtures = path.join(root, "test/fixtures/pub");

function serialize(node, parts) {
  for (const child of node.children ?? []) {
    if (child.type === "tag" || child.type === "script" || child.type === "style") {
      parts.push(`<${child.name}`);
      for (const [key, value] of Object.entries(child.attribs)) parts.push(` ${key}=${JSON.stringify(value)}`);
      parts.push(">");
      serialize(child, parts);
      parts.push(`</${child.name}>`);
    } else if (child.type === "text") parts.push(JSON.stringify(child.data));
    else if (child.type === "comment") parts.push(`<!--${JSON.stringify(child.data)}-->`);
    else parts.push("<!>");
  }
  return parts;
}

const pages = readdirSync(fixtures)
  .filter((name) => name.endsWith(".html"))
  .sort();
const trees = Object.fromEntries(pages.map((name) => [name, serialize(load(readFileSync(path.join(fixtures, name), "utf8")).root()[0], []).join("")]));
writeFileSync(process.argv[2], JSON.stringify({ trees }));
