// Multi-line paste is read into lines and written as one edit (one undo step).
import { describe, expect, it, vi } from "vitest";
import { htmlLines, pasteLines, plainLines, writePaste } from "./typingPaste";
import type { TypingCore } from "./typingSession";
import type { WordHost } from "./port";

const pasteDocxParagraphs = vi.fn(async (..._a: unknown[]) => ({ fileVersion: "v2", revisionId: "r1", paragraphs: 3 }));
/** The host of "f.docx" in project "p". */
const host = { pasteParagraphs: (...a: unknown[]) => pasteDocxParagraphs("p", "f.docx", ...a) } as unknown as WordHost;
vi.mock("./paraOffset", () => ({ caretToOffset: vi.fn() }));

describe("pasteLines", () => {
  it("splits plain text, keeps a leading empty line and tabs, drops the trailing break", () => {
    expect(plainLines("\nDòng một\nDòng\thai\r\n")).toEqual([[], [{ text: "Dòng một" }], [{ text: "Dòng\thai" }]]);
    expect(plainLines("a\u2028b")).toEqual([[{ text: "a" }], [{ text: "b" }]]);
  });

  it("reads HTML paragraphs with bold, italic and underline per run, and nothing else", () => {
    const lines = htmlLines('<meta charset="utf-8"><p>Đoạn <b>một</b></p><p style="color:red">Đoạn <i>web</i> <span style="text-decoration: underline">hai</span></p>');
    const m = (text: string, on: "bold" | "italic" | "underline" | "" = "") => ({ text, bold: on === "bold", italic: on === "italic", underline: on === "underline" });
    expect(lines).toEqual([
      [m("Đoạn "), m("một", "bold")],
      [m("Đoạn "), m("web", "italic"), m(" "), m("hai", "underline")],
    ]);
  });

  it("leaves out what no file can hold, and keeps the lines of other programs apart", () => {
    expect(plainLines("a\ud83d\u0001\u000bb\ufffe\ude00\u{1f600}")).toEqual([[{ text: "a" }], [{ text: "b\u{1f600}" }]]);
    const plain = { bold: false, italic: false, underline: false };
    expect(htmlLines("<p>a\ud83d\uffff b\u{1f600}</p><p>c\u000bd</p>")).toEqual([[{ text: "a b\u{1f600}", ...plain }], [{ text: "c d", ...plain }]]);
  });

  it("uses the plain text when the HTML holds a single line", () => {
    expect(pasteLines("a\nb", "<b>a b</b>")).toEqual([[{ text: "a" }], [{ text: "b" }]]);
    expect(pasteLines("x", "").length).toBe(1);
  });
});

describe("writePaste", () => {
  function core(range: boolean) {
    const push = vi.fn();
    const writeOwner = vi.fn(async (call: (host: WordHost, b: string) => Promise<unknown>, caret: (r: never) => unknown) => {
      await call(host, "v1");
      void caret;
      return { fileVersion: "v2", revisionId: "r1" };
    });
    const c = {
      o: { layout: { value: { fileVersion: "v1" } }, range: () => (range ? [{ page: 0 }, { page: 0 }] : null), caretPosition: () => ({ paragraph: 4, offset: 3 }), textOf: () => null, fragmentsOf: () => [] },
      ed: { check: vi.fn(async () => ({ ok: true, links: [], fields: [] })), notify: vi.fn(), showError: vi.fn(), writeOwner, push },
      layoutText: () => "Hello world",
      versions: () => ["v1"],
      sent: () => ({ known: ["v1"], layout: null, current: true }),
      tried: (call: () => Promise<unknown>) => call(),
    } as unknown as TypingCore;
    return { c, push, writeOwner };
  }

  it("writes the whole paste in one owner write and records one undo step", async () => {
    const { c, push, writeOwner } = core(false);
    await writePaste(c, [[{ text: "A" }], [{ text: "B" }], [{ text: "C" }]]);
    expect(writeOwner).toHaveBeenCalledTimes(1);
    expect(push).toHaveBeenCalledTimes(1);
    expect(push.mock.calls[0][0]).toMatchObject({ kind: "owner", revisionId: "r1" });
    expect(pasteDocxParagraphs).toHaveBeenCalledWith("p", "f.docx", { from: 4, fromText: "Hello world", fromOffset: 3, to: 4, toText: "Hello world", toOffset: 3 }, expect.any(Array), "v1");
  });

  it("refuses with the file's own reason where typing is refused", async () => {
    const { c, writeOwner } = core(false);
    (c.ed.check as ReturnType<typeof vi.fn>).mockResolvedValueOnce({ ok: false, error: { kind: "refused", reason: "note", message: "" } });
    await writePaste(c, [[{ text: "A" }], [{ text: "B" }]]);
    expect(c.ed.showError).toHaveBeenCalled();
    expect(writeOwner).not.toHaveBeenCalled();
  });

  it("refuses a caret inside a field", async () => {
    const { c, writeOwner } = core(false);
    (c.ed.check as ReturnType<typeof vi.fn>).mockResolvedValueOnce({ ok: true, links: [], fields: [[1, 8]] });
    await writePaste(c, [[{ text: "A" }], [{ text: "B" }]]);
    expect(c.ed.notify).toHaveBeenCalledWith("word_edit_refused_field", true);
    expect(writeOwner).not.toHaveBeenCalled();
  });

  it.each([
    ["pages by someone else came during the check: kept, not written at a place of the pages before", "v2", 0],
    ["another layout of the same file came during the check: written", "v1", 1],
  ])("%s", async (_name, fileVersion, writes) => {
    const { c, writeOwner } = core(false);
    const [was, now] = [{ fileVersion: "v1", fragments: [] }, { fileVersion, fragments: [] }];
    c.o.layout.value = was as never;
    const hold = vi.fn();
    Object.assign(c, { hold });
    Object.assign(c.ed, { onlyOwn: () => false, aims: { current: () => true, who: () => null } });
    (c.ed.check as ReturnType<typeof vi.fn>).mockImplementationOnce(async () => {
      c.o.layout.value = now as never;
      return { ok: true, links: [], fields: [] };
    });
    await writePaste(c, [[{ text: "A" }], [{ text: "B" }]]);
    expect(writeOwner).toHaveBeenCalledTimes(writes);
    expect(hold.mock.calls.map(([s, w]) => [s.text, w.reason])).toEqual(writes ? [] : [["HelA\nBlo world", "conflict"]]);
  });
});
