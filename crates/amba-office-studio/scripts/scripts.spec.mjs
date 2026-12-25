// @vitest-environment node
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { checkImports, problemsIn } from "./check-imports.mjs";
import { hashOf, satisfies } from "./pack.mjs";
import { fileArguments } from "./start.mjs";

const dirs = [];
afterEach(() => dirs.splice(0).forEach((d) => rmSync(d, { recursive: true, force: true })));

describe("check-imports", () => {
  const root = resolve("/studio");
  const problems = (path, text) => problemsIn(root, join(root, path), text).length;

  it("finds what leaves the studio", () => {
    expect(problems("src/App.vue", 'import x from "../../elsewhere/x";')).toBe(1);
    expect(problems("src/styles.css", '@import "../../other.css";')).toBe(1);
    expect(problems("vite.config.ts", 'alias: { a: "../amba-office/vue/src" }')).toBe(1);
  });

  it("allows packages, own files and the office crates", () => {
    expect(problems("src/host/files.ts", 'import { t } from "../i18n"; import "amba-office-vue";')).toBe(0);
    expect(problems("src-tauri/Cargo.toml", "amba-office.workspace = true")).toBe(0);
  });

  it("finds nothing in the studio itself", () => {
    expect(checkImports()).toEqual([]);
  });
});

describe("pack", () => {
  it("reads the version ranges the packages use", () => {
    expect(satisfies("0.4.9", ">=0.3.0 <0.5.0")).toBe(true);
    expect(satisfies("0.5.0", ">=0.3.0 <0.5.0")).toBe(false);
    expect(satisfies("3.6.0", "^3.5")).toBe(true);
    expect(satisfies("3.4.9", "^3.5")).toBe(false);
    expect(satisfies("4.0.0", "^3.5")).toBe(false);
    expect(satisfies("0.3.0", "^0.2.1")).toBe(false);
    expect(satisfies("0.3.0", "*")).toBe(true);
    expect(() => satisfies("1.0.0", "~1")).toThrow("range");
  });

  it("hashes names and contents, without skipped folders", () => {
    const dir = mkdtempSync(join(tmpdir(), "studio-pack-"));
    dirs.push(dir);
    mkdirSync(join(dir, "dist"));
    writeFileSync(join(dir, "a"), "1");
    const before = hashOf(dir, ["dist"]);
    writeFileSync(join(dir, "dist/b"), "2");
    expect(hashOf(dir, ["dist"])).toBe(before);
    writeFileSync(join(dir, "a"), "2");
    expect(hashOf(dir, ["dist"])).not.toBe(before);
  });
});

it("start reads files from the folder they were typed in", () => {
  expect(fileArguments(["--", "a b.xlsx", resolve("/x/c.xlsx")], resolve("/home"))).toEqual([resolve("/home/a b.xlsx"), resolve("/x/c.xlsx")]);
});
