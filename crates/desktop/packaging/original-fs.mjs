// Electron's `original-fs` outside Electron: node's own fs (update-path.mjs loads the Electron app's update code with it).
export * from "node:fs";
export { default } from "node:fs";
