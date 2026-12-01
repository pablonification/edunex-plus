// Bug-ledger rule (docs/rust/bugs.toml 9a5d548f) about the engine's disk on the phone (mobile/src/host/storage.ts),
// held as a property against a pretend phone disk that can die partway through a write, as a phone does when the app is
// killed or the battery runs out: the file being written holds half its text, and nothing after that reaches the disk.
import { describe, expect, it, vi } from "vitest";

const disk = vi.hoisted(() => {
  const files = new Map<string, string>();
  const dirs = new Set<string>(["document"]);
  /** The next writeSync stops after this many characters and the disk dies: nothing more is written until a restart. */
  const state = { cutAfter: null as number | null, dead: false };
  const join = (...parts: (string | { path: string })[]) => parts.map((p) => (typeof p === "string" ? p : p.path)).join("/");
  class Directory {
    readonly path: string;
    constructor(...parts: (string | { path: string })[]) {
      this.path = join(...parts);
    }
    get name() {
      return this.path.split("/").at(-1)!;
    }
    get exists() {
      return dirs.has(this.path);
    }
    create() {
      if (state.dead) return;
      const parts = this.path.split("/");
      for (let i = 1; i <= parts.length; i++) dirs.add(parts.slice(0, i).join("/"));
    }
    delete() {
      if (state.dead) return;
      for (const d of [...dirs]) if (d === this.path || d.startsWith(`${this.path}/`)) dirs.delete(d);
      for (const f of [...files.keys()]) if (f.startsWith(`${this.path}/`)) files.delete(f);
    }
    list() {
      const inside = (p: string) => p.startsWith(`${this.path}/`) && !p.slice(this.path.length + 1).includes("/");
      return [...[...dirs].filter(inside).map((d) => new Directory(d)), ...[...files.keys()].filter(inside).map((f) => new File(f))];
    }
  }
  class File {
    readonly path: string;
    constructor(...parts: (string | { path: string })[]) {
      this.path = join(...parts);
    }
    get name() {
      return this.path.split("/").at(-1)!;
    }
    get parentDirectory() {
      return new Directory(this.path.split("/").slice(0, -1).join("/"));
    }
    get exists() {
      return files.has(this.path);
    }
    async text() {
      return files.get(this.path) ?? "";
    }
    writeSync(text: string) {
      if (state.dead) return;
      if (state.cutAfter !== null) {
        files.set(this.path, text.slice(0, state.cutAfter));
        state.cutAfter = null;
        state.dead = true;
        return;
      }
      files.set(this.path, text);
    }
    moveSync(to: File) {
      if (state.dead) return;
      files.set(to.path, files.get(this.path) ?? "");
      files.delete(this.path);
    }
    delete() {
      if (state.dead) return;
      files.delete(this.path);
    }
  }
  return { files, state, Directory, File };
});

vi.mock("../../../mobile/node_modules/expo-file-system", () => ({ Directory: disk.Directory, File: disk.File, Paths: { document: "document" } }));

import { PhoneStorage } from "../../../mobile/src/host/storage";
import { gen, Random } from "../../differential/properties/check";

describe("a dataset on the phone's disk (bugs.toml 9a5d548f)", () => {
  it("a dataset file on the phone is written whole before it replaces the old one", async () => {
    const write = gen.tuple(gen.constantFrom("datasets/edunex.tasks", "datasets/six.bills", "sync.json"), gen.integer({ min: 0, max: 400 }), gen.boolean());
    const random = new Random(9_548);
    for (let run = 0; run < 100; run++) {
      const steps = gen.array(write, { minLength: 1, maxLength: 12 })(random);
      disk.files.clear();
      let storage = new PhoneStorage(`engine-${run}`);
      const kept = new Map<string, string>();
      for (const [key, size, crash] of steps) {
        const text = JSON.stringify({ key, items: Array.from({ length: size }, (_, i) => i) });
        disk.state.cutAfter = crash ? Math.floor(text.length / 2) : null;
        await storage.write(key, text);
        if (disk.state.dead) {
          // The phone comes back: the app starts again on what the disk holds.
          disk.state.dead = false;
          storage = new PhoneStorage(`engine-${run}`);
        } else kept.set(key, text);
        // Whatever died partway, each key reads whole: the new value, or the one before it.
        for (const [k, value] of kept) expect(await storage.read(k), `run ${run}`).toBe(value);
        for (const k of await storage.list("datasets/")) expect(k.endsWith(".tmp")).toBe(false);
      }
    }
  });
});
