// The lookups beside the caret model in Rust, over the cases that the crate wrote.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { decodePages, differences, type Case, type PlaceCase } from "./cases.testkit";
import { pageBytes, TOP, LEFT, CHAR, LINE } from "./lines.testkit";

/** Relative to this file, so that the spec also runs in the public repo. */
const FOLDER = resolve(import.meta.dirname, "../../../tests/fixtures/text_links");
const names = existsSync(FOLDER) ? readdirSync(FOLDER).filter((f) => f.endsWith(".json")).map((f) => f.slice(0, -5)) : [];

describe.skipIf(!existsSync(FOLDER))("the same answers as the caret model", () => {
  it("has cases", () => expect(names).not.toEqual([]));

  it.each(names)("%s", (name) => {
    const c = JSON.parse(readFileSync(join(FOLDER, `${name}.json`), "utf8")) as Case;
    const pages = decodePages(Array.from({ length: c.pages }, (_, n) => new Uint8Array(readFileSync(join(FOLDER, `${name}.${n}.bin`)))));
    expect([c.places.length, c.clicks.length, c.boxes.length].every(Boolean)).toBe(true);
    expect(differences(pages, c).slice(0, 40)).toEqual([]);
  });
});

describe("the comparison itself", () => {
  /** "Hi " / "it": the example of the format. */
  const pages = decodePages([pageBytes({}, [{ paragraph: 0, lines: [{ text: "Hi ", marks: [[0, 6], [2, 13]] }, { text: "it", marks: [[0, 6], [2, 5]] }] }])]);
  const at = (line: number, index: number): [number, number, number, number] => [0, 0, line, index];
  /** Line, index, offset, then left, right, word left, word right. */
  const place = (line: number, index: number, steps: [number, number][], up: [number, number], down: [number, number]): PlaceCase => {
    const [left, right, wordLeft, wordRight] = steps.map((s) => at(...s));
    const x = LEFT + CHAR * index;
    const side = line === 0 && index === 3 ? "before" : "after";
    return { at: at(line, index), paragraph: 0, offset: line * 3 + index, side, bar: [x, TOP + LINE * line + 3, 13], left, right, wordLeft, wordRight, home: at(line, 0), end: at(line, line ? 2 : 3), up: [[x, at(...up)]], down: [[x, at(...down)]] };
  };
  const good = (): Case => ({
    pages: 1,
    places: [
      place(0, 0, [[0, 0], [0, 1], [0, 0], [0, 2]], [0, 0], [1, 0]),
      place(0, 1, [[0, 0], [0, 2], [0, 0], [0, 2]], [0, 0], [1, 1]),
      place(0, 2, [[0, 1], [1, 0], [0, 0], [1, 2]], [0, 0], [1, 2]),
      place(0, 3, [[0, 2], [1, 1], [0, 0], [1, 2]], [0, 0], [1, 2]),
      place(1, 0, [[0, 2], [1, 1], [0, 0], [1, 2]], [0, 0], [1, 2]),
      place(1, 1, [[1, 0], [1, 2], [1, 0], [1, 2]], [0, 1], [1, 2]),
      place(1, 2, [[1, 1], [1, 2], [1, 0], [1, 2]], [0, 2], [1, 2]),
    ],
    clicks: [{ page: 0, x: LEFT + 8, y: TOP + 5, hit: at(0, 1), word: [at(0, 0), at(0, 3)] }],
    boxes: [{ from: at(0, 1), to: at(1, 1), rects: [[[LEFT + CHAR, TOP + 3, CHAR, 13], [LEFT + 2 * CHAR, TOP + 3, CHAR, 13], [LEFT, TOP + LINE + 3, CHAR, 13]]] }],
  });

  it("finds nothing in answers that are right", () => {
    expect(differences(pages, good())).toEqual([]);
  });

  it("finds each wrong answer, and each place that is left out", () => {
    const changed = (change: (c: Case) => void) => {
      const c = good();
      change(c);
      return differences(pages, c);
    };
    for (const key of ["left", "right", "wordLeft", "wordRight", "home", "end"] as const) expect(changed((c) => (c.places[1][key] = "step")), key).toHaveLength(2);
    expect(changed((c) => (c.places[4].up[0][1] = at(0, 1)))[0]).toBe("0,0,1,0 up at 72: [0,0,0,0] in place of [0,0,0,1]");
    expect(changed((c) => (c.places[4].down = []))).toEqual(["0,0,1,0 down: not in the case"]);
    expect(changed((c) => c.places.pop())).toEqual(["0,0,1,2: not in the case"]);
    expect(changed((c) => (c.places[2].bar[0] += 0.1))).toHaveLength(1);
    expect(changed((c) => (c.places[3].side = "after")).length).toBeGreaterThan(0);
    expect(changed((c) => (c.clicks[0].hit = null))).toHaveLength(2);
    expect(changed((c) => (c.clicks[0].word = [at(0, 0), at(0, 2)]))).toHaveLength(1);
    expect(changed((c) => c.boxes[0].rects[0].pop())).toHaveLength(3);
  });
});
