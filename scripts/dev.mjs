// `pnpm dev`: engine API (cargo, debug) + studio UI with hot reload at http://localhost:5173.
import { killTree, say, start } from "./_util.mjs";

say("Starting the engine on :4747 and the studio on http://localhost:5173 (Ctrl+C stops both)");
const children = [
  start("cargo", ["run", "-p", "vh-cli", "--bin", "cutroom", "--", "serve", "--projects-dir", "projects", "--port", "4747"]),
  start("pnpm", ["--filter", "@video-harness/studio", "dev"]),
];

let stopping = false;
const stop = (code = 0) => {
  if (stopping) return;
  stopping = true;
  children.forEach(killTree);
  process.exit(code);
};
process.on("SIGINT", () => stop(0));
process.on("SIGTERM", () => stop(0));
children.forEach((c) => c.on("exit", (code) => stop(code ?? 0)));
