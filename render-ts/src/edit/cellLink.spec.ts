// Cell hyperlinks: what the Link box holds, read as a web address or a place in the file, and a
// stored place read back into the sheet and cell to jump to.
import { describe, expect, it } from "vitest";
import { inputFromLink, linkFromInput, parseLocation } from "./cellLink.js";

describe("linkFromInput", () => {
  it("keeps web and mail addresses as typed", () => {
    expect(linkFromInput(" https://example.com/x?a=1 ", "S")).toEqual({ url: "https://example.com/x?a=1" });
    expect(linkFromInput("mailto:a@b.example", "S")).toEqual({ url: "mailto:a@b.example" });
  });

  it("puts https:// before a bare host name", () => {
    expect(linkFromInput("example.com/docs", "S")).toEqual({ url: "https://example.com/docs" });
  });

  it("reads Sheet!A1 as a place and a bare cell on the current sheet", () => {
    expect(linkFromInput("Sheet2!A1", "S")).toEqual({ location: "Sheet2!A1" });
    expect(linkFromInput("'Báo cáo'!B3:C9", "S")).toEqual({ location: "'Báo cáo'!B3:C9" });
    expect(linkFromInput("b7", "My sheet")).toEqual({ location: "'My sheet'!B7" });
    expect(linkFromInput("b7", "BCTC")).toEqual({ location: "BCTC!B7" });
  });

  it("refuses text that is no link", () => {
    for (const bad of ["", "   ", "hello world", "file:///etc/passwd", "javascript:alert(1)"]) expect(linkFromInput(bad, "S"), bad).toBeNull();
  });
});

describe("parseLocation", () => {
  it("returns the sheet and the 0-based first cell", () => {
    expect(parseLocation("Sheet2!A1")).toEqual({ sheet: "Sheet2", row: 0, col: 0 });
    expect(parseLocation("'It''s'!$AA$10:B12")).toEqual({ sheet: "It's", row: 9, col: 26 });
    expect(parseLocation("C4")).toEqual({ sheet: null, row: 3, col: 2 });
    expect(parseLocation("not a place")).toBeNull();
  });
});

describe("inputFromLink", () => {
  it("shows the address or the place", () => {
    expect(inputFromLink({ url: "https://a.example", location: null })).toBe("https://a.example");
    expect(inputFromLink({ url: null, location: "S!A1" })).toBe("S!A1");
  });
});
