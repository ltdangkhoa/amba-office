import { describe, expect, it } from "vitest";
import { markOf, withoutNumbers } from "./copiedList";

/** What was copied: each line's number with the blank behind it, and its text. */
const copy = (...lines: [string, string][]) => {
  const text = lines.map((l) => l.join("")).join("\n");
  return { text, mark: markOf(text, lines.map(([n]) => n)), bare: lines.map((l) => l[1]).join("\n") };
};
const list = copy(["Điều 1. ", "Phạm vi"], ["1.1. ", "Đối tượng"], ["", "dòng thường"], ["• ", "Giao hàng"], ["5.", ""]);

describe("a list copied here and pasted here", () => {
  it("comes back without its numbers, however the clipboard writes lines and letters", () => {
    for (const eol of ["\n", "\r\n", "\r"])
      for (const form of ["NFC", "NFD"] as const) expect(withoutNumbers(list.text.replace(/\n/g, eol).normalize(form), list.mark)).toBe(list.bare.normalize(form));
    // The same when the document itself has the letters taken apart.
    const apart = copy(["Điều 1. ".normalize("NFD"), "Phạm vi".normalize("NFD")], ["b) ", "Đối tượng"]);
    expect(withoutNumbers(apart.text.normalize("NFC"), apart.mark)).toBe(apart.bare.normalize("NFC"));
  });

  it("any other text stays as it stands, a number at its start too", () => {
    for (const other of ["1. Của người khác\n2. Mục hai", `${list.text} `, `${list.text}\n`, list.text.replace("Phạm", "Pham"), list.text.split("\n")[0], list.bare, ""])
      expect(withoutNumbers(other, list.mark)).toBe(other);
  });

  it("nothing is remembered of a text without numbers, and what cannot be read counts as nothing", () => {
    expect(markOf("1. gõ tay\n2. gõ tay", ["", ""])).toBe("");
    for (const mark of [null, "", "{", "null", "[]", "{}", '{"sum":"x"}', '{"sum":1,"numbers":["1"]}']) expect(withoutNumbers(list.text, mark)).toBe(list.text);
  });

  it("the mark has a checksum and lengths, no text", () => {
    expect(Object.keys(JSON.parse(list.mark))).toEqual(["sum", "numbers"]);
    expect(list.mark).toMatch(/^\{"sum":"[0-9a-z]+","numbers":\[[0-9,]+\]\}$/);
  });
});
