#!/usr/bin/env node
/**
 * Starts the studio from the repository: node start.mjs [file …]. Prepares the packages, serves
 * the page and builds and runs the app. Closing the window ends everything; so does Ctrl-C.
 * Only processes started here are stopped.
 */
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { connect } from "node:net";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { checkImports } from "./check-imports.mjs";
import { packAll, STUDIO } from "./pack.mjs";

const PORT = 1450;
const say = (text) => console.log(`[studio] ${text}`);

/** The files of the command line as absolute paths. `from` is where the person typed them. */
export function fileArguments(args, from) {
  return args.filter((a) => a !== "--").map((a) => resolve(from, a));
}

/** Whether something answers on the port. */
function answers() {
  const at = (host) =>
    new Promise((done) => {
      const socket = connect({ port: PORT, host });
      const end = (yes) => {
        socket.destroy();
        done(yes);
      };
      socket.once("connect", () => end(true)).once("error", () => end(false));
    });
  return Promise.all([at("127.0.0.1"), at("::1")]).then((all) => all.includes(true));
}

async function main() {
  // A package manager runs this in the repository's root and names the person's folder.
  const files = fileArguments(process.argv.slice(2), process.env.INIT_CWD || process.cwd());
  const missing = files.filter((f) => !existsSync(f));
  if (missing.length) throw new Error(`No such file: ${missing.join(", ")}`);
  if (await answers()) throw new Error(`Port ${PORT} is in use. Is the studio running already? Close it and try again.`);
  const problems = checkImports();
  if (problems.length) throw new Error(problems.join("\n"));
  packAll();

  const running = new Set();
  const stopAll = () => running.forEach((child) => child.kill());
  const run = (command, args) => {
    const child = spawn(command, args, { cwd: STUDIO, stdio: "inherit" });
    running.add(child);
    const ended = new Promise((done, fail) => {
      child.once("error", fail);
      child.once("exit", (code, signal) => done(code ?? (signal ? 130 : 1)));
    }).finally(() => running.delete(child));
    // Seen by whoever waits for it; here only so that it never counts as unhandled.
    ended.catch(() => {});
    return ended;
  };
  for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, stopAll);

  try {
    say("Serving the page …");
    let served = true;
    const page = run(process.execPath, [join(STUDIO, "node_modules/vite/bin/vite.js")]);
    page.catch(() => {}).finally(() => (served = false));
    while (!(await answers())) {
      if (!served) throw new Error("The page could not be served.");
      await new Promise((done) => setTimeout(done, 200));
    }
    say("Building and starting the app. The first build takes several minutes …");
    const manifest = join(STUDIO, "src-tauri/Cargo.toml");
    const app = run("cargo", ["run", "--manifest-path", manifest, "-p", "amba-office-studio", "--", ...files]);
    process.exitCode = await app;
  } finally {
    stopAll();
  }
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  main().catch((e) => {
    console.error(`[studio] ${e.message}`);
    process.exitCode = 1;
  });
}
