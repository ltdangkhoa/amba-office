import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cssFont, type FontRecord } from "./ambd.js";
import { faceDescriptor, quoteFamily, registerFonts, type FontTarget } from "./fonts.js";

/** jsdom has no FontFace: a stand-in that refuses empty font data on load. */
class FakeFace {
  status = "unloaded";
  readonly weight: string;
  readonly style: string;
  constructor(
    readonly family: string,
    readonly source: unknown,
    desc: { weight?: string; style?: string } = {},
  ) {
    if (typeof source === "string") throw new Error("URL sources are not used");
    this.weight = desc.weight ?? "normal";
    this.style = desc.style ?? "normal";
  }
  load() {
    const ok = (this.source as ArrayBuffer).byteLength > 0;
    this.status = ok ? "loaded" : "error";
    return ok ? Promise.resolve(this) : Promise.reject(new DOMException("bad font", "SyntaxError"));
  }
}

function fakeSet() {
  const faces: FakeFace[] = [];
  const target: FontTarget = {
    add: (f) => faces.push(f as unknown as FakeFace),
    delete: (f) => faces.splice(faces.indexOf(f as unknown as FakeFace), 1),
    forEach: (cb) => faces.slice().forEach((f) => cb(f as unknown as FontFace)),
  };
  return { faces, target };
}

const bytes = (n = 4) => new Uint8Array(n).buffer;

beforeEach(() => vi.stubGlobal("FontFace", FakeFace));
afterEach(() => vi.unstubAllGlobals());

describe("registerFonts", () => {
  it("builds FontFaces from the bytes with the family cssFont asks for, adds and loads them", async () => {
    const { faces, target } = fakeSet();
    const data = bytes();
    const r = await registerFonts(
      [
        { family: "Noto Sans", weight: 400, italic: false, data },
        { family: "Noto Sans", weight: 700, italic: true, data },
      ],
      target,
    );
    expect(r).toEqual({ added: 2, skipped: 0, failed: [] });
    expect(faces.map((f) => [f.family, f.weight, f.style, f.status])).toEqual([
      ["Noto Sans", "400", "normal", "loaded"],
      ["Noto Sans", "700", "italic", "loaded"],
    ]);
    expect(faces[0].source).toBe(data);
    // The face is registered bare; the canvas font shorthand quotes the same name.
    const rec: FontRecord = { family: "Noto Sans", weight: 700, italic: true, syntheticBold: false, syntheticItalic: false, face: 0, wght: null };
    expect(cssFont(rec, 12)).toBe(`italic 700 12px ${quoteFamily(faces[1].family)}`);
  });

  it("falls back to the quoted family when the browser refuses the bare name", async () => {
    class Picky extends FakeFace {
      constructor(family: string, source: unknown, desc?: { weight?: string; style?: string }) {
        if (/^\d/.test(family)) throw new DOMException("bad family", "SyntaxError");
        super(family, source, desc);
      }
    }
    vi.stubGlobal("FontFace", Picky);
    const { faces, target } = fakeSet();
    const r = await registerFonts([{ family: "3 of 9", weight: 400, italic: false, data: bytes() }], target);
    expect(r.added).toBe(1);
    expect(faces.map((f) => f.family)).toEqual(['"3 of 9"']);
  });

  it("skips faces already registered, by anyone, and duplicates within one call", async () => {
    const { faces, target } = fakeSet();
    target.add(new FakeFace("Carlito", bytes(), { weight: "normal" }) as unknown as FontFace);
    target.add(new FakeFace('"Caladea"', bytes(), { weight: "bold", style: "italic" }) as unknown as FontFace);
    const r = await registerFonts(
      [
        { family: "Carlito", weight: 400, italic: false, data: bytes() },
        { family: "Caladea", weight: 700, italic: true, data: bytes() },
        { family: "Carlito", weight: 700, italic: false, data: bytes() },
        { family: "Carlito", weight: 700, italic: false, data: bytes() },
      ],
      target,
    );
    expect(r).toMatchObject({ added: 1, skipped: 3 });
    expect(faces.length).toBe(3);
    expect((await registerFonts([{ family: "Carlito", weight: 700, italic: false, data: bytes() }], target)).skipped).toBe(1);
  });

  it("reports faces the browser refuses and leaves them out of the target", async () => {
    const { faces, target } = fakeSet();
    const r = await registerFonts(
      [
        { family: "Bad", weight: 400, italic: false, data: bytes(0) },
        { family: "Good", weight: 400, italic: false, data: bytes() },
      ],
      target,
    );
    expect(r.added).toBe(1);
    expect(r.failed).toMatchObject([{ family: "Bad", weight: 400, italic: false }]);
    expect(faces.map((f) => f.family)).toEqual(["Good"]);
    // A refused face can be registered again later.
    expect((await registerFonts([{ family: "Bad", weight: 400, italic: false, data: bytes() }], target)).added).toBe(1);
  });

  it("quotes families like cssFont", () => {
    expect(quoteFamily('A "B" \\ C')).toBe('"A \\"B\\" \\\\ C"');
  });
});

describe("faceDescriptor", () => {
  const data = new ArrayBuffer(0);
  it("registers a synthesised bold or italic face plain, so the browser synthesises the style", () => {
    expect(faceDescriptor({ family: "A", weight: 700, italic: false, data })).toEqual({ weight: "700", italic: false });
    expect(faceDescriptor({ family: "A", weight: 700, italic: false, syntheticBold: true, data })).toEqual({ weight: "400", italic: false });
    expect(faceDescriptor({ family: "A", weight: 400, italic: true, synthetic_italic: true, data })).toEqual({ weight: "400", italic: false });
    expect(faceDescriptor({ family: "A", weight: 700, italic: true, synthetic_bold: true, data })).toEqual({ weight: "400", italic: true });
  });
});
