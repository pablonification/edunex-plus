// The pretend world over loopback HTTP, for an engine in another process:
//   node_modules/.bin/jiti test/differential/serve.ts --port 8787 [--scenario first-sync]
// Prints one line, `{"port":8787}`, once it listens. ./README.md has the wire and the control endpoints.
import { controlCall } from "./loopback";
import { startWorldServer } from "./world-server";

process.env.TZ = "Asia/Jakarta";
const arg = (name: string) => {
  const at = process.argv.indexOf(`--${name}`);
  return at === -1 ? undefined : process.argv[at + 1];
};
const server = await startWorldServer(Number(arg("port") ?? 0));
const scenario = arg("scenario");
if (scenario) await controlCall(server.port, "reset", { scenario });
console.log(JSON.stringify({ port: server.port }));
for (const signal of ["SIGINT", "SIGTERM"] as const) process.on(signal, () => void server.close().then(() => process.exit(0)));
