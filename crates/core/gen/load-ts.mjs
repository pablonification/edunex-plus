// The TypeScript the generators read, as the repository's other scripts run it (scripts/report-replay.mjs):
// bundled by esbuild for this run, next to the packages it imports, then imported. `contents` is the entry's
// TypeScript (a few `export … from` lines), resolved from the repository's root. `dirname`: what
// `import.meta.dirname` means in the bundle, for code that finds files beside itself (test/kit/fixtures.ts).
import path from "node:path";
import { pathToFileURL } from "node:url";
import { build } from "esbuild";

export async function loadTs(root, name, contents, { dirname } = {}) {
  const out = path.join(root, "node_modules", ".cache", `rust-${name}.mjs`);
  await build({
    stdin: { contents, resolveDir: root, loader: "ts", sourcefile: `${name}.ts` },
    outfile: out,
    bundle: true,
    platform: "node",
    format: "esm",
    packages: "external",
    logLevel: "error",
    ...(dirname ? { define: { "import.meta.dirname": JSON.stringify(path.join(root, dirname)) } } : {}),
  });
  return import(pathToFileURL(out).href);
}
