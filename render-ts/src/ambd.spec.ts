/*
 * Copy of the AMBA app file `src/components/office/display/ambd.spec.ts` at commit 90d9f32cd.
 * Until the app adopts this package, a fix goes to both files. Changes here: `.js` import
 * specifiers and fixture paths relative to this file.
 */
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { AmbdError, cssFont, decodeDisplayList, hitTest, MAX_COUNT, MAX_DEPTH, type DisplayList, type FontRecord, type Location } from "./ambd.js";

/** Golden bytes and their Rust-decoded dumps (crate test `display::tests::parity`). */
/** The crate's `tests/fixtures`, relative to this file so the spec also runs in the public repo. */
const fixture = (name: string) => resolve(import.meta.dirname, "../../tests/fixtures", name);
const bin = (name: string) => new Uint8Array(readFileSync(fixture(name)));
const json = (name: string) => JSON.parse(readFileSync(fixture(name), "utf8"));
const V1 = bin("display_v1.bin");
const V2 = bin("display_v2.bin");
const V3 = bin("display_v3.bin");

/** The decoded list with byte arrays as plain arrays, as in the JSON dump. */
const plain = (list: DisplayList) => ({ ...list, images: list.images.map((i) => ({ mime: i.mime, data: Array.from(i.data) })) });

/** Asserts `bytes` is refused with the typed error (and nothing else); returns it. */
function refused(bytes: Uint8Array): AmbdError {
  try {
    decodeDisplayList(bytes);
  } catch (e) {
    expect(e).toBeInstanceOf(AmbdError);
    return e as AmbdError;
  }
  throw new Error("decoded");
}

// ─── Hand-built inputs (mirroring the Rust `raw` helper) ───

class Bytes {
  b: number[] = [];
  u8(...v: number[]) {
    this.b.push(...v);
    return this;
  }
  u16(v: number) {
    return this.u8(v & 0xff, (v >> 8) & 0xff);
  }
  u32(v: number) {
    const a = new Uint8Array(4);
    new DataView(a.buffer).setUint32(0, v >>> 0, true);
    return this.u8(...a);
  }
  f32(...vs: number[]) {
    for (const v of vs) {
      const a = new Uint8Array(4);
      new DataView(a.buffer).setFloat32(0, v, true);
      this.u8(...a);
    }
    return this;
  }
}

/** A version 1 list without resources whose item stream is `items` (`count` items). */
function raw(count: number, items: (b: Bytes) => void = () => {}): Uint8Array {
  const b = new Bytes().u8(65, 77, 66, 68).u16(1).u16(0).f32(10, 10).u32(0).u32(0).u32(0).u32(count);
  items(b);
  return new Uint8Array(b.b);
}

class Rng {
  constructor(private s: bigint) {}
  next(): number {
    let s = this.s;
    s ^= (s << 13n) & 0xffffffffffffffffn;
    s ^= s >> 7n;
    s ^= (s << 17n) & 0xffffffffffffffffn;
    this.s = s;
    return Number(s & 0xffffffffn);
  }
  below(n: number) {
    return this.next() % n;
  }
}

