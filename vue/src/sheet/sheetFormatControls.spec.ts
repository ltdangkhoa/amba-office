// The format bar of a sheet: the ids, order, icons, text keys and test ids of its controls. Hosts
// and scenario tests find the controls by them, so a change here is a change for both.
import { afterEach, describe, expect, it } from "vitest";
import { mount } from "@vue/test-utils";
import type { SpreadsheetCellFormat } from "amba-office-render";
import { OfficeFormatBar, type FormatControl, type FormatOption } from "../format-bar";
import { sheetFormatControls } from "./sheetFormatControls";

const style = (name: string, builtin = true) => ({ name, builtin, bold: false, size: 11, fontColor: null, fill: null, underlined: false });
const cell: SpreadsheetCellFormat = {
  fontName: "Arial",
  fontSize: 12,
  bold: true,
  italic: false,
  underline: true,
  strike: false,
  fontColor: "C00000",
  fill: "FFFF00",
  hAlign: "right",
  vAlign: "top",
  wrap: true,
  numFormat: "0.00%",
  numberKind: "percent",
  merged: null,
  cellStyle: "Good",
  styles: [style("Normal"), style("Good"), style("My style", false)],
};
const merged = { firstRow: 0, firstCol: 0, lastRow: 1, lastCol: 1 };
const key = (k: string) => k;

const option = (o: FormatOption) => [o.groupStart ? "--" : "", o.value, o.label, o.icon, o.active && "on"].filter(Boolean).join(" ");
/** One line per control, and one per entry of its menu. */
function lines(cs: FormatControl[]): string {
  return cs
    .flatMap((c) => {
      if (c.kind === "separator") return [`separator ${c.id}${c.secondary ? " secondary" : ""}`];
      const parts: unknown[] = [c.kind, c.id];
      if ("icon" in c) parts.push(c.icon);
      if (c.kind !== "custom") parts.push(c.label);
      if ("text" in c) parts.push(`text=${c.text}`);
      if ("value" in c) parts.push(`value=${c.value}`);
      if ("noneLabel" in c) parts.push(c.noneLabel, c.recentLabel);
      if ("shortcut" in c) parts.push(c.shortcut);
      if (c.kind === "select") parts.push(`width=${c.width}`, c.numeric && "numeric");
      if ("active" in c) parts.push(c.active && "on");
      if ("disabled" in c) parts.push(c.disabled && "off");
      if ("secondary" in c) parts.push(c.secondary && "secondary");
      const head = parts.filter(Boolean).join(" ");
      return c.kind === "menu" ? [head, ...c.options.map((o) => `  ${option(o)}`)] : [head];
    })
    .join("\n");
}

