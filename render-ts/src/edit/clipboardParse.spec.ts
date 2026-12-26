// Clipboard contents (Excel / Google Sheets HTML, TSV) as a block of cells.
import { describe, expect, it } from "vitest";
import { blockFromClipboard, blockFromHtml, blockFromTsv, cssColor, inputOfText, localeNumber, msoNumberFormat, parseTsv } from "./clipboardParse.js";

// Trimmed from what Excel for Mac puts on the clipboard (synthetic values).
const EXCEL = `<html xmlns:x="urn:schemas-microsoft-com:office:excel"><head><style>
<!--table {mso-displayed-decimal-separator:"\\.";}
td {padding-top:1px; color:black; font-size:12.0pt; font-weight:400; font-style:normal; text-decoration:none; font-family:Calibri, sans-serif; mso-number-format:General; text-align:general; vertical-align:bottom; border:none; white-space:nowrap;}
.xl65 {font-weight:700; background:#FFFF00; mso-pattern:black none;}
.xl66 {mso-number-format:"\\#\\,\\#\\#0\\.00"; text-align:right; border-top:.5pt solid windowtext; border-bottom:1.5pt solid #FF0000;}
.xl67 {color:#1F4E79; font-style:italic; text-decoration:underline; white-space:normal; vertical-align:top; font-family:"Times New Roman", serif; font-size:14.0pt;}
.xl68 {mso-number-format:"Short Date";}
-->
</style></head><body><table>
<tr><td class=xl65 colspan=2>Báo cáo</td><td class=xl67>Ghi chú<br>dòng 2</td></tr>
<tr><td>Doanh thu</td><td class=xl66 x:num="1200.5">1,200.50</td><td class=xl68 x:num="46000">09/12/2025</td></tr>
<tr><td>=SUM(A1)</td><td x:num>3,000</td><td>'0123</td></tr>
</table></body></html>`;

const SHEETS = `<meta charset="utf-8"><google-sheets-html-origin><style type="text/css"><!--td {border: 1px solid #cccccc;}br {mso-data-placement:same-cell;}--></style>
<table xmlns="http://www.w3.org/1999/xhtml" cellspacing="0" cellpadding="0" dir="ltr" border="1" data-sheets-root="1"><colgroup><col width="100"/></colgroup><tbody>
<tr style="height:21px;"><td style="overflow:hidden;padding:2px 3px 2px 3px;vertical-align:bottom;font-weight:bold;background-color:#d9ead3;" data-sheets-value="{&quot;1&quot;:2,&quot;2&quot;:&quot;Tên&quot;}">Tên</td><td style="text-align:right;" data-sheets-value="{&quot;1&quot;:3,&quot;3&quot;:1234.5}" data-sheets-numberformat="{&quot;1&quot;:2,&quot;2&quot;:&quot;#,##0.00&quot;,&quot;3&quot;:1}">1,234.50</td></tr>
<tr><td data-sheets-value="{&quot;1&quot;:2,&quot;2&quot;:&quot;00123&quot;}">00123</td><td data-sheets-value="{&quot;1&quot;:4,&quot;4&quot;:1}">TRUE</td></tr>
</tbody></table>`;

describe("clipboard HTML", () => {
  it("reads Excel's values, classes, number formats and merges", () => {
    const b = blockFromHtml(EXCEL, "en")!;
    expect([b.rows, b.cols, b.styled]).toEqual([3, 3, true]);
    expect(b.merges).toEqual([{ firstRow: 0, firstCol: 0, lastRow: 0, lastCol: 1 }]);
    const [r0, r1, r2] = b.cells;
    expect(r0[0]).toMatchObject({ value: "Báo cáo", style: { bold: true, fill: "FFFF00", font: "Calibri", size: 12 } });
    // The merged area's other cell is cleared with the area's format.
    expect(r0[1]).toMatchObject({ value: "", style: { bold: true } });
    expect(r0[2]?.value).toBe("Ghi chú\ndòng 2");
    expect(r0[2]?.style).toMatchObject({ italic: true, underline: true, font_color: "1F4E79", wrap: true, valign: "top", font: "Times New Roman", size: 14 });
    expect(r1[1]).toMatchObject({ value: "1200.5", style: { num_format: "#,##0.00", align: "right", border: { top: { style: "thin" }, bottom: { style: "medium", color: "FF0000" } } } });
    expect(r1[1]?.style?.border?.left).toBeUndefined();
    expect(r1[2]).toMatchObject({ value: "46000", style: { num_format: "m/d/yyyy" } });
    // Text that would read as a formula stays text; a bare x:num reads the shown number.
    expect(r2[0]?.value).toBe("'=SUM(A1)");
    expect(r2[1]?.value).toBe("3000");
    expect(r2[2]?.value).toBe("''0123");
    expect(r1[0]?.style?.bold).toBeUndefined();
  });

  it("reads Google Sheets' typed values, inline styles and number formats", () => {
    const b = blockFromHtml(SHEETS, "vi")!;
    expect([b.rows, b.cols]).toEqual([2, 2]);
    expect(b.cells[0][0]).toMatchObject({ value: "Tên", style: { bold: true, fill: "D9EAD3", valign: "bottom" } });
    expect(b.cells[0][1]).toMatchObject({ value: "1234.5", style: { num_format: "#,##0.00", align: "right" } });
    expect(b.cells[1][0]?.value).toBe("'00123");
    expect(b.cells[1][1]?.value).toBe("TRUE");
    // Light grey grid borders come along as thin lines, as Sheets pastes them into Excel.
    expect(b.cells[1][1]?.style?.border?.left).toEqual({ style: "thin", color: "CCCCCC" });
  });

  it("keeps the blanks, tabs and line breaks of a cell that says so", () => {
    const table = (style: string) => `<table><tr><td${style}> a\tb  c<br> d </td><td>x</td></tr></table>`;
    expect(blockFromClipboard(table(' style="white-space:pre"'), null, "en", true)!.cells[0][0]!.value).toBe(" a\tb  c\n d ");
    expect(blockFromClipboard(table(' style="white-space:pre-wrap"'), null, "en", true)!.cells[0][0]!.value).toBe("a b c\nd");
  });

  it("falls back to TSV without a table", () => {
    expect(blockFromClipboard("<p>no table</p>", "a\tb", "en")).toMatchObject({ rows: 1, cols: 2, styled: false });
    expect(blockFromClipboard(null, null, "en")).toBeNull();
  });
});

