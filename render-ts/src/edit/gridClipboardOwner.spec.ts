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

  it("a change while the cells of the first copy are read is noticed", () => {
    const before = owner.clipboardGeneration();
    window.dispatchEvent(new Event("blur"));
    expect(owner.clipboardGeneration()).not.toBe(before);
  });

  it("a change while the first copy is written is noticed", async () => {
    const before = owner.clipboardGeneration();
    await owner.gridWrite(async () => {});
    expect(owner.clipboardGeneration()).toBe(before);
    await owner.gridWrite(async () => void window.dispatchEvent(new Event("blur")));
    expect(owner.clipboardGeneration()).not.toBe(before);
  });

  it("a copy the clipboard did not take: older than what comes later, newer than what lay there", () => {
    const same = (a: string, b: string) => a === b;
    owner.markGridCopy();
    expect(owner.copyBeatsClipboard("other", same)).toBe(false);
    owner.clipboardLacksCopy();
    expect([owner.clipboardTextWanted(), owner.copyBeatsClipboard("other", same)]).toEqual([true, true]);
    owner.clipboardLacksCopy("before");
    expect(["before", "later", null].map((t) => owner.copyBeatsClipboard(t, same))).toEqual([true, false, true]);
    owner.clipboardChanged();
    expect(["before", "later", null].map((t) => owner.copyBeatsClipboard(t, same))).toEqual([true, false, false]);
    owner.markGridCopy();
    owner.clipboardLacksCopy();
    owner.clipboardChanged();
    // Not known, and learned too late.
    owner.clipboardLacksCopy("before");
    expect([owner.clipboardTextWanted(), owner.copyBeatsClipboard("before", same)]).toEqual([false, false]);
    owner.markGridCopy();
    owner.clipboardLacksCopy();
    owner.clipboardTookCopy();
    expect(owner.copyBeatsClipboard("before", same)).toBe(false);
  });

  it("another write of the page counts while the grid's own is not answered yet", async () => {
    owner.markGridCopy();
    void owner.gridWrite(() => new Promise(() => {}));
    await navigator.clipboard.writeText("a link");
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
