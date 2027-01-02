import { afterEach, describe, expect, it, vi } from "vitest";
import { decodePicture, keptSizes, PAGE_KEPT_PIXELS, PICTURE_KEPT_PIXELS, pictureSize } from "./pictures.js";

const bytes = (...parts: Array<string | number[]>) => new Uint8Array(parts.flatMap((p) => (typeof p === "string" ? [...p].map((c) => c.charCodeAt(0)) : p)));
const be = (n: number, size: number) => Array.from({ length: size }, (_, i) => (n >>> (8 * (size - 1 - i))) & 255);
const le = (n: number, size: number) => be(n, size).reverse();
const png = (w: number, h: number) => bytes("\x89PNG\r\n\x1a\n", be(13, 4), "IHDR", be(w, 4), be(h, 4), [8, 6, 0, 0, 0]);

describe("pictureSize", () => {
  it("reads the size of every kind of picture", () => {
    expect(pictureSize(png(16_384, 9))).toEqual({ width: 16_384, height: 9 });
    expect(pictureSize(bytes("GIF89a", le(300, 2), le(200, 2)))).toEqual({ width: 300, height: 200 });
    expect(pictureSize(bytes("BM", le(0, 12), le(40, 4), le(300, 4), le(-200, 4)))).toEqual({ width: 300, height: 200 });
    // A JPEG with a comment, tables and a filler byte before its frame.
    const jpeg = bytes([0xff, 0xd8, 0xff, 0xfe], be(5, 2), "abc", [0xff, 0xc4], be(4, 2), [0, 0], [0xff, 0xff, 0xc2], be(17, 2), [8], be(200, 2), be(300, 2), [3, 0, 0, 0]);
    expect(pictureSize(jpeg)).toEqual({ width: 300, height: 200 });
    expect(pictureSize(bytes("RIFF", le(0, 4), "WEBPVP8X", le(10, 4), [0, 0, 0, 0], le(299, 3), le(199, 3)))).toEqual({ width: 300, height: 200 });
    expect(pictureSize(bytes("RIFF", le(0, 4), "WEBPVP8L", le(10, 4), [0x2f], le(299 | (199 << 14), 4), [0, 0, 0, 0, 0]))).toEqual({ width: 300, height: 200 });
    expect(pictureSize(bytes("RIFF", le(0, 4), "WEBPVP8 ", le(10, 4), [0, 0, 0, 0x9d, 1, 0x2a], le(300, 2), le(200, 2)))).toEqual({ width: 300, height: 200 });
  });

  it("does not know the size of other or broken data", () => {
    for (const d of [bytes(), bytes("<svg/>"), png(0, 5), png(1, 1).slice(0, 20), bytes([0xff, 0xd8, 0xff, 0xda, 0, 4, 0, 0, 0, 0, 0, 0]), bytes([0xff, 0xd8, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12])]) expect(pictureSize(d)).toBeNull();
  });
});

describe("keptSizes", () => {
  const pixels = (s: { width: number; height: number } | null) => (s ? s.width * s.height : 0);
  it("keeps usual pictures as they are and large ones smaller, alone and together", () => {
    expect(keptSizes([{ width: 4_000, height: 3_000 }, null])).toEqual([null, null]);
    const [one] = keptSizes([{ width: 16_000, height: 8_000 }]);
    expect([pixels(one) <= PICTURE_KEPT_PIXELS, one!.width / one!.height]).toEqual([true, 2]);
    const many = keptSizes(Array.from({ length: 40 }, () => ({ width: 8_000, height: 8_000 })));
    expect(many.reduce((n, s) => n + pixels(s), 0)).toBeLessThanOrEqual(PAGE_KEPT_PIXELS);
    // One that is refused takes nothing from the others.
    expect(keptSizes([{ width: 60_000, height: 60_000 }, { width: 4_000, height: 3_000 }])).toEqual([null, null]);
  });
});

describe("decodePicture", () => {
  afterEach(() => vi.unstubAllGlobals());
  it("refuses a picture that is too large, and decodes large ones one after the other", async () => {
    const open: Array<() => void> = [];
    const calls: unknown[] = [];
    vi.stubGlobal("createImageBitmap", (_: Blob, o?: object) => (calls.push(o), new Promise((yes) => open.push(() => yes({})))));
    await expect(decodePicture(png(16_384, 16_384), "image/png")).rejects.toThrow("too large");
    const all = [decodePicture(png(12_000, 12_000), "image/png", { width: 5_000, height: 5_000 }), decodePicture(png(12_000, 12_000), "image/png"), decodePicture(png(100, 100), "image/png")];
    await Promise.resolve();
    expect(calls).toEqual([{ resizeWidth: 5_000, resizeHeight: 5_000, resizeQuality: "high" }, undefined]);
    open.splice(0).forEach((go) => go());
    await vi.waitFor(() => expect(calls).toHaveLength(3));
    open.splice(0).forEach((go) => go());
    await Promise.all(all);
  });
});
