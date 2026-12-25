#!/usr/bin/env node
/**
 * The studio must work from the published packages alone, so nothing in it may reach into the
 * rest of the repository. Fails on an import of the page, or a path in one of its config files,
 * that leaves this folder.
 */
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { pathToFileURL } from "node:url";

const STUDIO = resolve(import.meta.dirname, "..");
const IMPORTS = /(?:\bfrom\s*|\bimport\s*\(?\s*|\bnew URL\(\s*|\burl\(\s*)["']([^"']+)["']/g;
const STRINGS = /["']([^"']+)["']/g;

const inside = (root, path) => path === root || path.startsWith(root + sep);

/** What is wrong with the file `path` (below `root`) that holds `text`. */
export function problemsIn(root, path, text) {
  const found = [];
  const rel = relative(root, path).split(sep).join("/");
  const leaves = (spec) => /^\.{1,2}(\/|$)/.test(spec) && !inside(root, resolve(dirname(path), spec));
  const config = /^(vite\.config\.ts|tsconfig\.json)$/.test(rel);
  for (const [, spec] of text.matchAll(config ? STRINGS : IMPORTS)) {
    if (leaves(spec)) found.push(`${rel}: "${spec}" leaves the studio`);
  }
  return found;
}

function filesBelow(dir) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const path = join(dir, e.name);
    if (e.isDirectory()) return ["node_modules", "gen", "target"].includes(e.name) ? [] : filesBelow(path);
    return /\.(ts|vue|css|html|rs|toml|json|mjs)$/.test(e.name) ? [path] : [];
  });
}

/** Everything wrong in the studio at `root`. The scripts may leave it. */
export function checkImports(root = STUDIO) {
  const files = ["src", "src-tauri"].flatMap((dir) => filesBelow(join(root, dir)));
  // The runner of the tests may leave it, as the scripts.
  files.push(...filesBelow(join(root, "qa")).filter((f) => f !== join(root, "qa/run.mjs")));
  const top = ["index.html", "vite.config.ts", "tsconfig.json"].map((name) => join(root, name));
  return [...files, ...top].flatMap((path) => problemsIn(root, path, readFileSync(path, "utf8")));
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const found = checkImports();
  for (const problem of found) console.error(problem);
  if (found.length) process.exit(1);
  console.log("The studio imports nothing from outside.");
}