describe("the controls of the sheet's format bar", () => {
  it("keeps every control with its id, order, icon, texts and state", () => {
    expect(lines(sheetFormatControls(cell, key, "⌘", "en"))).toMatchInlineSnapshot(`
      "menu number mdi:numeric fmt_number text=fmt_num_percent
        general fmt_num_general
        code:#,##0 fmt_num_integer
        number fmt_num_number
        code:#,##0 "₫" fmt_num_vnd
        accounting fmt_num_accounting
        accounting2 fmt_num_accounting2
        percent fmt_num_percent on
        date fmt_num_date
        text fmt_num_text
        -- custom fmt_num_more mdi:dots-horizontal
      menu date mdi:calendar-month-outline fmt_date_menu
        code:dd/mm/yyyy 05/03/2026
        code:d/m/yyyy 5/3/2026
        code:dd-mm-yyyy 05-03-2026
        code:yyyy-mm-dd 2026-03-05
        code:dd/mm/yy 05/03/26
        code:d mmm yyyy 5 Mar 2026
        code:dddd, d mmmm yyyy Thursday, 5 March 2026
        code:[$-42A]dddd, d "tháng" m "năm" yyyy Thứ Năm, 5 tháng 3 năm 2026
        code:mm/yyyy 03/2026
        code:hh:mm 09:07
        code:hh:mm:ss 09:07:04
        code:dd/mm/yyyy hh:mm 05/03/2026 09:07
        -- custom fmt_date_custom mdi:pencil-outline
      button thousands mdi:comma fmt_thousands secondary
      button decimalsUp mdi:decimal-increase fmt_dec_up secondary
      button decimalsDown mdi:decimal-decrease fmt_dec_down secondary
      separator sep-number
      select font fmt_font value=Arial width=124
      select size fmt_size value=12 width=48 numeric
      separator sep-font
      toggle bold mdi:format-bold fmt_bold ⌘B on
      toggle italic mdi:format-italic fmt_italic ⌘I
      toggle underline mdi:format-underline fmt_underline ⌘U on
      toggle strike mdi:format-strikethrough-variant fmt_strike secondary
      color fontColor mdi:format-color-text fmt_font_color value=C00000 fmt_color_auto fmt_color_recent
      color fill mdi:format-color-fill fmt_fill value=FFFF00 fmt_color_none fmt_color_recent
      separator sep-align
      menu borders mdi:border-all-variant fmt_borders
        bottom fmt_border_bottom mdi:border-bottom-variant
        top fmt_border_top mdi:border-top-variant
        left fmt_border_left mdi:border-left-variant
        right fmt_border_right mdi:border-right-variant
        -- none fmt_border_none mdi:border-none-variant
        all fmt_border_all mdi:border-all-variant
        outside fmt_border_outside mdi:border-outside
        thickOutside fmt_border_thick mdi:border-style
      toggle merge mdi:table-merge-cells fmt_merge
      separator sep-merge
      menu align mdi:format-align-right fmt_align
        left fmt_align_left mdi:format-align-left
        center fmt_align_center mdi:format-align-center
        right fmt_align_right mdi:format-align-right on
      menu valign mdi:format-vertical-align-top fmt_valign secondary
        top fmt_valign_top mdi:format-vertical-align-top on
        center fmt_valign_center mdi:format-vertical-align-center
        bottom fmt_valign_bottom mdi:format-vertical-align-bottom
      toggle wrap mdi:wrap fmt_wrap on secondary
      separator sep-styles secondary
      menu cellStyle mdi:palette-swatch-outline fmt_cell_styles secondary
        Normal fmt_style_normal
        Good fmt_style_good on
        -- My style My style
      button painter mdi:format-paint fmt_painter secondary
      button clear mdi:format-clear fmt_clear secondary"
    `);
  });

  it("shows the defaults before the first read, without cell styles", () => {
    const all = sheetFormatControls(null, key, "Ctrl+", "en");
    expect(all.map((c) => c.id)).toEqual(sheetFormatControls(cell, key, "⌘", "en").map((c) => c.id));
    expect(lines(all.filter((c) => ["number", "font", "size", "bold", "align", "valign", "merge", "cellStyle"].includes(c.id)))).toMatchInlineSnapshot(`
      "menu number mdi:numeric fmt_number text=fmt_num_general
        general fmt_num_general on
        code:#,##0 fmt_num_integer
        number fmt_num_number
        code:#,##0 "₫" fmt_num_vnd
        accounting fmt_num_accounting
        accounting2 fmt_num_accounting2
        percent fmt_num_percent
        date fmt_num_date
        text fmt_num_text
        -- custom fmt_num_more mdi:dots-horizontal
      select font fmt_font value=Calibri width=124
      select size fmt_size value=11 width=48 numeric
      toggle bold mdi:format-bold fmt_bold Ctrl+B
      toggle merge mdi:table-merge-cells fmt_merge
      menu align mdi:format-align-left fmt_align
        left fmt_align_left mdi:format-align-left
        center fmt_align_center mdi:format-align-center
        right fmt_align_right mdi:format-align-right
      menu valign mdi:format-vertical-align-bottom fmt_valign secondary
        top fmt_valign_top mdi:format-vertical-align-top
        center fmt_valign_center mdi:format-vertical-align-center
        bottom fmt_valign_bottom mdi:format-vertical-align-bottom on
      menu cellStyle mdi:palette-swatch-outline fmt_cell_styles off secondary"
    `);
  });

  it("offers to unmerge a merged cell under the same id", () => {
    expect(lines(sheetFormatControls({ ...cell, merged }, key, "⌘").filter((c) => c.id === "merge"))).toMatchInlineSnapshot(`"toggle merge mdi:table-split-cell fmt_unmerge on"`);
  });
});

