// The slide view has its own entry (`amba-office-vue/slides`): a host of the main entry only must
// not load it, and it does not load the other views.
import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import * as main from "../index";
import * as slides from "./index";

const SRC = resolve(import.meta.dirname, "..");
const sources = () => (readdirSync(SRC, { recursive: true }) as string[]).filter((f) => /\.(ts|vue)$/.test(f) && !/\.spec\.ts$/.test(f));
const imports = (file: string, dir: string) => new RegExp(`(from|import)\\s*\\(?\\s*["'](\\.{1,2}/${dir}(/[^"']*)?)["']`).test(readFileSync(join(SRC, file), "utf8"));

describe("the slides entry", () => {
  it("shares no name with the main entry", () => {
    expect(Object.keys(slides)).toContain("useSlidePort");
    expect(Object.keys(main).filter((name) => name in slides)).toEqual([]);
  });

  it("no file outside slides/ imports it but the Tauri entry, and it imports no other view", () => {
    const files = sources();
    expect(files.length).toBeGreaterThan(10);
    expect(files.filter((f) => !/^(slides|tauri)\//.test(f) && imports(f, "slides"))).toEqual([]);
    expect(files.filter((f) => f.startsWith("slides/") && (imports(f, "word") || imports(f, "sheet")))).toEqual([]);
  });
});
