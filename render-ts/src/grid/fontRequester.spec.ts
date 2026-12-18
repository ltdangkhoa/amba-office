// The host's font requester sees each new CSS font of `fontFor` once; without one nothing is called.
import { afterEach, describe, expect, it, vi } from "vitest";
import { fontFor, setFontRequester } from "./textLayout.js";

afterEach(() => setFontRequester(null));

describe("setFontRequester", () => {
  it("is called once per new font, not for a cached one", () => {
    const seen = vi.fn();
    setFontRequester(seen);
    const f = fontFor({ fontName: "Requester Test Face", fontSize: 13, bold: true, italic: false });
    fontFor({ fontName: "Requester Test Face", fontSize: 13, bold: true, italic: false });
    expect(seen).toHaveBeenCalledTimes(1);
    expect(seen).toHaveBeenCalledWith(f);
  });

  it("calls nothing after it is cleared", () => {
    const seen = vi.fn();
    setFontRequester(seen);
    setFontRequester(null);
    fontFor({ fontName: "Requester Test Face", fontSize: 17, bold: false, italic: true });
    expect(seen).not.toHaveBeenCalled();
  });
});
