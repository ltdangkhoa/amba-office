// @vitest-environment node
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";

const read = (path: string) => readFileSync(join(import.meta.dirname, path), "utf8");
const names = (text: string, name: RegExp) => new Set([...text.matchAll(name)].map(([, n]) => n));

it("every command the page calls is one of the plugin", () => {
  const known = names(read("../../../crates/tauri-plugin-amba-office/src/names.in"), /"(\w+)"/g);
  const called = names(read("commands.ts") + read("deckCommands.ts"), /\boffice<[^"]*>\(\s*"(\w+)"/g);
  expect(called.size).toBeGreaterThan(80);
  expect([...called].filter((name) => !known.has(name))).toEqual([]);
});
