#!/usr/bin/env node
// Writes crates/core/src/models.rs from the zod schemas in src/core/models (and the bridge's ErrorKind,
// BridgeError, DatasetPayload and Route), so the Rust types read and write the very JSON the TypeScript
// engine saves: the same field names, optional (left out) vs nullable (null), enums as their strings.
// Generated, not hand-copied: 1,900 lines of zod are easier to keep in step by running this again, and
// crates/core/tests/models.rs fails when the sources changed since. Bounds and refinements (`.max(20)`,
// `.regex`) aren't carried over: serde checks the shape, not the limits.
//
//   node crates/core/gen/models.mjs          (Node 22; bundles the TypeScript with esbuild)
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { loadTs } from "./load-ts.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");

/** What the generated code depends on, for the staleness check (crates/core/src/fingerprint.rs). */
export function sources() {
  const models = readdirSync(path.join(root, "src/core/models"))
    .filter((name) => name.endsWith(".ts"))
    .map((name) => `src/core/models/${name}`);
  return ["src/core/models.ts", "src/core/contract.ts", "src/core/route.ts", "src/core/snapshot.ts", "crates/core/gen/models.mjs", ...models].sort();
}

/** FNV-1a 64 over each file's path and text (CRLF as LF); crates/core/src/fingerprint.rs computes the same. */
export function fingerprint(files) {
  let hash = 0xcbf29ce484222325n;
  const feed = (bytes) => {
    for (const byte of bytes) hash = ((hash ^ BigInt(byte)) * 0x100000001b3n) & 0xffffffffffffffffn;
  };
  for (const file of files) {
    feed(Buffer.from(`${file}\n`, "utf8"));
    feed(Buffer.from(readFileSync(path.join(root, file), "utf8").replaceAll("\r\n", "\n"), "utf8"));
    feed([0]);
  }
  return hash.toString(16).padStart(16, "0");
}

const modelFiles = readdirSync(path.join(root, "src/core/models"))
  .filter((name) => name.endsWith(".ts"))
  .sort();
// One bundle, so a schema one file imports from another is the same object (its name is found once).
const loaded = await loadTs(
  root,
  "models",
  [
    ...modelFiles.map((name, i) => `export * as model${i} from "./src/core/models/${name}";`),
    'export { ErrorKind, BridgeError, DatasetPayload } from "./src/core/contract.ts";',
    'export * as route from "./src/core/route.ts";',
    'export { Datasets } from "./src/core/models.ts";',
  ].join("\n"),
);
const modules = modelFiles.map((_, i) => loaded[`model${i}`]);
const contract = { ErrorKind: loaded.ErrorKind, BridgeError: loaded.BridgeError, DatasetPayload: loaded.DatasetPayload };
const route = loaded.route;
const { Datasets } = loaded;

const isSchema = (value) => value && typeof value === "object" && "_zod" in value;

// Every exported schema keeps its TypeScript name.
const names = new Map();
const exported = [];
for (const mod of [route, ...modules, contract])
  for (const [name, value] of Object.entries(mod))
    if (isSchema(value) && !names.has(value)) {
      names.set(value, name);
      exported.push([name, value]);
    }

const pascal = (text) =>
  text
    .split(/[^A-Za-z0-9]+/)
    .filter(Boolean)
    .map((part) => part[0].toUpperCase() + part.slice(1))
    .join("");
const snake = (text) =>
  text
    .replace(/([a-z0-9])([A-Z])/g, "$1_$2")
    .replace(/([A-Z])([A-Z][a-z])/g, "$1_$2")
    .replace(/[^A-Za-z0-9]+/g, "_")
    .toLowerCase();
const KEYWORDS = new Set([
  "as",
  "break",
  "const",
  "continue",
  "crate",
  "else",
  "enum",
  "extern",
  "false",
  "fn",
  "for",
  "if",
  "impl",
  "in",
  "let",
  "loop",
  "match",
  "mod",
  "move",
  "mut",
  "pub",
  "ref",
  "return",
  "self",
  "static",
  "struct",
  "super",
  "trait",
  "true",
  "type",
  "unsafe",
  "use",
  "where",
  "while",
  "async",
  "await",
  "dyn",
  "abstract",
  "become",
  "box",
  "do",
  "final",
  "macro",
  "override",
  "priv",
  "typeof",
  "unsized",
  "virtual",
  "yield",
  "try",
  "gen",
]);
const fieldName = (key) => {
  const name = snake(key);
  return KEYWORDS.has(name) ? `r#${name}` : name;
};
const variantName = (value) => {
  const name = pascal(String(value));
  return /^[0-9]/.test(name) ? `V${name}` : name;
};
const doc = (schema) => {
  const description = schema?._zod?.def?.description ?? schema?.description;
  return description ? `/// ${description}\n` : "";
};

const defs = []; // Rust items, in the order first met
const defined = new Map(); // schema → Rust name
const enumsByValues = new Map(); // "a|b|c" → Rust name, so the same anonymous enum is one type
const taken = new Set();

