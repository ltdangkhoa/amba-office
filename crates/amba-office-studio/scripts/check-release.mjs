#!/usr/bin/env node
/**
 * Nothing of the tests in the running app (`qa/`) may be in a release of the studio.
 *
 *   node scripts/check-release.mjs                  reads the Rust sources
 *   node scripts/check-release.mjs --binary <path>  looks into a built program too
 *
 * The crate `amba-office-qa` is empty without debug assertions, and every use of it, and of the
 * modules `qa` of the studio and of its plugin, sits right under GATE. A use without it still builds in a debug app, so
 * only this check, or a release build, finds it.
 */
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const STUDIO = join(import.meta.dirname, "..");
const SOURCES = join(STUDIO, "src-tauri/src");
const PLUGIN = join(STUDIO, "../tauri-plugin-amba-office/src");
const CRATE = join(STUDIO, "../amba-office-qa/src/lib.rs");
const GATE = '#[cfg(all(debug_assertions, feature = "qa"))]';
/** Words only the tests put into a program. */
export const MARKERS = ["qa_snapshot", "qa_finish", "qa_fixture", "AMBA_QA_DEV_URL", "QA GUARD TRIPPED"];

/** The uses of the tests in `text`, the source of `name`, that a release would have too. */
export function ungated(name, text) {
  const lines = text.split("\n");
  return lines.flatMap((line, i) => {
    const code = line.replace(/\/\/.*$/, "");
    if (!/\bqa::|\bmod qa;|\bamba_office_qa\b/.test(code)) return [];
    const [above, before] = [lines[i - 1] ?? "", lines[i - 2] ?? ""];
    // Of a statement over two lines, the attribute is above the first one.
    const gated = above.includes(GATE) || (/^\s*(let|if)\b[^;{]*$/.test(above) && before.includes(GATE));
    return gated ? [] : [`${name}:${i + 1}: a use of the tests without ${GATE}: ${line.trim()}`];
  });
}

/** Whether the crate of the tests is empty in a release, by the source of its `lib.rs`. */
export const emptyInRelease = (text) => text.startsWith("#![cfg(debug_assertions)]\n");

export function sourceProblems() {
  const found = [SOURCES, PLUGIN].flatMap((dir) => {
    // The plugin has the crate of the tests for its unit tests only, so no build of it does.
    const own = (f) => f.endsWith(".rs") && f !== "qa.rs" && !(dir === PLUGIN && f.endsWith("_tests.rs"));
    const files = readdirSync(dir, { recursive: true }).filter(own);
    return files.flatMap((f) => ungated(f, readFileSync(join(dir, f), "utf8")));
  });
  if (!emptyInRelease(readFileSync(CRATE, "utf8"))) found.push("amba-office-qa/src/lib.rs must start with #![cfg(debug_assertions)]");
  return found;
}

/** The words of the tests in the program `bytes`. */
export const markersIn = (bytes) => MARKERS.filter((m) => bytes.includes(m));

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
  const at = process.argv.indexOf("--binary");
  const found = sourceProblems();
  if (at > 0) found.push(...markersIn(readFileSync(process.argv[at + 1])).map((m) => `the program contains "${m}"`));
  for (const problem of found) console.error(problem);
  if (found.length) process.exit(1);
  console.log("A release has nothing of the tests.");
}
