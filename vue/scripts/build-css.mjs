// Builds the committed stylesheets with the Tailwind 4 CLI: dist/amba-office-vue.css from src/styles.css, and
// dist/<part>.css for every part of the package that has its own src/<part>/styles.css.
//   node scripts/build-css.mjs          write the files
//   node scripts/build-css.mjs --check  rebuild to temp files; exit 1 if a committed file differs
//
// After Tailwind, the `@layer properties` fallback (custom-property defaults for browsers without
// @property) is rescoped from `*` to elements carrying `ao:` classes, so the sheet never styles
// a host element the package did not render.
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SCOPE = '[class*="ao:"]';
const PARTS = readdirSync(join(ROOT, "src")).filter((part) => existsSync(join(ROOT, "src", part, "styles.css"))).sort();

export function postprocess(css) {
  return css
    .replace(/^\/\*! tailwindcss v[^*]*\*\/\n/, "/*! amba-office-vue | built with tailwindcss (MIT License) */\n")
    .replace(
      /\*, ::before, ::after, ::backdrop \{/g,
      `:where(${SCOPE}), :where(${SCOPE})::before, :where(${SCOPE})::after, :where(${SCOPE})::backdrop {`,
    );
}

/** The input of one sheet; the main one leaves out the folders that have their own. */
const input = (part) => readFileSync(join(ROOT, "src", part, "styles.css"), "utf8") + (part ? "" : PARTS.map((p) => `@source not "./${p}/";\n`).join(""));

function build(part, target) {
  const cli = join(ROOT, "node_modules/@tailwindcss/cli/dist/index.mjs");
  // From the input's own folder: that is where the CLI starts looking for paths and for classes.
  execFileSync(process.execPath, [cli, "-i", "-", "-o", target], { cwd: join(ROOT, "src", part), input: input(part), stdio: ["pipe", "ignore", "pipe"] });
  writeFileSync(target, postprocess(readFileSync(target, "utf8")));
}

const check = process.argv.includes("--check");
const dir = check ? mkdtempSync(join(tmpdir(), "amba-office-vue-css-")) : join(ROOT, "dist");
try {
  for (const part of ["", ...PARTS]) {
    const name = `${part || "amba-office-vue"}.css`;
    build(part, join(dir, name));
    if (!check) {
      console.log(`wrote dist/${name}`);
      continue;
    }
    const committed = join(ROOT, "dist", name);
    if (!existsSync(committed) || readFileSync(join(dir, name), "utf8") !== readFileSync(committed, "utf8")) {
      console.error(`dist/${name} is stale: run \`npm run build:css\` and commit it.`);
      process.exitCode = 1;
    } else console.log(`dist/${name} is up to date`);
  }
} finally {
  if (check) rmSync(dir, { recursive: true, force: true });
}
