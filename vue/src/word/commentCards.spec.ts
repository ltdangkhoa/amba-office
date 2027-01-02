import { describe, expect, it, vi } from "vitest";
import { ref, shallowRef } from "vue";
import type { WordHost } from "./port";
import type { DocxComment, DocxPageLayout } from "./types";
import { CARDS_ALL, cardsNear, commentThreads, stackCards, threadAt } from "./commentCards";
import { useWordComments } from "./useWordComments";

const addComment = vi.fn();
const resolveComment = vi.fn();
/** The host of "a.docx" in project "p". */
const host = {
  addComment: (...a: unknown[]) => addComment("p", "a.docx", ...a),
  resolveComment: (...a: unknown[]) => resolveComment("p", "a.docx", ...a),
} as unknown as WordHost;
const port = { setting: { load: () => null, save: () => {} } };

const c = (id: string, start: [number, number] | null, end: [number, number] | null, parent: string | null = null, done = false): DocxComment => ({
  id,
  author: "An",
  initials: "A",
  date: null,
  text: `c${id}`,
  parent,
  done,
  start,
  end,
});

describe("commentThreads", () => {
  it("groups replies under their thread and orders threads by range, unplaced last", () => {
    const t = commentThreads([c("9", null, null), c("3", [2, 0], [2, 4]), c("4", [2, 0], [2, 4], "3"), c("1", [0, 5], [1, 2])]);
    expect(t.map((x) => x.root.id)).toEqual(["1", "3", "9"]);
    expect(t[1].replies.map((r) => r.id)).toEqual(["4"]);
  });

  it("has 20,000 comments with 20,000 replies at once, and only the cards near the view in the page", () => {
    const list = Array.from({ length: 20_000 }, (_, i) => [c(`${i}`, [i, 0], [i, 4]), c(`r${i}`, [i, 0], [i, 4], `${i}`)]).flat();
    const from = performance.now();
    const t = commentThreads(list);
    expect(performance.now() - from).toBeLessThan(2_000);
    expect([t.length, t[19_999].replies.map((r) => r.id)]).toEqual([20_000, ["r19999"]]);
    const tops = new Map(t.map((th, i) => [th.root.id, i * 100]));
    const near = cardsNear(t, tops, 500_000, "7").map((th) => th.root.id);
    expect([near[0], near[1], near.at(-1), near.length]).toEqual(["7", "4971", "5029", 60]);
    // A few are all there, however far away.
    expect(cardsNear(t.slice(0, CARDS_ALL), tops, 500_000, null)).toHaveLength(CARDS_ALL);
  });

  it("finds the innermost thread at a place", () => {
    const t = commentThreads([c("1", [0, 0], [3, 0]), c("2", [1, 2], [1, 6])]);
    expect(threadAt(t, 1, 4)?.root.id).toBe("2");
    expect(threadAt(t, 2, 0)?.root.id).toBe("1");
    expect(threadAt(t, 4, 0)).toBeNull();
  });
});

describe("stackCards", () => {
  it("pushes cards down so they never overlap", () => {
    const tops = stackCards(
      [
        { id: "a", want: 100, height: 50 },
        { id: "b", want: 110, height: 40 },
        { id: "c", want: 300, height: 40 },
      ],
      8,
    );
    expect([...tops.values()]).toEqual([100, 158, 300]);
  });

  it("keeps the focused card at its anchor and moves the cards above it up", () => {
    const tops = stackCards(
      [
        { id: "a", want: 100, height: 50 },
        { id: "b", want: 110, height: 40 },
      ],
      8,
      "b",
    );
    expect([tops.get("a"), tops.get("b")]).toEqual([52, 110]);
  });
});

function setup(locked = false) {
  const layout = shallowRef<DocxPageLayout | null>({ fileVersion: "v1", fragments: [], comments: [c("0", [0, 0], [0, 5], null, false)] } as never);
  const push = vi.fn();
  const notify = vi.fn();
  const writeOwner = vi.fn(async (call: (host: WordHost, base: string) => Promise<unknown>) => call(host, "v1"));
  const editor = { editable: ref(true), locked: ref(locked), readOnly: ref(false), notify, push, writeOwner } as never;
  let span: { from: number; fromText: string; fromOffset: number; to: number; toText: string; toOffset: number } | null = { from: 0, fromText: "Hello", fromOffset: 0, to: 0, toText: "Hello", toOffset: 5 };
  const w = useWordComments({
    port,
    editor,
    exclusive: (job) => job(),
    layout,
    lists: shallowRef(new Map()),
    selection: { sel: ref(null) } as never,
    textOf: () => null,
    fragmentsOf: () => [],
    span: () => span,
    caretPosition: () => null,
    tops: () => [0],
    scale: () => 1,
    reveal: vi.fn(),
    ensure: vi.fn(),
    emitMenu: vi.fn(),
    t: (k) => k,
  });
  return { w, push, notify, setSpan: (s: typeof span) => (span = s) };
}

describe("useWordComments", () => {
  it("adds a comment on the selection as one undo step", async () => {
    addComment.mockResolvedValueOnce({ fileVersion: "v2", revisionId: "r1", id: "1" });
    const { w, push } = setup();
    expect(w.startAdd()).toBe(true);
    expect(w.cardTops.value.has("draft")).toBe(true);
    expect(await w.submitAdd("Xem lại")).toBe(true);
    expect(addComment).toHaveBeenCalledWith("p", "a.docx", expect.objectContaining({ from: 0, toOffset: 5 }), "Xem lại", "v1");
    expect(push).toHaveBeenCalledWith(expect.objectContaining({ kind: "owner", revisionId: "r1" }));
    expect(w.draft.value).toBeNull();
    expect(w.active.value).toBe("1");
  });

  it("asks for a selection first, and resolves a thread", async () => {
    resolveComment.mockResolvedValueOnce({ fileVersion: "v2", revisionId: "r2", id: "0" });
    const { w, notify, setSpan } = setup();
    setSpan(null);
    expect(w.startAdd()).toBe(false);
    expect(notify).toHaveBeenCalledWith("wcm_need_selection", true);
    expect(await w.resolve("0", true)).toBe(true);
    expect(resolveComment).toHaveBeenCalledWith("p", "a.docx", "0", true, "v1");
  });

  it("toggles the margin and offers ⌥⌘M only to a writable file", () => {
    const { w } = setup();
    expect(w.visible.value).toBe(true);
    w.toggle();
    expect(w.visible.value).toBe(false);
    w.toggle();
    expect(w.menuItems().map((i) => i.id)).toEqual(["add-comment"]);
  });

  it("shows the cards of a read-only file but offers no write", async () => {
    const { w } = setup(true);
    expect(w.visible.value).toBe(true);
    expect(w.canWrite.value).toBe(false);
    expect(w.menuItems()).toEqual([]);
    expect(w.startAdd()).toBe(false);
    expect(await w.resolve("0", true)).toBe(false);
  });
});
