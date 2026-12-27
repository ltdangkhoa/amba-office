#!/usr/bin/env node
/**
 * Type-checks an app on the packed npm packages: node check-types.mjs <folder with the app's node_modules>.
 * The app is vue/consumer, with strict options that our own sources do not have, and a file made here that
 * imports every entry of the packages. With `vue-tsc` and with plain `tsc`, which reads no Vue file, and
 * each with and without `skipLibCheck`; without it only what the compiler says about our files counts.
 */
import { spawnSync } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

if (!process.argv[2]) throw new Error("usage: check-types.mjs <folder with node_modules>");
const MODULES = join(resolve(process.argv[2]), "node_modules");
const OURS = ["amba-office-render", "amba-office-vue"];

/** Imports of every code entry, each used, so that the compiler reads all. */
function everyEntry() {
  const entries = OURS.flatMap((name) => {
    const { exports } = JSON.parse(readFileSync(join(MODULES, name, "package.json"), "utf8"));
    return Object.keys(exports).filter((e) => !e.endsWith(".css")).map((e) => name + e.slice(1));
  });
  return entries.map((entry, i) => `export * as entry${i} from "${entry}";\n`).join("");
}

/** The lines that count: about the app, about our packages, and those about no file. */
function errorsIn(output) {
  return output.split("\n").filter((line) => {
    if (!/\berror TS\d+:/.test(line)) return false;
    const [, name] = /^.*node_modules[\\/]((?:@[^\\/]+[\\/])?[^\\/]+)[\\/].*?\(\d+,\d+\): error/.exec(line) ?? [];
    return !name || OURS.includes(name);
  });
}

const app = mkdtempSync(join(tmpdir(), "amba-office-app-"));
try {
  cpSync(join(import.meta.dirname, "../../vue/consumer"), app, { recursive: true });
  writeFileSync(join(app, "entries.ts"), everyEntry());
  symlinkSync(MODULES, join(app, "node_modules"), "junction");
  for (const cli of ["vue-tsc/bin/vue-tsc.js", "typescript/bin/tsc"]) {
    for (const skip of ["true", "false"]) {
      const { status, stdout, stderr } = spawnSync(process.execPath, [join(MODULES, cli), "-p", app, "--pretty", "false", "--skipLibCheck", skip], { cwd: app, encoding: "utf8" });
      const errors = errorsIn(stdout);
      // A compiler that fails must have said why.
      if (status !== 0 && !/\berror TS\d+:/.test(stdout)) errors.push(stdout + stderr || `ended with ${status}`);
      console.log(`${cli.split("/")[0]}, skipLibCheck ${skip}: ${errors.length ? "errors" : "passes"}`);
      for (const error of errors) console.error(error);
      if (errors.length) process.exitCode = 1;
    }
  }
} finally {
  rmSync(app, { recursive: true, force: true });
}
