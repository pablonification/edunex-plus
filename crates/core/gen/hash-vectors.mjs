#!/usr/bin/env node
// Vectors for the Rust port of hashOf (src/engine/store/datasets.ts): a few hundred made-up JSON values,
// from a seeded generator (so running this again writes the same file), each with the hash the TypeScript
// function gives. Numbers of every writing JS has (1e+21, 1.5e-7, -0), keys JS reorders ("10", "2"),
// text beyond the BMP, and every sample dataset's value.
//
//   node crates/core/gen/hash-vectors.mjs          (Node 22; bundles the TypeScript with esbuild)
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { loadTs } from "./load-ts.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const { hashOf } = await loadTs(root, "hash", 'export { hashOf } from "./src/engine/store/datasets.ts";');

// mulberry32: a small seeded generator.
let seed = 0x5eed;
const random = () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pick = (items) => items[Math.floor(random() * items.length)];

const NUMBERS = [
  0,
  -0,
  1,
  -1,
  0.1,
  0.5,
  1.5,
  1e21,
  1e-7,
  1.5e-7,
  123456789012345680000,
  1764547200000,
  2 ** 53,
  -(2 ** 31),
  2.5e-3,
  1 / 3,
  5e-324,
  1.7976931348623157e308,
  99.99,
];
const WORDS = ["", "a", "Tugas 01", "Bab I", "é", "日本", "😀", "～", '\n\t"\\', "\u0001", "PL3002", "Senin, 12 Oktober"];
const KEYS = ["a", "b", "id", "name", "at", "10", "2", "0", "01", "Z", "é", "😀", "～", "kind", "value"];

function value(depth) {
  const roll = random();
  if (depth > 3 || roll < 0.45) {
    const kind = Math.floor(random() * 5);
    if (kind === 0) return null;
    if (kind === 1) return random() < 0.5;
    // At most 7 digits: a longer one can read as a student or phone number to test/kit/repo-privacy.test.ts.
    if (kind === 2) return random() < 0.5 ? pick(NUMBERS) : Math.round((random() - 0.5) * 10 ** Math.floor(random() * 8)) / (random() < 0.5 ? 1 : 100);
    return pick(WORDS) + (random() < 0.3 ? pick(WORDS) : "");
  }
  if (roll < 0.7) return Array.from({ length: Math.floor(random() * 4) }, () => value(depth + 1));
  const object = {};
  for (let i = Math.floor(random() * 5); i > 0; i--) object[pick(KEYS)] = value(depth + 1);
  return object;
}

const vectors = [];
for (let i = 0; i < 400; i++) {
  const v = value(0);
  vectors.push({ value: v, hash: hashOf(v) });
}
const samples = path.join(root, "crates/core/tests/samples/datasets");
for (const file of readdirSync(samples).sort()) {
  const v = JSON.parse(readFileSync(path.join(samples, file), "utf8"));
  vectors.push({ value: v, hash: hashOf(v) });
}
writeFileSync(path.join(root, "crates/core/tests/samples/hash-vectors.json"), `${vectors.map((v) => JSON.stringify(v)).join("\n")}\n`);
console.log(`hash-vectors.json: ${vectors.length} vectors`);
