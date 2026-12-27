// Writes the declaration files of the package to types/, from the sources. They are not committed: `npm pack`
// builds them (prepack), and so does everything else in this repository that packs. An app's compiler reads
// them and not our sources, so its strict options do not count for our code.
//   node scripts/build-types.mjs
import { execFileSync } from "node:child_process";
import { mkdtempSync, renameSync, rmSync } from "node:fs";
import { join, resolve } from "node:path";

const ROOT = resolve(import.meta.dirname, "..");
const TYPES = join(ROOT, "types");

// None are left when the compiler finds an error.
rmSync(TYPES, { recursive: true, force: true });
const made = mkdtempSync(join(ROOT, "node_modules/.types-"));
try {
  const cli = join(ROOT, "node_modules/vue-tsc/bin/vue-tsc.js");
  execFileSync(process.execPath, [cli, "-p", join(ROOT, "tsconfig.types.json"), "--outDir", made], { stdio: "inherit" });
  renameSync(join(made, "vue/src"), TYPES);
} finally {
  rmSync(made, { recursive: true, force: true });
}
