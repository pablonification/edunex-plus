// RAM of a process tree, the way the board counts it: the sum of PSS + SwapPss
// (so pages pushed to swap still count) over a process and every descendant.
import fs from "node:fs";

export function descendants(root) {
  const kids = new Map();
  for (const pid of fs.readdirSync("/proc").filter((d) => /^\d+$/.test(d))) {
    try {
      const ppid = fs
        .readFileSync(`/proc/${pid}/stat`, "utf8")
        .replace(/^.*\) /, "")
        .split(" ")[1];
      if (!kids.has(ppid)) kids.set(ppid, []);
      kids.get(ppid).push(pid);
    } catch {}
  }
  const out = [];
  const walk = (pid) => {
    out.push(pid);
    for (const k of kids.get(String(pid)) ?? []) walk(k);
  };
  walk(String(root));
  return out;
}

/** { mib, processes: [{ pid, name, mib }] } */
export function treeMemory(root) {
  const processes = [];
  for (const pid of descendants(root)) {
    try {
      const rollup = fs.readFileSync(`/proc/${pid}/smaps_rollup`, "utf8");
      const kb = (key) => Number(rollup.match(new RegExp(`^${key}:\\s+(\\d+)`, "m"))?.[1] ?? 0);
      const name = fs.readFileSync(`/proc/${pid}/comm`, "utf8").trim();
      processes.push({ pid, name, mib: (kb("Pss") + kb("SwapPss")) / 1024 });
    } catch {}
  }
  return { mib: Math.round(processes.reduce((s, p) => s + p.mib, 0) * 10) / 10, processes };
}

if (import.meta.main && process.argv[2]) console.log(JSON.stringify(treeMemory(process.argv[2])));
