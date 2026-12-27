#!/usr/bin/env node
/**
 * Runs one scenario in the real studio, which stays invisible, and writes a report with
 * screenshots to `qa-report/<scenario>/` in this folder:
 *
 *   node qa/run.mjs --scenario dialogs [--no-build] [--steps id,id] [--profile perf]
 *
 * The other options are in the README of `amba-office-qa`. macOS and Windows.
 */
import { existsSync, realpathSync } from "node:fs";
import { join } from "node:path";
import { runQa } from "../../amba-office-qa/runner/run.mjs";
import { checkImports } from "../scripts/check-imports.mjs";
import { packAll, PACKAGES, QA_PACKAGE, STUDIO } from "../scripts/pack.mjs";

/** pdf.js, which reads the PDFs the studio wrote. Without it those steps are skipped. */
const PDF_READER = join(STUDIO, "node_modules/pdfjs-dist");

/** @type {import("../../amba-office-qa/runner/run.mjs").QaApp} */
const APP = {
  name: "Office Studio",
  root: STUDIO,
  manifest: join(STUDIO, "src-tauri/Cargo.toml"),
  package: "amba-office-studio",
  binary: "amba-office-studio",
  defaultScenario: "x-number-input",
  // The page servers of a studio and of another app that somebody uses by hand.
  forbiddenPorts: [1420, 1421, 1430, 1441, 1450],
  reportRoot: join(STUDIO, "qa-report"),
  // The limits of the scroll scenario were measured in a window whose grid has 754 × 517 points, and
  // the tabs of the sheet scenario are too many for that width. This one gives the studio the same.
  // The bar of a slide text is 560 points wide: its scenario has a window that is narrower.
  // Beside a column border is measured on a page that is shown at less than half its size.
  // `--env STUDIO_QA_WINDOW= --env QA_BUDGETS=report` measures the usual window instead.
  scenarioEnv: { "p-bar-narrow": { STUDIO_QA_WINDOW: "520x700" }, "w-table-size": { STUDIO_QA_WINDOW: "640x800" }, "grid-scroll-perf": { STUDIO_QA_WINDOW: "754x733" }, "x2d-sheets": { STUDIO_QA_WINDOW: "754x733" } },
  beforeBuild: () => null,
  beforeRun() {
    const problems = checkImports();
    if (problems.length) return problems.join("\n");
    packAll([...PACKAGES, QA_PACKAGE]);
    return null;
  },
  viteEnv: () => (existsSync(PDF_READER) ? { STUDIO_QA_PDF_READER: realpathSync(PDF_READER) } : {}),
  logFilter: "",
};

const args = process.argv.slice(2);
if (!args.includes("--port")) args.push("--port", "1451");

await runQa(APP, args);
