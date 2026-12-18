// Builds dist/amba-office-vue.css from src/styles.css with the Tailwind 4 CLI.
//   node scripts/build-css.mjs          write the file
//   node scripts/build-css.mjs --check  rebuild to a temp file; exit 1 if the committed file differs
//
// After Tailwind, the `@layer properties` fallback (custom-property defaults for browsers without
// @property) is rescoped from `*` to elements carrying `ao:` classes, so the sheet never styles
// a host element the package did not render.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const OUT = join(ROOT, "dist/amba-office-vue.css");
const SCOPE = '[class*="ao:"]';

export function postprocess(css) {
  return css
    .replace(/^\/\*! tailwindcss v[^*]*\*\/\n/, "/*! amba-office-vue | built with tailwindcss (MIT License) */\n")
    .replace(
      /\*, ::before, ::after, ::backdrop \{/g,
      `:where(${SCOPE}), :where(${SCOPE})::before, :where(${SCOPE})::after, :where(${SCOPE})::backdrop {`,
    );
}

function build(target) {
  const cli = join(ROOT, "node_modules/@tailwindcss/cli/dist/index.mjs");
  execFileSync(process.execPath, [cli, "-i", join(ROOT, "src/styles.css"), "-o", target], {
    cwd: ROOT,
    stdio: ["ignore", "ignore", "pipe"],
  });
  writeFileSync(target, postprocess(readFileSync(target, "utf8")));
}

if (process.argv.includes("--check")) {
  const dir = mkdtempSync(join(tmpdir(), "amba-office-vue-css-"));
  try {
    const fresh = join(dir, "amba-office-vue.css");
    build(fresh);
    let committed = "";
    try {
      committed = readFileSync(OUT, "utf8");
    } catch {
      // missing: reported below
    }
    if (readFileSync(fresh, "utf8") !== committed) {
      console.error("dist/amba-office-vue.css is stale: run `npm run build:css` and commit the result.");
      process.exit(1);
    }
    console.log("dist/amba-office-vue.css is up to date.");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
} else {
  build(OUT);
  console.log(`wrote ${OUT}`);
}
