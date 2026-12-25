import { describe, expect, it } from "vitest";
import { drawnFormat, enterFormat, spanOf } from "./typedFormat";
import { NEXT_PARAGRAPH } from "./typedRows";
import type { JoinMark, Session, SplitMark } from "./typingSession";

const change = { bold: true };
const session = (x: Partial<Session>) => ({ text: "", ...x }) as Session;
const split = (x: Partial<SplitMark>) => ({ head: "", part: "", failed: false, links: [], breaks: [], from: session({}), ...x }) as SplitMark;
/** "một" typed under ⌘B behind "Mục ", and Enter at `at` of `text`. */
const made = (at: number, text = "Mục một") => split({ part: Array.from(text).slice(0, at).join(""), format: enterFormat({ at: 4, len: 3, change }, text, at) });

describe("the format an Enter took along", () => {
  it("is for the letters typed under it and what is typed behind the Enter", () => {
    const s = session({ made: made(7) });
    expect(drawnFormat(s, ["Mục một", ""])).toEqual({ text: 0, at: 4, end: 7, change });
    expect(drawnFormat(s, ["Mục một", "hai"])).toEqual({ text: 0, at: 4, end: 10, change });
  });

  it("goes on behind an Enter inside the letters, up to the last of them", () => {
    expect(drawnFormat(session({ made: made(5, "Mục một cũ") }), ["Mục m", "haiột cũ"])).toEqual({ text: 0, at: 4, end: 10, change });
  });

  it("ends at an Enter before text that is there: what is typed there is like that text", () => {
    expect(drawnFormat(session({ made: made(7, "Mục một cũ") }), ["Mục một", "hai cũ"])).toEqual({ text: 0, at: 4, end: 7, change });
  });

  it("is found through a second Enter, and behind a paragraph made before", () => {
    const before = split({ part: "Đầu" });
    const first = { ...made(7), head: "Đầu\n", prev: before };
    const second = split({ head: "Đầu\nMục một\n", part: "hai", prev: first, from: session({ made: first }) });
    expect(drawnFormat(session({ made: second }), ["Đầu", "Mục một", "hai", "ba"])).toEqual({ text: 1, at: 4, end: 12, change });
  });

  it("stays when Backspace takes the Enter back", () => {
    const from = session({ made: made(7) });
    const joined = { from, unsplit: true } as unknown as JoinMark;
    expect(drawnFormat(session({ joined }), ["Mục mộthai"])).toEqual({ text: 0, at: 4, end: 10, change });
    expect(drawnFormat(session({ joined }), ["Mục m"])).toBeNull();
  });

  it("is none once the file has the two, or refused the split", () => {
    expect(drawnFormat(session({ made: { ...made(7), done: true } }), ["Mục một", ""])).toBeNull();
    expect(drawnFormat(session({ made: { ...made(7), failed: true } }), ["Mục một", ""])).toBeNull();
    expect(drawnFormat(session({}), ["Mục một"])).toBeNull();
  });

  it("counts the marks between the paragraphs in the text drawn", () => {
    const text = ["Đầu", "Mục một", "", "ba"].join(NEXT_PARAGRAPH);
    const letters = (end: number) => {
      const w = spanOf({ text: 1, at: 4, end, change }, text)!;
      return Array.from(text).slice(w.from, w.to).join("").replaceAll(NEXT_PARAGRAPH, "/");
    };
    expect([letters(7), letters(8), letters(9)]).toEqual(["một", "một//b", "một//ba"]);
    expect(spanOf(null, text)).toBeNull();
  });
});
