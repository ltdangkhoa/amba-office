// Every shared scenario is one of the studio's, or `qa/differences.ts` says why it is not.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";
import { LEFT_OUT } from "../qa/differences.ts";

const STUDIO = join(import.meta.dirname, "..");
const shared = readdirSync(join(STUDIO, "../amba-office-qa/web/scenarios")).flatMap((f) => (/^[^.]+\.ts$/.test(f) ? [f.slice(0, -3)] : []));
const registered = [...readFileSync(join(STUDIO, "qa/scenarios.ts"), "utf8").matchAll(/^ {2}"?([\w-]+)"?: \(\) => import/gm)].map((m) => m[1]);

it("registers every shared scenario, or says why not", () => {
  const known = new Set([...registered, ...Object.keys(LEFT_OUT)]);
  expect(shared.filter((name) => !known.has(name))).toEqual([]);
});

it("gives a reason only for a shared scenario that is left out", () => {
  expect(Object.keys(LEFT_OUT).filter((name) => registered.includes(name) || !shared.includes(name))).toEqual([]);
});
