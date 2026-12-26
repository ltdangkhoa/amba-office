import { describe, expect, it, vi } from "vitest";
import { ref } from "vue";
import type { WordHost } from "./port";
import type { DocxRange, DocxRunFormat } from "./types";
import { useWordList } from "./useWordList";

const read = vi.fn();
/** The host of "a.docx" in project "p". */
const port = { host: () => ({ runFormat: (...a: unknown[]) => read("p", "a.docx", ...a) }) as unknown as WordHost };

const RANGE: DocxRange = { from: 1, fromText: "Hai", fromOffset: 0, to: 1, toText: "Hai", toOffset: 0 };

function setup(list: DocxRunFormat["list"], listLevel: number | null, range: DocxRange = RANGE) {
  const writeList = vi.fn().mockResolvedValue({ fileVersion: "v2", revisionId: "r1" });
  const push = vi.fn();
  const refusal = vi.fn();
  const editor = { editable: ref(true), canEdit: ref(true), readOnly: ref(false), locked: ref(false), refuses: () => false, refusal, fileBusy: { busy: ref(false) }, notify: vi.fn(), writeList, push } as never;
  const fmt = { format: ref({ list, listLevel } as DocxRunFormat), shown: () => true, span: () => range, current: () => true, readAt: (r: DocxRange) => port.host().runFormat(r) } as never;
  const exclusive = (job: () => Promise<unknown>) => job();
  const l = useWordList({ editor, exclusive, fmt, port, tab: vi.fn() });
  return { l, writeList, push, refusal };
}

const tab = (shiftKey = false) => new KeyboardEvent("keydown", { key: "Tab", shiftKey, cancelable: true });

describe("useWordList", () => {
  it("moves a list item one level in or out with Tab and Shift+Tab, one undo step each", async () => {
    const { l, writeList, push } = setup("bullet", 1);
    const e = tab();
    expect(l.handleKey(e)).toBe(true);
    expect(e.defaultPrevented).toBe(true);
    await vi.waitFor(() => expect(writeList).toHaveBeenCalledWith(RANGE, "indent"));
    await vi.waitFor(() => expect(push).toHaveBeenCalledWith({ kind: "list", range: RANGE, action: "indent", revisionId: "r1" }));
    await new Promise((r) => setTimeout(r)); // its turn is over
    expect(l.handleKey(tab(true))).toBe(true);
    await vi.waitFor(() => expect(writeList).toHaveBeenCalledWith(RANGE, "outdent"));
  });

  it("keeps Tab outside a list and stops at the first and last levels", () => {
    const outside = setup("none", null);
    const e = tab();
    expect(outside.l.handleKey(e)).toBe(false);
    expect(e.defaultPrevented).toBe(false);
    const top = setup("number", 0);
    expect(top.l.handleKey(tab(true))).toBe(true);
    const bottom = setup("number", 8);
    expect(bottom.l.handleKey(tab())).toBe(true);
    expect(top.writeList).not.toHaveBeenCalled();
    expect(bottom.writeList).not.toHaveBeenCalled();
  });

  it("types a tab inside an item: Tab moves the level only at the item's start (WL2)", () => {
    const mid = setup("bullet", 0, { ...RANGE, fromOffset: 2, toOffset: 2 });
    const e = tab();
    expect(mid.l.handleKey(e)).toBe(false);
    expect(e.defaultPrevented).toBe(false);
    expect(mid.writeList).not.toHaveBeenCalled();
    const many = setup("bullet", 0, { ...RANGE, fromOffset: 2, to: 3, toOffset: 1 });
    expect(many.l.handleKey(tab())).toBe(true);
  });

  it("takes Enter on an empty item and Backspace at an item's start out of the list, only in a list", async () => {
    const inList = setup("bullet", 0);
    read.mockResolvedValueOnce({ list: "bullet" });
    expect(await inList.l.key("backspace")).toBe(true);
    expect(inList.writeList).toHaveBeenCalledWith(RANGE, "clear");
    const plain = setup("none", null);
    read.mockResolvedValueOnce({ list: "none" });
    expect(await plain.l.key("backspace")).toBe(false);
    expect(plain.writeList).not.toHaveBeenCalled();
    // An item already known is not asked for: the file says whether there was a list to end.
    const unread = setup("bullet", 0);
    read.mockRejectedValue({ kind: "failed", message: "" });
    // Neither known nor told: no guess.
    expect(await unread.l.key("backspace")).toBe(null);
    expect(unread.writeList).not.toHaveBeenCalled();
    read.mockClear();
    expect(await unread.l.key("backspace", undefined, true)).toBe(true);
    expect(read).not.toHaveBeenCalled();
    unread.writeList.mockResolvedValue(null);
    unread.refusal.mockReturnValue({ kind: "refused", reason: "noChange" });
    expect(await unread.l.key("backspace", undefined, true)).toBe(false);
    unread.refusal.mockReturnValue({ kind: "busy" });
    expect(await unread.l.key("backspace", undefined, true)).toBe(null);
    // Enter only counts on an empty paragraph.
    expect(await setup("bullet", 0).l.key("enter")).toBe(false);
  });
});
