#!/usr/bin/env node
/**
 * Packs the two npm packages of this repository as npm would deliver them, installs those files here, and
 * puts documents to try into files/. Run it again after a change of a package; it also renews the documents.
 */
import { execSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, renameSync, rmSync } from "node:fs";
import { join } from "node:path";

const HERE = import.meta.dirname;
const ROOT = join(HERE, "../..");
const [RENDER, VUE, PACKED, FILES] = [join(ROOT, "render-ts"), join(ROOT, "vue"), join(HERE, "packed"), join(HERE, "files")];
/** Runs a command and gives its output. */
const run = (command, cwd) => execSync(command, { cwd, stdio: ["ignore", "pipe", "inherit"], encoding: "utf8" });

for (const dir of [PACKED, FILES]) {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir);
}

for (const dir of [RENDER, VUE]) if (!existsSync(join(dir, "node_modules"))) run("npm ci --no-audit --no-fund", dir);
rmSync(join(RENDER, "dist"), { recursive: true, force: true });
run("npm run build", RENDER);
run("npm run build:types", VUE);
for (const [name, dir] of [["amba-office-render", RENDER], ["amba-office-vue", VUE]]) {
  const file = run(`npm pack --silent --ignore-scripts --pack-destination "${PACKED}"`, dir).trim();
  renameSync(join(PACKED, file), join(PACKED, `${name}.tgz`));
  run(`node "${join(ROOT, ".github/scripts/check-package.mjs")}" "${join(PACKED, `${name}.tgz`)}"`, HERE);
}
run("npm ci --no-audit --no-fund", HERE);

const documents = { "Budget.xlsx": "financial_model.xlsx", "Letter.docx": "report.docx", "Plan.pptx": "deck_filled.pptx" };
for (const [name, from] of Object.entries(documents)) copyFileSync(join(ROOT, "tests/corpus", from), join(FILES, name));
console.log("Ready. Next: npm run build");
