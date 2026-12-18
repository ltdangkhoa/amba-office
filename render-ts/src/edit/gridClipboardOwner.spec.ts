// The grid's copy is current only while nothing else can have changed the clipboard.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

type Owner = typeof import("./gridClipboardOwner.js");

describe("gridClipboardOwner", () => {
  let owner: Owner;
  beforeEach(async () => {
    class FakeClipboard {
      async write(_items: unknown[]) {}
      async writeText(_text: string) {}
    }
    vi.stubGlobal("Clipboard", FakeClipboard);
    vi.stubGlobal("navigator", { ...navigator, clipboard: new FakeClipboard() });
    vi.resetModules();
    owner = await import("./gridClipboardOwner.js");
  });

  afterEach(() => vi.unstubAllGlobals());

  it("is not current before any grid copy", () => {
    expect(owner.gridCopyIsCurrent()).toBe(false);
  });

  it("the grid's own write keeps its copy current; any other write, copy event or blur ends it", async () => {
    owner.markGridCopy();
    await owner.gridWrite(() => navigator.clipboard.writeText("grid"));
    expect(owner.gridCopyIsCurrent()).toBe(true);
    await navigator.clipboard.writeText("a link copied elsewhere in the app");
    expect(owner.gridCopyIsCurrent()).toBe(false);

    for (const change of [
      () => navigator.clipboard.write([]),
      () => document.dispatchEvent(new Event("cut")),
      () => document.dispatchEvent(new Event("copy")),
      () => window.dispatchEvent(new Event("blur")),
      () => owner.clipboardChanged(),
    ]) {
      owner.markGridCopy();
      expect(owner.gridCopyIsCurrent()).toBe(true);
      await change();
      expect(owner.gridCopyIsCurrent()).toBe(false);
    }
  });
});
