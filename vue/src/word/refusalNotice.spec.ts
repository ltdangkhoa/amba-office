import { describe, expect, it } from "vitest";
import { refusalNotice, tocRefusalNotice } from "./refusalNotice";

describe("refusalNotice", () => {
  it("names the reason, with the table tip for table refusals", () => {
    expect(refusalNotice("field", false, false)).toEqual({ text: "word_edit_refused_field" });
    expect(refusalNotice("cutsMerge", false, false)).toEqual({ text: "word_edit_refused_cutsMerge", tip: "wtbl_refused_tip" });
    expect(refusalNotice("unsupported", true, false)).toEqual({ text: "word_type_join_refused" });
  });

  it("keeps the save-a-.docx-copy button for a generic refusal on a .doc only", () => {
    expect(refusalNotice("unsupported", false, true)).toEqual({ text: "word_edit_refused_unsupported", tip: "word_legacy_tip", doc: true });
    expect(refusalNotice("unsupported", false, false)).toEqual({ text: "word_edit_refused_unsupported" });
  });

  it("reads an unknown table of contents refusal as unsupported", () => {
    expect(tocRefusalNotice("control")).toBe("word_toc_refused_control");
    expect(tocRefusalNotice("other")).toBe("word_toc_refused_unsupported");
  });
});