describe("AMBD decoder (TASK-769)", () => {
  it("decodes both goldens exactly as the Rust decoder does", () => {
    for (const [bytes, dump] of [[V1, "display_v1.json"], [V2, "display_v2.json"], [V3, "display_v3.json"]] as const) {
      const list = decodeDisplayList(bytes);
      expect(plain(list)).toEqual(json(dump).list);
    }
    const v2 = decodeDisplayList(V2);
    expect(v2.version).toBe(2);
    expect(v2.items.length).toBe(17);
    expect(v2.regions.map((r) => r.location.kind)).toEqual(["page", "textSpan", "cells", "slide", "slide"]);
    const v3 = decodeDisplayList(V3);
    expect(v3.version).toBe(3);
    expect(v3.items.filter((i) => i.kind === "shadow").length).toBe(2);
    expect(decodeDisplayList(V1.buffer.slice(V1.byteOffset, V1.byteOffset + V1.byteLength)).version).toBe(1);
  });

  it("hitTest agrees with DisplayList::hit on the shared case table", () => {
    const list = decodeDisplayList(V2);
    const cases = json("display_v2.json").hits as Array<{ x: number; y: number; location: Location | null }>;
    expect(cases.length).toBeGreaterThan(30);
    for (const c of cases) expect(hitTest(list, c.x, c.y), JSON.stringify(c)).toEqual(c.location);
    expect(hitTest(decodeDisplayList(V1), 10, 10)).toBeNull();
  });

  it("cssFont formats like display::css_font, ties rounding to even", () => {
    const cases = json("display_v1.json").cssFont as Array<{ font: FontRecord; size: number; css: string }>;
    for (const c of cases) expect(cssFont(c.font, c.size), String(c.size)).toBe(c.css);
  });

  it("refuses every truncation prefix of the goldens", () => {
    for (const bytes of [V1, V2, V3]) {
      for (let n = 0; n < bytes.length; n++) refused(bytes.subarray(0, n));
    }
    expect(refused(new Uint8Array()).kind).toBe("badMagic");
    expect(refused(V1.subarray(0, 3)).kind).toBe("badMagic");
    expect(refused(V1.subarray(0, 100)).kind).toBe("malformed");
  });

  it("refuses foreign, newer, mislabelled and padded bytes", () => {
    expect(refused(new TextEncoder().encode("nope")).kind).toBe("badMagic");
    for (const v of [0, 4, 0xffff]) {
      const b = V1.slice();
      b[4] = v & 0xff;
      b[5] = v >> 8;
      expect(refused(b).kind).toBe("unsupportedVersion");
    }
    const newer = V3.slice();
    newer[4] = 4;
    newer[5] = 0;
    expect(refused(newer).message).toBe("AMBD version 4 is newer than this renderer (max 3); update amba-office-render");
    const zero = V1.slice();
    zero[4] = 0;
    expect(refused(zero).message).not.toContain("newer");
    const v1AsV2 = V1.slice();
    v1AsV2[4] = 2;
    expect(refused(v1AsV2).kind).toBe("malformed");
    // A shadow opcode in a version 2 stream is unknown there.
    const v3AsV2 = V3.slice();
    v3AsV2[4] = 2;
    expect(refused(v3AsV2).message).toContain("unknown opcode 12");
    const v2AsV1 = V2.slice();
    v2AsV1[4] = 1;
    expect(refused(v2AsV1).message).toContain("trailing");
    const padded = new Uint8Array(V1.length + 1);
    padded.set(V1);
    expect(refused(padded).message).toContain("trailing");
  });

  it("refuses malformed content the way Rust does", () => {
    expect(decodeDisplayList(raw(0)).items).toEqual([]);
    const err = (count: number, f: (b: Bytes) => void) => refused(raw(count, f));
    expect(err(1, (b) => b.u8(11))).toMatchObject({ kind: "invalid", message: expect.stringContaining("pop without") });
    expect(err(1, (b) => b.u8(10).f32(0.5))).toMatchObject({ kind: "invalid", message: expect.stringContaining("never popped") });
    expect(err(2, (b) => b.u8(10).f32(1.5).u8(11))).toMatchObject({ kind: "invalid" });
    expect(err(1, (b) => b.u8(0)).message).toContain("opcode");
    expect(err(1, (b) => b.u8(99)).message).toContain("opcode");
    expect(err(1, (b) => b.u8(1).f32(0, NaN, 1, 1).u32(0)).message).toContain("non-finite");
    expect(err(1, (b) => b.u8(1).f32(0, Infinity, 1, 1).u32(0)).message).toContain("non-finite");
    // A glyph run naming font 0 with an empty font table; its text index is also bad.
    expect(err(1, (b) => b.u8(5).u32(0).f32(12).u32(0).f32(0, 0, 0).u32(0).u32(0)).message).toContain("string index");
    expect(err(1, (b) => b.u8(6).u32(3).f32(0, 0, 1, 1).u8(0))).toMatchObject({ kind: "invalid", message: expect.stringContaining("image id") });
    expect(err(1, (b) => b.u8(6).u32(0).f32(0, 0, 1, 1).u8(2)).kind).toBe("malformed");
    expect(err(1, (b) => b.u8(3, 0, 0, 0, 255, 2).u32(0)).message).toContain("fill rule");
    expect(err(1, (b) => b.u8(3, 0, 0, 0, 255, 0).u32(1).u8(9)).message).toContain("verb");
    expect(err(1, (b) => b.u8(2).f32(0, 0, 1, 1).u32(0).f32(1).u8(3, 0)).message).toContain("line cap");
    expect(err(1, (b) => b.u8(2).f32(0, 0, 1, 1).u32(0).f32(1).u8(0, 3)).message).toContain("line join");
    expect(err(1, (b) => b.u8(2).f32(0, 0, 1, 1).u32(0).f32(-1).u8(0, 0).f32(10, 0).u32(0)).kind).toBe("invalid");
    expect(err(1, (b) => b.u8(2).f32(0, 0, 1, 1).u32(0).f32(1).u8(0, 0).f32(10, 0).u32(1).f32(-2)).kind).toBe("invalid");
    // Invalid UTF-8 in the string table.
    const s = new Bytes().u8(65, 77, 66, 68).u16(1).u16(0).f32(1, 1).u32(1).u32(2).u8(0xc3, 0x28).u32(0).u32(0).u32(0);
    expect(refused(new Uint8Array(s.b)).message).toContain("UTF-8");
    // Negative page size.
    const neg = raw(0);
    new DataView(neg.buffer).setFloat32(8, -1, true);
    expect(refused(neg)).toMatchObject({ kind: "invalid", message: "bad page size" });
  });

  it("caps nesting at MAX_DEPTH", () => {
    const ok = raw(2 * MAX_DEPTH, (b) => {
      for (let i = 0; i < MAX_DEPTH; i++) b.u8(10).f32(1);
      for (let i = 0; i < MAX_DEPTH; i++) b.u8(11);
    });
    expect(decodeDisplayList(ok).items.length).toBe(2 * MAX_DEPTH);
    const deep = raw(2 * MAX_DEPTH + 2, (b) => {
      for (let i = 0; i <= MAX_DEPTH; i++) b.u8(10).f32(1);
      for (let i = 0; i <= MAX_DEPTH; i++) b.u8(11);
    });
    expect(refused(deep).message).toContain("too deep");
  });

  it("rejects huge counts before allocating", () => {
    const items = raw(0);
    new DataView(items.buffer).setUint32(items.length - 4, 0xffffffff, true);
    expect(refused(items).message).toContain("too large");
    const strings = raw(0);
    new DataView(strings.buffer).setUint32(16, MAX_COUNT - 1, true);
    expect(refused(strings).message).toContain("too large");
    // A run claiming a million glyphs, a path a million commands, a dash a million entries.
    expect(refused(raw(1, (b) => b.u8(3, 0, 0, 0, 255, 0).u32(1 << 20))).message).toContain("too large");
    expect(refused(raw(1, (b) => b.u8(2).f32(0, 0, 1, 1).u32(0).f32(1).u8(0, 0).f32(10, 0).u32(1 << 20))).message).toContain("too large");
  });

  it("mutated goldens only ever throw AmbdError, and what decodes is valid", () => {
    const r = new Rng(0xd1cef00dn);
    const started = Date.now();
    let accepted = 0;
    for (let i = 0; i < 4000; i++) {
      const b = (i % 2 ? V2 : V1).slice();
      for (let m = 0, n = 1 + r.below(4); m < n; m++) {
        const at = r.below(b.length);
        const k = r.below(4);
        b[at] = k === 0 ? 0xff : k === 1 ? 0 : r.next() & 0xff;
      }
      try {
        decodeDisplayList(b);
        accepted++;
      } catch (e) {
        expect(e).toBeInstanceOf(AmbdError);
      }
    }
    // Overwrite every 4-byte window with a huge count.
    for (const base of [V1, V2]) {
      for (let at = 0; at + 4 <= base.length; at++) {
        const b = base.slice();
        new DataView(b.buffer).setUint32(at, 0xfffffff0, true);
        try {
          decodeDisplayList(b);
        } catch (e) {
          expect(e).toBeInstanceOf(AmbdError);
        }
      }
    }
    expect(accepted).toBeLessThan(4000);
    expect(Date.now() - started).toBeLessThan(10_000);
  });
});
