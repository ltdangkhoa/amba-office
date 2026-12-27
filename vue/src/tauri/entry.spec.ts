// `amba-office-vue/tauri` is the one part of the package that needs a Tauri app, and it loads an editor only for a file
// that needs it.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { describe, expect, it } from "vitest";

const SRC = resolve(import.meta.dirname, "..");
const read = (file: string) => readFileSync(join(SRC, file), "utf8");

/** What `file` loads at once. Imports of types are gone when it runs, and `import(…)` waits. */
function loads(file: string): string[] {
  const code = read(file).replace(/^\s*(\/\*\*?|\*).*$/gm, "");
  const from = [...code.matchAll(/^\s*(?:import|export)\s+(?!type\b)(?:[^;"']*?\sfrom\s+)?["']([^"']+)["']/gm)];
  return from.filter(([line]) => !/\{\s*(type [^,}]+,?\s*)+\}/.test(line)).map(([, path]) => path);
}

function reached(entry: string): { files: Set<string>; packages: Set<string> } {
  const files = new Set<string>();
  const packages = new Set<string>();
  const visit = (file: string) => {
    if (files.has(file)) return;
    files.add(file);
    for (const path of loads(file)) {
      if (!path.startsWith(".")) {
        packages.add(path);
        continue;
      }
      const at = resolve(SRC, dirname(file), path);
      const found = [at, `${at}.ts`, join(at, "index.ts")].find((f) => /\.(ts|vue)$/.test(f) && existsSync(f));
      if (!found) throw new Error(`${file} imports ${path}`);
      visit(relative(SRC, found));
    }
  };
  visit(entry);
  return { files, packages };
}

describe("the Tauri entry", () => {
  it("no other part of the package imports it, or Tauri", () => {
    const others = (readdirSync(SRC, { recursive: true }) as string[]).filter((f) => /\.(ts|vue)$/.test(f) && !f.startsWith("tauri/"));
    expect(others.length).toBeGreaterThan(100);
    expect(others.filter((f) => /["'](@tauri-apps\/|\.{1,2}\/tauri(\/|["']))/.test(read(f)))).toEqual([]);
  });

  it("an app without Tauri need not install it", () => {
    const { peerDependencies, peerDependenciesMeta } = JSON.parse(readFileSync(join(SRC, "../package.json"), "utf8"));
    expect(peerDependencies["@tauri-apps/api"]).toBe("^2");
    expect(peerDependenciesMeta["@tauri-apps/api"]).toEqual({ optional: true });
  });

  it("loads none of the three editors before a file needs one", () => {
    const { files, packages } = reached("tauri/index.ts");
    expect([...files]).toContain("tauri/OfficeEditor.vue");
    expect([...packages]).toContain("@tauri-apps/api/window");
    expect([...files].filter((f) => /^(sheet|word|slides)\//.test(f) || /^tauri\/(Sheet|Word|Slides)Pane\.vue$/.test(f))).toEqual([]);
    expect([...reached("tauri/SheetPane.vue").files].filter((f) => /^(word|slides)\//.test(f))).toEqual([]);
  });
});