const unique = (wanted) => {
  let name = wanted;
  for (let i = 2; taken.has(name); i++) name = `${wanted}${i}`;
  taken.add(name);
  return name;
};

const isInt = (schema) => (schema._zod.def.checks ?? []).some((check) => check._zod.def.check === "number_format" && /int/.test(check._zod.def.format));

/** An enum of strings (zod enum, or a union of string literals). */
function stringEnum(schema, values, hint) {
  const key = values.join("|");
  if (defined.has(schema)) return defined.get(schema);
  if (!names.has(schema) && enumsByValues.has(key)) return enumsByValues.get(key);
  const name = unique(names.get(schema) ?? hint);
  defined.set(schema, name);
  if (!enumsByValues.has(key)) enumsByValues.set(key, name);
  const variants = values.map((value) => `    #[serde(rename = ${JSON.stringify(value)})]\n    ${variantName(value)},\n`).join("");
  defs.push(`#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]\npub enum ${name} {\n${variants}}\n`);
  return name;
}

/** One object's fields as Rust struct fields (also used inside an enum's variants). */
function fields(shape, owner, indent, visibility) {
  let out = "";
  for (const [key, field] of Object.entries(shape)) {
    const { type, attrs } = fieldType(field, owner + pascal(key));
    const name = fieldName(key);
    const all = [...(name.replace(/^r#/, "") === key ? [] : [`rename = ${JSON.stringify(key)}`]), ...attrs];
    if (doc(field)) out += doc(field).replace(/^(?=.)/gm, indent);
    if (all.length) out += `${indent}#[serde(${all.join(", ")})]\n`;
    out += `${indent}${visibility}${name}: ${type},\n`;
  }
  return out;
}

/** A field's Rust type and serde attributes: optional fields are left out when absent, nullable ones written as null. */
function fieldType(schema, hint) {
  const def = schema._zod.def;
  if (def.type === "optional") {
    const inner = def.innerType._zod.def;
    if (inner.type === "nullable")
      return {
        type: `Option<Option<${rustType(inner.innerType, hint)}>>`,
        attrs: ["default", 'skip_serializing_if = "Option::is_none"', 'with = "crate::model_support::double_option"'],
      };
    return { type: `Option<${rustType(def.innerType, hint)}>`, attrs: ["default", 'skip_serializing_if = "Option::is_none"'] };
  }
  if (def.type === "nullable" && def.innerType._zod.def.type === "optional")
    return {
      type: `Option<Option<${rustType(def.innerType._zod.def.innerType, hint)}>>`,
      attrs: ["default", 'skip_serializing_if = "Option::is_none"', 'with = "crate::model_support::double_option"'],
    };
  return { type: rustType(schema, hint), attrs: [] };
}

function rustType(schema, hint) {
  const def = schema._zod.def;
  switch (def.type) {
    case "string":
    case "custom": // AlertText.key: a catalog key (strings::has_key checks it)
      return "String";
    case "number":
      return isInt(schema) ? "i64" : "f64";
    case "boolean":
      return "bool";
    case "unknown":
    case "any":
      return "serde_json::Value";
    case "nullable":
      return `Option<${rustType(def.innerType, hint)}>`;
    case "optional":
      return `Option<${rustType(def.innerType, hint)}>`;
    case "array":
      return `Vec<${rustType(def.element, names.get(def.element) ?? `${hint}Item`)}>`;
    case "record":
      if (def.keyType._zod.def.type !== "string") throw new Error(`${hint}: record keys must be strings`);
      return `BTreeMap<String, ${rustType(def.valueType, names.get(def.valueType) ?? `${hint}Value`)}>`;
    case "enum":
      return stringEnum(schema, Object.values(def.entries), hint);
    case "literal": {
      const values = def.values;
      if (values.every((value) => typeof value === "string")) return stringEnum(schema, values, hint);
      if (values.every((value) => typeof value === "number")) return values.every(Number.isInteger) ? "i64" : "f64";
      if (values.length === 1 && values[0] === true) return "crate::model_support::True";
      throw new Error(`${hint}: literal ${values}`);
    }
    case "union":
      return union(schema, hint);
    case "object":
      return object(schema, hint);
    default:
      throw new Error(`${hint}: zod type ${def.type} has no Rust form yet`);
  }
}

function object(schema, hint) {
  if (defined.has(schema)) return defined.get(schema);
  const name = unique(names.get(schema) ?? hint);
  defined.set(schema, name);
  const slot = defs.push("") - 1; // keep the struct before the types its fields name
  const body = fields(schema._zod.def.shape, name, "    ", "pub ");
  defs[slot] = `${doc(schema)}#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]\npub struct ${name} {\n${body}}\n`;
  return name;
}

function union(schema, hint) {
  if (defined.has(schema)) return defined.get(schema);
  const def = schema._zod.def;
  const options = def.options.map((option) => option._zod.def);
  if (options.every((option) => option.type === "literal")) {
    const values = options.flatMap((option) => option.values);
    if (values.every((value) => typeof value === "number")) return values.every(Number.isInteger) ? "i64" : "f64";
    if (values.every((value) => typeof value === "string")) return stringEnum(schema, values, hint);
  }
  const name = unique(names.get(schema) ?? hint);
  defined.set(schema, name);
  const slot = defs.push("") - 1;
  if (def.discriminator) {
    const tag = def.discriminator;
    let body = "";
    for (const option of def.options) {
      const { [tag]: literal, ...rest } = option._zod.def.shape;
      const value = literal._zod.def.values[0];
      const variant = variantName(value);
      const inner = fields(rest, name + variant, "        ", "");
      body += `    #[serde(rename = ${JSON.stringify(value)})]\n`;
      body += inner ? `    ${variant} {\n${inner}    },\n` : `    ${variant} {},\n`;
    }
    defs[slot] =
      `${doc(schema)}#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]\n#[serde(tag = ${JSON.stringify(tag)})]\npub enum ${name} {\n${body}}\n`;
    return name;
  }
  // A plain union of different kinds (AlertText's vars: string or number): the first that reads.
  const variants = def.options.map((option) => {
    const type = rustType(option, `${name}Option`);
    const label = { String: "Str", f64: "Num", i64: "Int", bool: "Bool" }[type] ?? type;
    return `    ${label}(${type}),\n`;
  });
  defs[slot] = `${doc(schema)}#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]\n#[serde(untagged)]\npub enum ${name} {\n${variants.join("")}}\n`;
  return name;
}

// Every exported schema, then every dataset (anonymous ones named after the dataset).
for (const [name, schema] of exported) {
  const type = rustType(schema, name);
  if (type !== name && !defined.has(schema)) defs.push(`pub type ${name} = ${type};\n`);
}
const datasets = [];
for (const [dataset, schema] of Object.entries(Datasets)) {
  const marker = pascal(dataset);
  datasets.push({ dataset, marker, type: rustType(schema, `${marker}Value`) });
}

const markers = datasets
  .map(
    ({ dataset, marker, type }) =>
      `    /// \`${dataset}\`\n    pub struct ${marker};\n    impl Dataset for ${marker} {\n        const NAME: &'static str = ${JSON.stringify(dataset)};\n        type Value = ${type.replace(/(?<!::)\b([A-Z]\w*)/g, (all) => (["Vec", "Option", "BTreeMap", "String"].includes(all) ? all : `super::${all}`))};\n    }\n`,
  )
  .join("");

const files = sources();
const out = `// @generated by crates/core/gen/models.mjs from src/core/models; do not edit. Run it again instead.
// sources: ${fingerprint(files)}
//! The app's models: what the engine saves and the screens show, the same JSON as \`src/core/models\`.
//! Numbers JS writes as integers come back as integers only through [\`crate::json\`]: serialize with it.
#![allow(clippy::large_enum_variant)]

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

${defs.join("\n")}
/// Every dataset the engine publishes, by name: \`Datasets\` in \`src/core/models.ts\`.
pub mod datasets {
    use super::*;

    /// A dataset's name and the shape of its value.
    pub trait Dataset {
        const NAME: &'static str;
        type Value: Serialize + serde::de::DeserializeOwned + Clone + std::fmt::Debug + PartialEq;
    }

${markers}
    /// Every dataset's name, in \`Datasets\`' order.
    pub const NAMES: &[&str] = &[${datasets.map(({ dataset }) => JSON.stringify(dataset)).join(", ")}];

    /// Whether \`value\` reads as dataset \`name\`'s shape (what the store checks a file saved by another build against).
    /// \`None\`: no such dataset.
    pub fn check(name: &str, value: &serde_json::Value) -> Option<Result<(), serde_json::Error>> {
        fn read<D: Dataset>(value: &serde_json::Value) -> Result<(), serde_json::Error> {
            D::Value::deserialize(value).map(|_| ())
        }
        Some(match name {
${datasets.map(({ dataset, marker }) => `            ${JSON.stringify(dataset)} => read::<${marker}>(value),`).join("\n")}
            _ => return None,
        })
    }

    /// \`value\` read as dataset \`name\` and written again: what survives the Rust types (the round-trip tests).
    pub fn round_trip(name: &str, value: &serde_json::Value) -> Option<Result<serde_json::Value, serde_json::Error>> {
        fn again<D: Dataset>(value: &serde_json::Value) -> Result<serde_json::Value, serde_json::Error> {
            serde_json::to_value(D::Value::deserialize(value)?)
        }
        Some(match name {
${datasets.map(({ dataset, marker }) => `            ${JSON.stringify(dataset)} => again::<${marker}>(value),`).join("\n")}
            _ => return None,
        })
    }
}
`;
const target = path.join(root, "crates/core/src/models.rs");
writeFileSync(target, out);
// As `cargo fmt` would leave it, so `cargo fmt --check` passes on the generated file.
execFileSync("rustfmt", ["--edition", "2024", target], { stdio: "inherit" });
console.log(`models.rs: ${defs.length} types, ${datasets.length} datasets`);
