import { describe, expect, it, vi } from "vitest";
import { nextTick, ref, shallowRef } from "vue";
import type { WordHost } from "./port";
import type { DocxPageLayout } from "./types";
import { isDeletion, noteCaret, useWordNotes } from "./useWordNotes";

const insertNote = vi.fn();
const deleteRefs = vi.fn();
/** The host of "a.docx" in project "p". */
const host = {
  insertNote: (...a: unknown[]) => insertNote("p", "a.docx", ...a),
  deleteNoteRefs: (...a: unknown[]) => deleteRefs("p", "a.docx", ...a),
} as unknown as WordHost;

const frag = (paragraph: number, text: string) => ({ paragraph, page: 0, start: 0, text, rect: { x: 0, y: 0, w: 10, h: 10 } });

/** Body paragraphs 0 and 1, then (in `v2`) footnote 1's paragraph as story id 2. */
function layoutOf(version: string, withNote: boolean): DocxPageLayout {
  return {
    fileVersion: version,
    fragments: [frag(0, "Hello world"), frag(1, "Second"), ...(withNote ? [frag(2, "1 ")] : [])],
    storyBase: 2,
    stories: withNote ? [{ kind: "footnote", part: "word/footnotes.xml", note: "1", host: 0, ordinal: 0, index: 0 }] : [],
  } as never;
}

function setup(caret: { paragraph: number | null; offset: number | null } | null = { paragraph: 0, offset: 5 }) {
  const layout = shallowRef<DocxPageLayout | null>(layoutOf("v1", false));
  const pendingCaret = shallowRef<unknown>(null);
  const push = vi.fn();
  const notify = vi.fn();
  const writeOwner = vi.fn(async (call: (host: WordHost, base: string) => Promise<unknown>) => call(host, "v1"));
  let refused: ((p: number, e: string, t: string) => boolean) | null = null;
  const editor = { editable: ref(true), readOnly: ref(false), refuses: () => false, notify, push, writeOwner, pendingCaret, onNoteRefused: (fn: typeof refused) => (refused = fn) } as never;
  const focusViewer = vi.fn();
  const n = useWordNotes({ editor, exclusive: (job) => job(), layout: () => layout.value, caretPosition: () => caret, focusViewer, t: (k) => k });
  return { n, layout, pendingCaret, push, notify, writeOwner, focusViewer, refused: () => refused! };
}

describe("useWordNotes", () => {
  it("inserts a footnote at the caret as one undo step and puts the caret at the end of the new note", async () => {
    insertNote.mockResolvedValueOnce({ fileVersion: "v2", revisionId: "r1", part: "word/footnotes.xml", note: "1" });
    const s = setup();
    expect(await s.n.insert("footnote")).toBe(true);
    expect(insertNote).toHaveBeenCalledWith("p", "a.docx", 0, 5, "Hello world", "footnote", "v1");
    expect(s.push).toHaveBeenCalledWith(expect.objectContaining({ kind: "owner", revisionId: "r1" }));
    // The caret waits for the layout that shows the note.
    expect(s.pendingCaret.value).toBeNull();
    s.layout.value = layoutOf("v2", true);
    await nextTick();
    expect(s.pendingCaret.value).toEqual({ paragraph: 2, offset: 2, version: "v2" });
    expect(s.focusViewer).toHaveBeenCalled();
  });

  it("takes ⌥⌘F / ⌥⌘D (Ctrl+Alt+F / D) and offers both items in the menu", async () => {
    insertNote.mockResolvedValue({ fileVersion: "v2", revisionId: "r2", part: "word/endnotes.xml", note: "1" });
    const s = setup();
    const mac = /mac/i.test(navigator.platform || navigator.userAgent || "");
    const key = (code: string, alt = true) => new KeyboardEvent("keydown", { code, key: code.slice(3).toLowerCase(), altKey: alt, metaKey: mac, ctrlKey: !mac, cancelable: true });
    expect(s.n.handleKey(key("KeyF", false))).toBe(false);
    const e = key("KeyD");
    expect(s.n.handleKey(e)).toBe(true);
    expect(e.defaultPrevented).toBe(true);
    await vi.waitFor(() => expect(insertNote).toHaveBeenLastCalledWith("p", "a.docx", 0, 5, "Hello world", "endnote", "v1"));
    expect(s.n.menuItems().map((i) => i.id)).toEqual(["insert-footnote", "insert-endnote"]);
    insertNote.mockReset();
  });

  it("refuses outside body text and without a caret, writing nothing", async () => {
    const inNote = setup({ paragraph: 2, offset: 0 });
    inNote.layout.value = layoutOf("v1", true);
    expect(await inNote.n.insert("footnote")).toBe(false);
    expect(inNote.notify).toHaveBeenCalledWith("wnote_need_body", true);
    const none = setup(null);
    expect(await none.n.insert("endnote")).toBe(false);
    expect(none.notify).toHaveBeenCalledWith("wimg_need_caret", true);
    expect(insertNote).not.toHaveBeenCalled();
  });

  it("writes a deletion refused as a note again as the deletion of the reference and its note", async () => {
    deleteRefs.mockResolvedValueOnce({ fileVersion: "v2", revisionId: "r9", caret: 5 });
    const s = setup();
    // A body paragraph: taken (no notice), written as one undo step.
    expect(s.refused()(0, "Hello1 world", "Hello world")).toBe(true);
    await vi.waitFor(() => expect(deleteRefs).toHaveBeenCalledWith("p", "a.docx", 0, "Hello1 world", "Hello world", "v1"));
    await vi.waitFor(() => expect(s.push).toHaveBeenCalledWith(expect.objectContaining({ kind: "owner", revisionId: "r9" })));
    // Typing mixed in, or a note's own mark: left to the refusal notice.
    expect(s.refused()(0, "Hello1 world", "Hello world!")).toBe(false);
    s.layout.value = layoutOf("v1", true);
    expect(s.refused()(2, "1 ", " ")).toBe(false);
    expect(deleteRefs).toHaveBeenCalledTimes(1);
    expect(isDeletion("ab12c", "abc")).toBe(true);
    expect(isDeletion("abc", "abd")).toBe(false);
  });

  it("finds a note's caret only in a layout that has it", () => {
    expect(noteCaret(layoutOf("v2", true), "word/footnotes.xml", "1")).toEqual({ paragraph: 2, offset: 2 });
    expect(noteCaret(layoutOf("v1", false), "word/footnotes.xml", "1")).toBeNull();
  });
});