describe("clipboard TSV", () => {
  it("parses Excel's quoting", () => {
    expect(parseTsv('a\t"b\tc"\n"x ""q"" \ny"\t\r\n')).toEqual([
      ["a", "b\tc"],
      ['x "q" \ny', ""],
    ]);
    expect(parseTsv("1\t2\n3\t4\n")).toEqual([
      ["1", "2"],
      ["3", "4"],
    ]);
    expect(parseTsv('"open\tend')).toEqual([['"open', "end"]]);
  });

  it("pads ragged rows and types values in the locale", () => {
    const b = blockFromTsv("1.234,5\t=A1\n09/12/2025", "vi")!;
    expect([b.rows, b.cols]).toEqual([2, 2]);
    expect(b.cells.map((r) => r.map((c) => c?.value))).toEqual([
      ["1.234,5", "'=A1"],
      ["09/12/2025", ""],
    ]);
  });

  it("reads locale numbers", () => {
    expect(localeNumber("1,234,567.25", "en")).toBe("1234567.25");
    expect(localeNumber("(1,200)", "en")).toBe("-1200");
    expect(localeNumber("1.234,5", "vi-VN")).toBe("1234.5");
    expect(localeNumber("12,5", "vi")).toBe("12.5");
    expect(localeNumber("12", "en")).toBeNull();
    expect(localeNumber("1,2,3", "en")).toBeNull();
    // Grouped numbers and percentages reach Rust as they were copied (it reads them by locale).
    expect(inputOfText("12,5%", "vi")).toBe("12,5%");
    expect(inputOfText("454,800", "vi")).toBe("454,800");
    expect(inputOfText("1.000.000", "vi")).toBe("1.000.000");
    expect(inputOfText("0123", "vi")).toBe("'0123");
    expect(inputOfText("0", "vi")).toBe("0");
    expect(inputOfText("0.5", "en")).toBe("0.5");
    expect(inputOfText("abc", "en")).toBe("abc");
  });

  it("maps colours and Excel's named number formats", () => {
    expect(cssColor("rgb(255, 0, 16)")).toBe("FF0010");
    expect(cssColor("#abc")).toBe("AABBCC");
    expect(cssColor("transparent")).toBeNull();
    expect(cssColor("rgba(0,0,0,0)")).toBeNull();
    expect(msoNumberFormat('"Short Date"', "vi")).toBe("dd/mm/yyyy");
    expect(msoNumberFormat("General", "en")).toBeNull();
    expect(msoNumberFormat('"0\\.00%"', "en")).toBe("0.00%");
    expect(msoNumberFormat('"\\@"', "en")).toBe("@");
  });
});

describe("numbers the HTML names", () => {
  it("come as they are, whatever their text reads like", () => {
    const sheets = (n: number) => `<td data-sheets-value='{"1":3,"3":${n}}'>x</td>`;
    const html = `<table><tr><td x:num="12.345">12,345</td><td x:num="-999.125">-999,125</td>${sheets(12.345)}${sheets(0.12345)}<td>12.345</td><td x:num="">abc</td></tr></table>`;
    expect(blockFromHtml(html, "vi")!.cells[0].map((c) => [c?.value, c?.raw])).toEqual([
      ["12.345", 12.345],
      ["-999.125", -999.125],
      ["12.345", 12.345],
      ["0.12345", 0.12345],
      ["12.345", undefined],
      ["abc", undefined],
    ]);
    // Plain text has no number of its own: it is read as typed.
    expect(blockFromTsv("12.345", "vi")!.cells[0]).toEqual([{ value: "12.345" }]);
  });
});
