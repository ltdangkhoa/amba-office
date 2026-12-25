// Half an emoji in one argument makes a host refuse the whole call, so none leaves the page. The
// case table is the one the crate and an app's page read (`tests/fixtures/typed_text_cases.json`).
import fs from "node:fs";
import path from "node:path";
import { afterEach, describe, expect, it, vi } from "vitest";
import { cutText, wholeCalls, wholeText, wholeValue } from "./index.js";

const { cases } = JSON.parse(fs.readFileSync(path.resolve(import.meta.dirname, "../../tests/fixtures/typed_text_cases.json"), "utf8")) as { cases: { name: string; text: string }[] };
const units = (hex: string) =>
  hex
    .split(" ")
    .filter(Boolean)
    .map((u) => String.fromCharCode(parseInt(u, 16)))
    .join("");
/** Whether `s` is text a strict reader takes: UTF-8 has no way to write a half. */
const strict = (s: string) => new TextDecoder().decode(new TextEncoder().encode(s)) === s;

describe("whole text", () => {
  it.each(cases)("$name", ({ text }) => {
    const raw = units(text);
    const whole = wholeText(raw);
    expect(strict(whole)).toBe(true);
    // Nothing else goes: a cell of a sheet can keep a control character.
    if (strict(raw)) expect(whole).toBe(raw);
    else expect(whole).toBe([...raw].filter(strict).join(""));
  });

  describe("in a WebKit without a test of its own", () => {
    const proto = String.prototype as { isWellFormed?: unknown };
    const own = proto.isWellFormed;
    afterEach(() => void (proto.isWellFormed = own));
    it("is the same", () => {
      const expected = cases.map((c) => wholeText(units(c.text)));
      delete proto.isWellFormed;
      expect(cases.map((c) => wholeText(units(c.text)))).toEqual(expected);
    });
  });

  it("is rebuilt only when it has a half", () => {
    const replace = vi.spyOn(String.prototype, "replace");
    wholeValue({ a: "plain", b: ["\u{1f600}", "a\u0001"] });
    expect(replace).not.toHaveBeenCalled();
    replace.mockRestore();
  });

  it("is cut before an emoji that does not fit, not in it", () => {
    const text = "ab\u{1f600}c";
    expect([0, 1, 2, 3, 4, 5, 9].map((n) => cutText(text, n))).toEqual(["", "a", "ab", "ab", "ab\u{1f600}", text, text]);
  });
});

describe("the data of a call", () => {
  it("without a half is the very same object, with one only the way to it is new", () => {
    const clean = { path: "p", cells: [{ row: 1, value: "a\u{1f600}" }], none: null, gone: undefined, odd: [Number.NaN, -0] };
    expect(wholeValue(clean)).toBe(clean);
    const other = { value: "x" };
    const cells = [{ value: "b\ude00" }, other];
    const out = wholeValue({ cells });
    expect(out).toEqual({ cells: [{ value: "b" }, { value: "x" }] });
    expect(out.cells[1]).toBe(other);
  });

  it("keeps the names of its fields", () => {
    const out = wholeValue({ "k\ud83d": "v\ud83d", plain: 1 });
    expect(out).toEqual({ "k\ud83d": "v", plain: 1 });
  });

  it("passes bytes and buffers on and never looks into them", () => {
    const seen = vi.fn();
    const watched = <T extends object>(o: T) => new Proxy(o, { get: (t, k) => (seen(k), Reflect.get(t, k)), ownKeys: (t) => (seen("keys"), Reflect.ownKeys(t)) });
    const parts = [new Uint8Array(4), new Uint8ClampedArray(4), new Float64Array(2), new ArrayBuffer(8), new DataView(new ArrayBuffer(2)), new Blob(["x"])].map(watched);
    const out = wholeValue({ text: "a\ud83d", parts });
    expect(out.parts).toBe(parts);
    expect(seen).not.toHaveBeenCalled();
  });
});

describe("the calls of a host", () => {
  const half = "a\ud83d";

  it("get whole texts, however deep they are, and all else as it was", async () => {
    const write = vi.fn(async (..._: unknown[]) => "done");
    const calls = wholeCalls({ write });
    const [bytes, day, clean] = [new Uint8Array([1]), new Date(0), { cells: [{ value: "a\u0001\u{1f600}" }] }];
    const cells = [{ row: 1, value: half, runs: [{ text: `${half}b`, bold: true }] }, { row: 2, value: null }];
    expect(await calls.write("S", cells, bytes, day, clean, undefined, 3)).toBe("done");
    const [args] = write.mock.calls;
    expect(args[1]).toEqual([{ row: 1, value: "a", runs: [{ text: "ab", bold: true }] }, { row: 2, value: null }]);
    expect(args[0]).toBe("S");
    expect([args[2], args[3], args[4]].map((x, i) => x === [bytes, day, clean][i])).toEqual([true, true, true]);
    expect(args.slice(5)).toEqual([undefined, 3]);
    // The caller's own data is not changed.
    expect(cells[0].value).toBe(half);
    expect(wholeValue(cells)[1]).toBe(cells[1]);
  });

  it("are asked for each time, with the host as `this`, also when it is frozen", () => {
    let binary = false;
    const host = Object.freeze({
      name: "h",
      get table() {
        return binary ? undefined : (text: string) => text;
      },
      who(text: string) {
        return `${this.name}:${text}`;
      },
    });
    const calls = wholeCalls(host);
    expect([calls.name, calls.who(half), calls.table?.(half), "table" in calls]).toEqual(["h", "h:a", "a", true]);
    expect(calls.who).toBe(calls.who);
    binary = true;
    expect(calls.table).toBeUndefined();
  });
});
