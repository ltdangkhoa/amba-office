#!/usr/bin/env node
/**
 * Whether packed npm packages can be type-checked by an app: node check-package.mjs <file.tgz> …
 * Every file that `exports` names is there, every code entry has declaration files, and these import nothing
 * but files of the package and packages that it depends on. `npm pack --ignore-scripts` builds nothing and
 * leaves out silently what is missing, so whoever packs that way runs this.
 */
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve, sep } from "node:path";

const REPO = resolve(import.meta.dirname, "../..");
const IMPORTS = /(?:\bfrom\s*|\bimport\s*\(?\s*)["']([^"'\s]+)["']/g;

/** What is wrong with the unpacked package in `root`. */
function problemsIn(root) {
  const found = [];
  const about = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));
  const needs = Object.keys({ ...about.dependencies, ...about.peerDependencies });
  const there = (path) => path.startsWith(root + sep) && existsSync(path);

  for (const [entry, to] of Object.entries(about.exports)) {
    const targets = typeof to === "string" ? [to] : Object.values(to);
    for (const target of targets) if (!there(join(root, target))) found.push(`"${entry}": ${target} is not in the package`);
    if (!entry.endsWith(".css") && !/\.d\.ts$/.test(to.types ?? "")) found.push(`"${entry}" has no declaration files`);
  }

  for (const name of readdirSync(root, { recursive: true }).filter((f) => f.endsWith(".d.ts"))) {
    const path = join(root, name);
    // Without comments, which may have an import as an example.
    const text = readFileSync(path, "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
    if (text.includes(REPO)) found.push(`${name} has a path of this machine`);
    for (const [, spec] of text.matchAll(IMPORTS)) {
      const base = resolve(dirname(path), spec);
      const ok = spec.startsWith(".")
        ? [`${base}.d.ts`, join(base, "index.d.ts"), base.replace(/\.js$/, ".d.ts")].some(there)
        : needs.some((n) => spec === n || spec.startsWith(`${n}/`));
      if (!ok) found.push(`${name} imports "${spec}", which an app does not have`);
    }
  }
  return found;
}

const files = process.argv.slice(2);
if (!files.length) throw new Error("usage: check-package.mjs <file.tgz> …");
for (const file of files) {
  const dir = mkdtempSync(join(tmpdir(), "amba-office-package-"));
  try {
    // By name, from its folder: tar takes the colon of a Windows path for the name of a host.
    copyFileSync(file, join(dir, "package.tgz"));
    execFileSync("tar", ["-xzf", "package.tgz"], { cwd: dir, stdio: "inherit" });
    const found = problemsIn(join(dir, "package"));
    for (const problem of found) console.error(`${basename(file)}: ${problem}`);
    if (found.length) process.exitCode = 1;
    else console.error(`${basename(file)}: its declaration files are complete`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
