import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";
import { BUILTIN_ICONS } from "../icon/builtin";
import { isRegisteredIcon } from "../icon";
import "./index";
import { SLIDE_ICONS } from "./icons";

it("the slide editor has every icon it names, without a host's own set, and none twice", () => {
  const files = readdirSync(import.meta.dirname).filter((f) => /\.(ts|vue)$/.test(f) && !/\.(spec|testkit)\.ts$/.test(f));
  const named = new Set(files.flatMap((f) => readFileSync(join(import.meta.dirname, f), "utf8").match(/\bmdi:[a-z0-9-]+/g) ?? []));
  expect(named.size).toBeGreaterThan(30);
  expect([...named].filter((name) => !isRegisteredIcon(name))).toEqual([]);
  expect(Object.keys(SLIDE_ICONS.icons).filter((name) => name in BUILTIN_ICONS.icons || !named.has(`mdi:${name}`))).toEqual([]);
});