describe("the test ids of the sheet's format bar", () => {
  afterEach(() => {
    document.body.innerHTML = "";
  });
  const ids = (root: ParentNode) => Array.from(root.querySelectorAll<HTMLElement>("[data-testid]")).map((e) => e.dataset.testid);

  it("draws the controls, and the entries of each menu, under the same test ids in the same order", async () => {
    const bar = mount(OfficeFormatBar, { props: { controls: sheetFormatControls(cell, key, "⌘", "en"), label: "Format" }, attachTo: document.body });
    expect(ids(bar.element).join(" ")).toMatchInlineSnapshot(`"fb-number fb-date fb-thousands fb-decimalsUp fb-decimalsDown fb-font fb-size fb-bold fb-italic fb-underline fb-strike fb-fontColor fb-fill fb-borders fb-merge fb-align fb-valign fb-wrap fb-cellStyle fb-painter fb-clear"`);
    const menus: string[] = [];
    for (const id of ["number", "date", "fontColor", "fill", "borders", "align", "valign", "cellStyle"]) {
      await bar.get(`[data-testid="fb-${id}"]`).trigger("click");
      const pop = bar.get(`[data-testid="fb-pop-${id}"]`);
      menus.push(`${pop.attributes("data-testid")}: ${ids(pop.element).join(" | ")}`);
      await bar.get(`[data-testid="fb-${id}"]`).trigger("click");
    }
    expect(menus.join("\n")).toMatchInlineSnapshot(`
      "fb-pop-number: fb-number-general | fb-number-code:#,##0 | fb-number-number | fb-number-code:#,##0 "₫" | fb-number-accounting | fb-number-accounting2 | fb-number-percent | fb-number-date | fb-number-text | fb-number-custom
      fb-pop-date: fb-date-code:dd/mm/yyyy | fb-date-code:d/m/yyyy | fb-date-code:dd-mm-yyyy | fb-date-code:yyyy-mm-dd | fb-date-code:dd/mm/yy | fb-date-code:d mmm yyyy | fb-date-code:dddd, d mmmm yyyy | fb-date-code:[$-42A]dddd, d "tháng" m "năm" yyyy | fb-date-code:mm/yyyy | fb-date-code:hh:mm | fb-date-code:hh:mm:ss | fb-date-code:dd/mm/yyyy hh:mm | fb-date-custom
      fb-pop-fontColor: fb-color-none | fb-color-FFFFFF | fb-color-000000 | fb-color-E7E6E6 | fb-color-44546A | fb-color-4472C4 | fb-color-ED7D31 | fb-color-A5A5A5 | fb-color-FFC000 | fb-color-5B9BD5 | fb-color-70AD47 | fb-color-F2F2F2 | fb-color-7F7F7F | fb-color-D0CECE | fb-color-D6DCE4 | fb-color-D9E2F3 | fb-color-FBE5D6 | fb-color-EDEDED | fb-color-FFF2CC | fb-color-DEEBF6 | fb-color-E2EFDA | fb-color-D9D9D9 | fb-color-595959 | fb-color-AEAAAA | fb-color-ADB9CA | fb-color-B4C6E7 | fb-color-F8CBAD | fb-color-DBDBDB | fb-color-FFE699 | fb-color-BDD7EE | fb-color-C6E0B4 | fb-color-BFBFBF | fb-color-404040 | fb-color-757171 | fb-color-8497B0 | fb-color-8EAADB | fb-color-F4B183 | fb-color-C9C9C9 | fb-color-FFD966 | fb-color-9DC3E6 | fb-color-A9D08E | fb-color-C00000 | fb-color-FF0000 | fb-color-FFC000 | fb-color-FFFF00 | fb-color-92D050 | fb-color-00B050 | fb-color-00B0F0 | fb-color-0070C0 | fb-color-002060 | fb-color-7030A0
      fb-pop-fill: fb-color-none | fb-color-FFFFFF | fb-color-000000 | fb-color-E7E6E6 | fb-color-44546A | fb-color-4472C4 | fb-color-ED7D31 | fb-color-A5A5A5 | fb-color-FFC000 | fb-color-5B9BD5 | fb-color-70AD47 | fb-color-F2F2F2 | fb-color-7F7F7F | fb-color-D0CECE | fb-color-D6DCE4 | fb-color-D9E2F3 | fb-color-FBE5D6 | fb-color-EDEDED | fb-color-FFF2CC | fb-color-DEEBF6 | fb-color-E2EFDA | fb-color-D9D9D9 | fb-color-595959 | fb-color-AEAAAA | fb-color-ADB9CA | fb-color-B4C6E7 | fb-color-F8CBAD | fb-color-DBDBDB | fb-color-FFE699 | fb-color-BDD7EE | fb-color-C6E0B4 | fb-color-BFBFBF | fb-color-404040 | fb-color-757171 | fb-color-8497B0 | fb-color-8EAADB | fb-color-F4B183 | fb-color-C9C9C9 | fb-color-FFD966 | fb-color-9DC3E6 | fb-color-A9D08E | fb-color-C00000 | fb-color-FF0000 | fb-color-FFC000 | fb-color-FFFF00 | fb-color-92D050 | fb-color-00B050 | fb-color-00B0F0 | fb-color-0070C0 | fb-color-002060 | fb-color-7030A0
      fb-pop-borders: fb-borders-bottom | fb-borders-top | fb-borders-left | fb-borders-right | fb-borders-none | fb-borders-all | fb-borders-outside | fb-borders-thickOutside
      fb-pop-align: fb-align-left | fb-align-center | fb-align-right
      fb-pop-valign: fb-valign-top | fb-valign-center | fb-valign-bottom
      fb-pop-cellStyle: fb-cellStyle-Normal | fb-cellStyle-Good | fb-cellStyle-My style"
    `);
    bar.unmount();
  });
});
