#!/usr/bin/env node
/**
 * Puts the amba-office packages into node_modules exactly as npm would deliver them: build,
 * `npm pack`, unpack. They are not in package.json, because the studio runs on the sources in
 * this repository, not on the last published versions. A step whose input did not change is skipped.
 */
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { pathToFileURL } from "node:url";

export const STUDIO = resolve(import.meta.dirname, "..");
const OFFICE = resolve(STUDIO, "../..");
const MODULES = join(STUDIO, "node_modules");
const PACKED = join(STUDIO, ".packed");
const WINDOWS = process.platform === "win32";

export const PACKAGES = [
  { name: "amba-office-render", dir: join(OFFICE, "render-ts"), build: buildRender, built: ["dist"] },
  // Its declaration files are made with the sources of amba-office-render too.
  { name: "amba-office-vue", dir: join(OFFICE, "vue"), build: buildVueTypes, built: ["types"], reads: [join(OFFICE, "render-ts/src")] },
];

/** For the tests in the running app, which `qa/` holds. `start.mjs` does without it. */
export const QA_PACKAGE = { name: "amba-office-qa", dir: resolve(STUDIO, "../amba-office-qa") };

const say = (text) => console.log(`[studio] ${text}`);
const json = (path) => JSON.parse(readFileSync(path, "utf8"));

/** npm is a .cmd file on Windows, which only a shell starts. */
function npm(args, cwd, stdio = "inherit") {
  return execFileSync(WINDOWS ? "npm.cmd" : "npm", args, { cwd, stdio, shell: WINDOWS, encoding: "utf8" });
}

/** A hash of the files below `dir`, by name and content, without the folders in `skip`. */
export function hashOf(dir, skip = []) {
  const hash = createHash("sha256");
  const visit = (at) => {
    const entries = readdirSync(at, { withFileTypes: true }).sort((a, b) => (a.name < b.name ? -1 : 1));
    for (const e of entries) {
      const path = join(at, e.name);
      if (skip.includes(e.name)) continue;
      if (e.isDirectory()) visit(path);
      else if (e.isFile()) hash.update(`${relative(dir, path)}\0`).update(readFileSync(path)).update("\0");
    }
  };
  visit(dir);
  return hash.digest("hex");
}

const numbers = (version) => version.split("-")[0].split(".").map(Number);
function compare(a, b) {
  const [x, y] = [numbers(a), numbers(b)];
  for (let i = 0; i < 3; i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) - (y[i] ?? 0);
  return 0;
}

/** Whether `version` is in `range`: the forms these packages use, `*`, `^1.2`, `>=1.2 <3`, `1.2.3`. */
export function satisfies(version, range) {
  if (range === "*") return true;
  return range.split(/\s+/).every((part) => {
    const [, op, base] = /^(\^|>=|<|)(\d+(?:\.\d+)*)$/.exec(part) ?? [];
    if (base === undefined) throw new Error(`Cannot read the version range "${range}"`);
    const diff = compare(version, base);
    if (op === "<") return diff < 0;
    if (op === ">=") return diff >= 0;
    if (op === "") return diff === 0;
    const [major, minor = 0] = numbers(base);
    const next = major > 0 ? `${major + 1}` : `0.${minor + 1}`;
    return diff >= 0 && compare(version, next) < 0;
  });
}

function install() {
  const stamp = join(MODULES, ".studio-lock");
  const lock = createHash("sha256").update(readFileSync(join(STUDIO, "package-lock.json"))).digest("hex");
  if (existsSync(stamp) && readFileSync(stamp, "utf8") === lock) return;
  say("Installing the page's packages (npm ci) …");
  npm(["ci", "--no-audit", "--no-fund"], STUDIO);
  writeFileSync(stamp, lock);
}

function buildRender(dir) {
  rmSync(join(dir, "dist"), { recursive: true, force: true });
  const tsc = join(MODULES, "typescript/bin/tsc");
  execFileSync(process.execPath, [tsc, "-p", join(dir, "tsconfig.build.json")], { stdio: "inherit" });
}

/** With the package's own tools: its sources find Vue and the others only beside them. */
function buildVueTypes(dir) {
  if (!existsSync(join(dir, "node_modules"))) npm(["ci", "--no-audit", "--no-fund"], dir);
  npm(["run", "build:types"], dir);
}

function pack({ name, dir, build, built = [], reads = [] }) {
  const target = join(MODULES, name);
  const stamp = join(target, ".packed-from");
  const hash = [hashOf(dir, ["node_modules", ...built]), ...reads.map((d) => hashOf(d))].join(" ");
  if (existsSync(stamp) && readFileSync(stamp, "utf8") === hash) return;
  if (build) {
    say(`Building ${name} …`);
    build(dir);
  }
  say(`Packing ${name} …`);
  mkdirSync(PACKED, { recursive: true });
  const [{ filename }] = JSON.parse(npm(["pack", "--ignore-scripts", "--json", "--pack-destination", PACKED], dir, ["ignore", "pipe", "inherit"]));
  if (build) execFileSync(process.execPath, [join(OFFICE, ".github/scripts/check-package.mjs"), join(PACKED, filename)], { stdio: "inherit" });
  // Unpacked beside its place first: a stop half way leaves the old package.
  const fresh = join(PACKED, name);
  rmSync(fresh, { recursive: true, force: true });
  mkdirSync(fresh);
  execFileSync("tar", ["-xzf", filename, "-C", name], { cwd: PACKED, stdio: "inherit" });
  writeFileSync(join(fresh, "package/.packed-from"), hash);
  rmSync(target, { recursive: true, force: true });
  renameSync(join(fresh, "package"), target);
}

function checkPeers(packages) {
  for (const { name } of packages) {
    const { peerDependencies = {} } = json(join(MODULES, name, "package.json"));
    for (const [peer, range] of Object.entries(peerDependencies)) {
      const { version } = json(join(MODULES, peer, "package.json"));
      if (!satisfies(version, range)) throw new Error(`${name} needs ${peer} ${range}, but ${version} is installed`);
    }
  }
}

export function packAll(packages = PACKAGES) {
  install();
  packages.forEach(pack);
  checkPeers(packages);
  say("The packages are ready.");
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  packAll([...PACKAGES, QA_PACKAGE]);
}
