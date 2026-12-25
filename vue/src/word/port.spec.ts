import { createApp, h } from "vue";
import { describe, expect, it, vi } from "vitest";
import { installWordFonts, provideWordPort, useWordPort, wordFonts, type WordPort } from "./index";

describe("the Word port", () => {
  it("is found below the view that provides it, and missed with a clear error", () => {
    const port = { t: (k: string) => `t:${k}` } as unknown as WordPort;
    let got: WordPort | null = null;
    const Child = { setup: () => ((got = useWordPort()), () => null) };
    createApp({ setup: () => (provideWordPort(port), () => h(Child)) }).mount(document.createElement("div"));
    expect(got).toBe(port);
    const app = createApp(Child);
    app.config.warnHandler = () => {};
    expect(() => app.mount(document.createElement("div"))).toThrow("No Word port");
  });

  it("keeps font callbacks from before the host's fonts, in order, and follows the fonts installed last", () => {
    const calls: string[] = [];
    const off = wordFonts.onLoaded(() => void calls.push("first"));
    const off2 = wordFonts.onLoaded(() => void calls.push("second"));
    expect(() => wordFonts.request("12px A")).not.toThrow();
    const host = () => {
      let cb: (() => void) | null = null;
      return { request: vi.fn(), onLoaded: (f: () => void) => ((cb = f), () => void (cb = null)), load: () => cb?.() };
    };
    const [a, b] = [host(), host()];
    installWordFonts(a);
    a.load();
    expect(calls).toEqual(["first", "second"]);
    installWordFonts(b);
    a.load();
    expect(calls).toHaveLength(2);
    off();
    b.load();
    expect(calls).toEqual(["first", "second", "second"]);
    wordFonts.request("12px B");
    expect(a.request).not.toHaveBeenCalled();
    expect(b.request).toHaveBeenCalledWith("12px B");
    off2();
  });
});
