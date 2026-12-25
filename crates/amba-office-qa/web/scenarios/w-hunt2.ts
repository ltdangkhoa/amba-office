/**
 * Tasks that `w-hunt` did not touch, on synthetic documents, one recorded row per
 * action (`wordHunt.ts`): headers and footers, footnotes and endnotes, an inline
 * picture, tracked changes, table structure (merge, split, Tab, shading, borders, a table across
 * a page), find, page setup and the table of contents, typing speed on a 30-page document, and
 * copying a table between Word and a sheet. Run with `--verify-layout`. Failing rows are bugs to
 * triage; the ones that reproduce are kept as single steps in `w-hunt2-bugs`.
 */
import { byTestId, click, frames, sleep, testId, typeInto, waitFor } from "../dom";
import { menuItem } from "../cellMenu";
import { openFromTree, projectWith, zipPart } from "../files";
import { clickCell, displayed, dragCells, grid, gridKey, pickControl, pressControl, version, type SheetFile } from "../grid";
import type { Harness } from "../harness";
import { inputToPaint, median, p95 } from "../officePerf";
import { clickText, documentXml, notice, paraIndex, paraText, placePoint, typeText, wordKey, wordReady, wordView } from "../word";
import { all, dblclickPage, has, Journey, lacks, partHas, pasteClip, recordClipboard, reveal, seq, settled, type Expect, type Row } from "../wordHunt";
import type { Scenario } from "../scenario";

export const FILES: Array<[string, string]> = [
  ["hunt-hf-docx", "desk/Dau chan trang.docx"],
  ["hunt-long-docx", "desk/Chu thich.docx"],
  ["hunt-pic-docx", "desk/Anh.docx"],
  ["review-docx", "desk/Sua doi.docx"],
  ["hunt-table-docx", "desk/Bang.docx"],
  ["toc-docx", "desk/Muc luc.docx"],
  ["hunt-30-docx", "desk/Ba muoi trang.docx"],
  ["hunt-table-docx", "desk/Bang sang Excel.docx"],
  ["grid-xlsx", "desk/Bang tinh.xlsx"],
];

const key = (k: string, m: { meta?: boolean; shift?: boolean; alt?: boolean } = {}) => wordKey(k, m);
const len = (t: string) => Array.from(t.normalize("NFC")).length;
export const at = async (start: string, off: number, shift = false) => {
  const i = paraIndex(start);
  await reveal(i);
  await clickText(i, off, shift);
};
export const endOf = async (start: string, shift = false) => {
  const i = paraIndex(start);
  await reveal(i);
  await clickText(i, len(paraText(i)), shift);
};
/** Paragraph XML elements of the body whose text starts with `start`. */
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
export function pEl(xml: string, start: string): Element | null {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  return Array.from(doc.getElementsByTagNameNS(W, "p")).find((p) => (Array.from(p.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("").normalize("NFC")).startsWith(start.normalize("NFC"))) ?? null;
}
const count = (xml: string, re: RegExp) => (xml.match(re) ?? []).length;
/** The table holding a cell paragraph starting `start`, as rows of cell texts. */
export function tableOf(xml: string, start: string): string[][] {
  const p = pEl(xml, start);
  let t: Element | null = p;
  while (t && t.localName !== "tbl") t = t.parentElement;
  if (!t) return [];
  return Array.from(t.children)
    .filter((c) => c.localName === "tr")
    .map((tr) => Array.from(tr.children).filter((c) => c.localName === "tc").map((tc) => Array.from(tc.getElementsByTagNameNS(W, "p")).map((q) => Array.from(q.getElementsByTagNameNS(W, "t")).map((x) => x.textContent ?? "").join("")).join("¶").normalize("NFC")));
}
const rowsOf = (g: string[][]) => g.map((r) => r.join("|")).join(" / ");
export const tableIs =
  (start: string, want: string): Expect =>
  (_, xml) => {
    const got = rowsOf(tableOf(xml, start));
    return got === want ? null : `table ${JSON.stringify(got).slice(0, 400)} (Word ${JSON.stringify(want)})`;
  };
export const xmlCount =
  (re: RegExp, n: number, what: string): Expect =>
  (_, xml) => {
    const c = count(xml, re);
    return c === n ? null : `${what}: ${c} (Word ${n})`;
  };

// ─── 1. Headers and footers ───

async function headers(j: Journey, abs: () => string) {
  const inHf = () => wordView().stories.hfMode.value;
  await j.act("wh2-hf1", "Double-click the header band, type at the end of the header line", async () => {
    await dblclickPage(0, 200, 42);
    await waitFor(inHf, "header/footer mode", 8000);
    await endOf("Công ty Cổ phần Mẫu");
    await typeText(" Hà Nội");
  }, { okNotice: HF_MODE, extra: partHas(abs, "word/header1.xml", "Công ty Cổ phần Mẫu Hà Nội") });
  const pageFields = async () => {
    const x = (await zipPart(abs(), "word/header1.xml")) ?? "";
    return [/w:instr=" PAGE "/.test(x), /w:instr=" NUMPAGES "/.test(x)];
  };
  await j.act("wh2-hf2", "Bar ▸ Chèn số trang ▸ Trang X / Y at the end of the header line (header mode)", async () => {
    const ids = Array.from(document.querySelectorAll<HTMLElement>("[data-testid^='fb-']")).map((e) => `${e.dataset.testid} ${e.getAttribute("aria-label") ?? ""} ${e.title}`);
    if (!ids.some((x) => /page.?num|số trang/i.test(x))) throw new Error(`no page-number control in the bar (${ids.length} controls)`);
    await pickControl("pageNumber", "pageOfTotal");
  }, { waits: "pages", extra: async () => ((await pageFields()).every(Boolean) ? partHas(abs, "word/header1.xml", "Hà NộiTrang 1 / 1")() : "no PAGE and NUMPAGES fields in the header") });
  await j.act("wh2-hf2z", "⌘Z takes the page number back", () => key("z", { meta: true }), { noCaret: true, extra: async () => ((await pageFields()).some(Boolean) ? "the page number is still in the header" : null) });
  await j.act("wh2-hf3", "Different first page on, from the bar in header mode", () => pressControl("titlePage"), { waits: "command", okNotice: /^Trang 1 của phần này/, expect: (_, x) => (/<w:titlePg/.test(x) ? null : "no w:titlePg") });
  await j.act("wh2-hf4", "⌘Z takes the different first page back", () => key("z", { meta: true }), { noCaret: true, expect: (_, x) => (/<w:titlePg(?! w:val="(0|false)")/.test(x) ? "w:titlePg still on" : null) });
  await j.act("wh2-hf5", "Type in the footer table cell BM-07", async () => {
    await endOf("BM-07");
    await typeText("A");
  }, { extra: partHas(abs, "word/footer1.xml", "BM-07A") });
  await j.act("wh2-hf6", "Tab in the footer table moves to the next cell (Ngày), type", async () => {
    await key("Tab");
    await typeText("X");
  }, { extra: async () => {
      const x = (await zipPart(abs(), "word/footer1.xml")) ?? "";
      return /<w:tab\/>/.test(x) ? "a tab character was typed into the footer cell" : partHas(abs, "word/footer1.xml", "X")();
    } });
  await j.act("wh2-hf7", "Footer table: Insert row below from the bar", async () => {
    await endOf("20/11");
    await pickControl("table", "rowBelow");
  }, { noCaret: true, extra: async () => (count((await zipPart(abs(), "word/footer1.xml")) ?? "", /<w:tr[ >]/g) === 3 ? null : "footer table rows not 3") });
  await j.act("wh2-hf8", "Esc leaves the header/footer, type in the body", async () => {
    await key("Escape");
    await waitFor(() => !inHf(), "body mode", 5000).catch(() => null);
    if (inHf()) await clickText(paraIndex("Thân 003"), 3);
    await endOf("Thân 003");
    await typeText(" thêm");
  }, { expect: has(`${paraText(paraIndex("Thân 003"))} thêm`), extra: partHas(abs, "word/header1.xml", "Công ty Cổ phần Mẫu Hà Nội") });
  await j.act("wh2-hf9", "Body Enter + type after leaving the footer", async () => {
    await key("Enter");
    await typeText("Dòng mới");
  }, { expect: has("Dòng mới"), extra: async () => ((await partHas(abs, "word/footer1.xml", "Dòng mới")()) === null ? "typed into the footer" : null) });
}

// ─── 2. Footnotes and endnotes ───

const refPos = (i: number, before: string) => Array.from(paraText(i)).findIndex((_, k, a) => a.slice(0, k).join("") !== Array.from(before).slice(0, k).join("")) - 1;

async function notes(j: Journey, abs: () => string) {
  const d2 = "Đoạn 002 ";
  let before = "";
  await at(d2, len(d2));
  await j.act("wh2-n1", "⌥⌘F inserts a footnote at the caret, type the note", async () => {
    before = paraText(paraIndex(d2));
    await key("f", { meta: true, alt: true });
    await sleep(300);
    await typeText("Ghi chú một");
  }, { extra: partHas(abs, "word/footnotes.xml", "Ghi chú một"), expect: xmlCount(/<w:footnoteReference /g, 1, "footnote references") });
  await j.act("wh2-n2", "Click back in the body after the reference, type", async () => {
    await clickText(paraIndex(d2), len(d2) + 1);
    await typeText("Z");
  }, { expect: (ps) => (ps.some((p) => p.startsWith("Đoạn 002 Z")) ? null : `body: ${JSON.stringify(ps[1])}`), extra: partHas(abs, "word/footnotes.xml", "Ghi chú mộtZ", true) });
  await endOf("Đoạn 003");
  await j.act("wh2-n3", "⌥⌘D inserts an endnote, type it", async () => {
    await key("d", { meta: true, alt: true });
    await sleep(300);
    await typeText("Ghi chú cuối");
  }, { extra: partHas(abs, "word/endnotes.xml", "Ghi chú cuối") });
  // A long note at the last paragraph of page 1: the note does not fit and continues on page 2.
  await reveal(0);
  {
    const body = wordView().el.querySelector<HTMLElement>('[data-testid="word-pages-body"]');
    if (body) body.scrollTop = 0;
    await waitFor(() => wordView().fragmentsOf(0).length, "page 1 painted", 10_000);
  }
  const last = Math.max(...wordView().fragmentsOf(0).filter((f) => f.paragraph < (wordView().layout.value?.storyBase ?? 1e9)).map((f) => f.paragraph));
  await clickText(last, 5);
  const long = "Chú thích dài " + "nội dung chú thích kéo sang trang sau, ".repeat(14);
  await j.act("wh2-n4", "Right-click Insert footnote on page 1's last paragraph, type a long note (crosses a page)", async (mark) => {
    const p = await placePoint(last, 5);
    const page = wordView().el.querySelector<HTMLElement>(`.wpv-page[data-page="${p.page}"]`)!;
    page.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
    click(await menuItem("insert-footnote"));
    await frames(2);
    await sleep(300);
    // The note's own pages first: else they are taken for those of the text, and nothing is judged before them.
    await settled();
    mark();
    await typeText(long);
  }, { waits: "edge", extra: partHas(abs, "word/footnotes.xml", long.trim()) });
  await settled();
  const i2 = paraIndex(d2);
  await reveal(i2);
  const ref = refPos(i2, before);
  await clickText(i2, ref + 1);
  await j.act("wh2-n5", "Backspace right after the footnote reference deletes it and its note", () => key("Backspace"), {
    expect: xmlCount(/<w:footnoteReference /g, 1, "footnote references"),
    extra: partHas(abs, "word/footnotes.xml", "Ghi chú một", true),
  });
  await j.act("wh2-n6", "⌘Z brings the reference and the note back", () => key("z", { meta: true }), { waits: "undo", expect: xmlCount(/<w:footnoteReference /g, 2, "footnote references"), extra: partHas(abs, "word/footnotes.xml", "Ghi chú một") });
}

// ─── 3. An inline picture ───

const PIC = "Trước ảnh ";
const drawings = (xml: string, start: string) => pEl(xml, start)?.getElementsByTagNameNS(W, "drawing").length ?? 0;
const picOrder =
  (start: string, order: string): Expect =>
  (_, xml) => {
    const p = pEl(xml, start);
    if (!p) return `no paragraph starting ${JSON.stringify(start)}`;
    const got = Array.from(p.getElementsByTagNameNS(W, "*"))
      .map((e) => (e.localName === "t" ? (e.textContent ?? "") : e.localName === "drawing" ? "🖼" : ""))
      .join("")
      .normalize("NFC");
    return got === order ? null : `paragraph ${JSON.stringify(got)} (Word ${JSON.stringify(order)})`;
  };

async function picture(j: Journey) {
  const i = paraIndex(PIC);
  const pic = len(PIC);
  NOTES.push(`picture paragraph text ${JSON.stringify(paraText(i))}`);
  await clickText(i, 0);
  await j.act("wh2-p0", "Type at the start of the paragraph that holds a picture", () => typeText("Ở đây: "), { expect: picOrder("Ở đây: ", "Ở đây: Trước ảnh 🖼 sau ảnh.") });
  // The typed words go back as one burst, so the offsets below are the original paragraph's.
  await key("z", { meta: true });
  await clickText(i, pic);
  await j.act("wh2-p1", "Type right before the picture", () => typeText("["), { expect: picOrder(PIC, "Trước ảnh [🖼 sau ảnh.") });
  await clickText(i, pic + 2);
  await j.act("wh2-p2", "Type right after the picture", () => typeText("]"), { expect: picOrder(PIC, "Trước ảnh [🖼] sau ảnh.") });
  await clickText(i, pic + 2);
  await j.act("wh2-p3", "Enter right after the picture", () => key("Enter"), { waits: "enter", expect: all(picOrder(PIC, "Trước ảnh [🖼"), has("] sau ảnh.")) });
  await j.act("wh2-p4", "Backspace at the new line's start joins it back", () => key("Backspace"), { expect: picOrder(PIC, "Trước ảnh [🖼] sau ảnh.") });
  await j.act("wh2-p5", "Backspace right after the picture deletes it", () => key("Backspace"), { expect: (ps, x) => (drawings(x, PIC) === 0 && ps.includes("Trước ảnh [] sau ảnh.") ? null : `drawings ${drawings(x, PIC)}, ${JSON.stringify(ps[1])}`) });
  await j.act("wh2-p6", "⌘Z brings the picture back", () => key("z", { meta: true }), { waits: "undo", expect: picOrder(PIC, "Trước ảnh [🖼] sau ảnh.") });
}

// ─── 4. Review: an agent's tracked changes ───

const INS = "Câu có phần chèn của An ở giữa.";
const DEL_P = "Câu có ";
const revs = (x: string) => count(x, /<w:(ins|del|rPrChange) /g);

async function review(j: Journey) {
  await at(INS, 12);
  await j.act("wh2-r1", "Type inside An's insertion", () => typeText("mới "), { expect: all(has("Câu có phần mới chèn của An ở giữa."), (_, x) => (pEl(x, "Câu có phần mới")?.getElementsByTagNameNS(W, "ins").length ? null : "the insertion mark is gone")) });
  const di = (() => {
    const l = wordView().layout.value!;
    void l;
    for (let k = 0; k < 20; k++) {
      try {
        const t = paraText(k);
        if (t.includes("đã bỏ")) return k;
      } catch {
        /* next */
      }
    }
    return paraIndex(DEL_P);
  })();
  const off = Array.from(paraText(di)).join("").indexOf("đã bỏ");
  await clickText(di, Array.from(paraText(di).slice(0, off)).length);
  await j.act("wh2-r2", "Type right after Bình's deletion", () => typeText("vẫn "), { expect: all(has("Câu có vẫn đã bỏ."), (_, x) => (count(x, /<w:delText/g) ? null : "the deletion is gone")) });
  await j.act("wh2-r3", "Open the review pane, accept the first change", async () => {
    if (!byTestId("word-review-pane")) click(byTestId("word-review-toggle")!);
    await testId("word-review-pane", document, 5000);
    click(await testId("word-review-item-accept", document, 5000));
  }, { okNotice: REVIEWED, noCaret: true, expect: (_, x) => (revs(x) === 3 ? null : `${revs(x)} revisions left (Word 3)`) });
  await j.act("wh2-r4", "Reject Bình's deletion (now first)", async () => {
    const items = Array.from(document.querySelectorAll<HTMLElement>('[data-testid="word-review-item"]'));
    const del = items.find((e) => /xo[aá]/i.test(e.textContent ?? "")) ?? items[0];
    click(del.querySelector<HTMLElement>('[data-testid="word-review-item-reject"]')!);
  }, { okNotice: REVIEWED, noCaret: true, expect: has("Câu có phần xoá của Bình vẫn đã bỏ.") });
  await j.act("wh2-r5", "⌘Z after a reject restores the deletion", () => key("z", { meta: true }), { noCaret: true, expect: (_, x) => (count(x, /<w:delText/g) ? null : "no deletion back") });
  let n = 0;
  await j.act("wh2-r6", "Accept all", async () => {
    n = revs(await documentXml(j.abs));
    click(byTestId("word-review-accept-all")!);
  }, { okNotice: REVIEWED, noCaret: true, expect: (_, x) => (revs(x) === 0 ? null : `${revs(x)} revisions left`) });
  await j.act("wh2-r7", "⌘Z after Accept all brings every change back", () => key("z", { meta: true }), { noCaret: true, expect: (_, x) => (revs(x) === n ? null : `${revs(x)} revisions (Word ${n})`) });
  await j.act("wh2-r8", "Markup: Final hides deleted text on the page", async () => {
    click(byTestId("word-review-markup")!);
    click(await testId("word-review-markup-final", document, 3000));
    await sleep(500);
    const pageText = wordView().textOf(0)?.lines.map((l) => l.text).join("\n") ?? "";
    if (/phần xoá/.test(pageText.normalize("NFC"))) throw new Error("deleted text still drawn in Final");
  }, { noCaret: true });
  await j.act("wh2-r9", "Type in Final view, back to All markup", async () => {
    await at("Đoạn thường ở cuối", 0);
    await typeText("Đây: ");
    click(byTestId("word-review-markup")!);
    click(await testId("word-review-markup-all", document, 3000));
  }, { expect: has("Đây: Đoạn thường ở cuối.") });
}

// ─── 5. Tables ───

async function tables(j: Journey) {
  await endOf("Bút bi");
  await j.act("wh2-t1", "Tab in a cell moves to the next cell and selects it; type replaces", async () => {
    await key("Tab");
    await typeText("12");
  }, { expect: tableIs("Mục", "Mục|Mô tả|SL|Giá / A1|Bút bi|12|5.000 / A2|Giấy in|5|60.000 / A3|Kẹp giấy|20|2.000") });
  await endOf("2.000");
  await j.act("wh2-t2", "Tab in the last cell adds a row; type in it", async () => {
    await key("Tab");
    await typeText("A4");
  }, { expect: tableIs("Mục", "Mục|Mô tả|SL|Giá / A1|Bút bi|12|5.000 / A2|Giấy in|5|60.000 / A3|Kẹp giấy|20|2.000 / A4|||") });
  await at("A1", 0);
  await j.act("wh2-t3", "Select A1..Bút bi, Merge cells", async () => {
    await endOf("Bút bi", true);
    await pickControl("table", "merge");
  }, { noCaret: true, expect: (_, x) => (rowsOf(tableOf(x, "Mục")).includes("A1¶Bút bi|12|5.000") ? null : `rows ${rowsOf(tableOf(x, "Mục")).slice(0, 200)}`) });
  await j.act("wh2-t4", "Split the merged cell", () => pickControl("table", "split"), { noCaret: true, expect: (_, x) => (tableOf(x, "Mục")[1]?.length === 4 ? null : `row 2: ${JSON.stringify(tableOf(x, "Mục")[1])}`) });
  await at("A2", 0);
  await j.act("wh2-t5", "Merge A2 with A3 (down)", async () => {
    await at("A3", 2, true);
    await pickControl("table", "merge");
  }, { noCaret: true, expect: xmlCount(/<w:vMerge/g, 2, "vMerge marks") });
  await at("Giấy in", 0);
  await j.act("wh2-t6", "Delete the column next to the merge", () => pickControl("table", "colDelete"), { noCaret: true, expect: all(lacks("Giấy in", "Mô tả"), xmlCount(/<w:vMerge/g, 2, "vMerge marks")) });
  await at("Mục", 0);
  await j.act("wh2-t7", "Delete the header row above the cells (next to the merge)", () => pickControl("table", "rowDelete"), { noCaret: true, expect: all(lacks("Mục"), xmlCount(/<w:vMerge/g, 2, "vMerge marks")) });
  await at("A1", 0);
  await j.act("wh2-t8", "Shade a cell", () => pickControl("tableShade", "FFC000", true), { noCaret: true, expect: (_, x) => (/w:fill="FFC000"/i.test(x) ? null : "no FFC000 shading") });
  // Like Word's "No Border", the command acts on the selection: select the whole table (A1 to the last cell of row A4).
  await j.act("wh2-t9", "Select the whole table, Borders: none", async () => {
    await at("A1", 0);
    const last = paraIndex("A4") + 2;
    await reveal(last);
    await clickText(last, 0, true);
    await pickControl("table", "border:none");
  }, { noCaret: true, expect: (_, x) => {
    const reg = x.slice(x.indexOf("<w:tbl>"), x.indexOf("Giữa hai bảng"));
    const tbl = /<w:tblBorders>(?:(?!<\/w:tblBorders>)[\s\S])*w:val="single"/.test(reg);
    const cells = count(reg, /<w:tc>/g);
    const off = count(reg, /<w:tcBorders>(?:(?!<\/w:tcBorders>)[\s\S])*w:val="(nil|none)"/g);
    return !tbl || off >= cells ? null : `table A: tblBorders single, ${off}/${cells} cells override to none`;
  } });
  await j.act("wh2-t10", "⌘Z takes the borders back", () => key("z", { meta: true }), { noCaret: true, expect: (_, x) => (/w:val="single"/.test(x.slice(0, x.indexOf("Giữa hai bảng"))) ? null : "borders not back") });
  // Table B crosses a page: type in a cell on each side, Enter in a cell on the second page.
  const r40 = paraIndex("Hàng 40");
  await reveal(r40);
  const p1 = (await placePoint(paraIndex("Hàng 01"), 0)).page;
  const p40 = (await placePoint(r40, 0)).page;
  NOTES.push(`table B: Hàng 01 on page ${p1 + 1}, Hàng 40 on page ${p40 + 1}`);
  await endOf("Giá trị 38");
  await j.act("wh2-t11", "Type in a cell of the table's part on the next page", () => typeText(" mới"), { expect: has("Giá trị 38 mới") });
  await j.act("wh2-t12", "Enter in that cell, type", async () => {
    await key("Enter");
    await typeText("dòng hai");
  }, { expect: seq("Giá trị 38 mới", "dòng hai") });
  await endOf("Giá trị 40");
  await j.act("wh2-t13", "Tab in the last cell of the long table adds a row", async () => {
    await key("Tab");
    await typeText("Hàng 41");
  }, { expect: has("Hàng 41") });
}

// ─── 6. Find, page setup, headings and the table of contents ───

async function findToc(j: Journey) {
  await at("Giới thiệu: đoạn 1", 0);
  await j.act("wh2-f1", "⌘F, find “đoạn”: the count shows", async () => {
    await key("f", { meta: true });
    const input = (await testId("word-pages-find-input", document, 3000)) as HTMLInputElement;
    typeInto(input, "đoạn");
    await sleep(400);
    const c = byTestId("word-pages-find-count")?.textContent ?? "";
    if (!/9/.test(c)) throw new Error(`count "${c}" (9 matches)`);
  }, { noCaret: true });
  await j.act("wh2-f2", "Replace “đoạn” with “phần” throughout", async () => {
    await key("h", { meta: true, shift: true });
    const r = (await testId("word-pages-replace-input", document, 3000).catch(() => null)) as HTMLInputElement | null;
    if (!r) throw new Error("the find bar has no Replace");
    typeInto(r, "phần");
    await sleep(200);
    click(byTestId("word-pages-replace-all")!);
    await waitFor(() => /\d/.test(notice()), "the replace notice", 8000);
    await settled();
  }, { noCaret: true, okNotice: /^(Đã thay \d+ chỗ|Replaced \d+)$/, expect: lacks("đoạn 1 của") });
  click(byTestId("word-pages-find-close") ?? document.body);
  await j.act("wh2-f2u", "⌘Z puts every “đoạn” back in one step", () => key("z", { meta: true }), {
    noCaret: true,
    expect: (ps) => (ps.some((p) => p.includes("đoạn 1 của")) && !ps.some((p) => /phần \d/.test(p)) ? null : "the replace was not undone in one step"),
  });
  await j.act("wh2-f3", "Page setup: Công văn preset", async () => {
    await pressControl("pageSetup");
    await testId("word-page-setup", document, 5000);
    const sel = byTestId("word-page-preset") as HTMLSelectElement;
    sel.value = "congVan";
    sel.dispatchEvent(new Event("change", { bubbles: true }));
    await frames(3);
    click(byTestId("word-page-apply")!);
  }, { noCaret: true, expect: (_, x) => (/<w:pgMar [^>]*w:left="1701"[^>]*>/.test(x) && /<w:pgMar [^>]*w:right="85[01]"/.test(x) ? null : `pgMar ${/<w:pgMar [^>]*>/.exec(x)?.[0]}`) });
  await endOf("Phạm vi: đoạn 3");
  await j.act("wh2-f4", "Enter, type a new heading, style Heading 1", async () => {
    await key("Enter");
    await typeText("Kết luận");
    await pickControl("style", "Heading1");
  }, { noCaret: true, expect: (_, x) => (pEl(x, "Kết luận")?.getElementsByTagNameNS(W, "pStyle")[0]?.getAttribute("w:val") === "Heading1" ? null : "Kết luận is not Heading 1") });
  await j.act("wh2-f5", "Update the table of contents", () => pressControl("updateToc"), {
    noCaret: true,
    expect: (ps) => {
      const toc = ps.filter((p) => /\t\d+$/.test(p));
      if (!toc.some((p) => p.startsWith("Kết luận\t"))) return `TOC ${JSON.stringify(toc)} lacks Kết luận`;
      if (toc.some((p) => p.endsWith("\t99"))) return `stale page numbers ${JSON.stringify(toc)}`;
      return null;
    },
  });
  await j.act("wh2-f6", "⌘Z takes the TOC update back", () => key("z", { meta: true }), { noCaret: true, expect: (ps) => (ps.some((p) => p.startsWith("Kết luận\t")) ? "TOC still lists Kết luận" : null) });
}

// ─── 7. Typing speed ───

const TYPED = "Kiểm tra tốc độ gõ phím trên tài liệu ba mươi trang, từng ký tự một. ".repeat(4).slice(0, 200);

export async function typingSpeed(h: Harness, pageNo: number, enters = 0): Promise<{ p50: number; p95: number; max: number }> {
  const v = wordView();
  const body = v.el.querySelector<HTMLElement>('[data-testid="word-pages-body"]')!;
  body.scrollTop = v.tops.value[pageNo] ?? 0;
  await waitFor(() => v.fragmentsOf(pageNo).length, `page ${pageNo + 1} painted`, 15_000);
  const para = v.fragmentsOf(pageNo)[2]?.paragraph ?? v.fragmentsOf(pageNo)[0].paragraph;
  await clickText(para, 12);
  await settled();
  const input = (await testId("word-type-input", v.el, 5000)) as HTMLTextAreaElement;
  const lat: number[] = [];
  if (enters) {
    for (let i = 0; i < enters; i++) {
      lat.push(await inputToPaint(() => input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", code: "Enter", bubbles: true, cancelable: true }))));
      await sleep(60);
    }
  } else
    for (const ch of Array.from(TYPED)) {
      lat.push(await inputToPaint(() => input.dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data: ch, bubbles: true, cancelable: true }))));
      await sleep(40);
    }
  await settled();
  void h;
  return { p50: median(lat), p95: p95(lat), max: Math.max(...lat) };
}

async function speed(h: Harness, speedRows: Record<string, unknown>) {
  for (const [id, page, enters] of [
    ["wh2-s1", 0, 0],
    ["wh2-s2", 14, 0],
    ["wh2-s3", 29, 0],
    ["wh2-s4", 14, 20],
  ] as Array<[string, number, number]>) {
    await h.step(id, `Typing speed: ${enters ? `Enter ×${enters}` : "200 characters"} on page ${page + 1} of 30`, "Key → painted frame p95 ≤ 50 ms.", async (s) => {
      s.check((wordView().layout.value?.pageCount ?? 0) >= 30, `${wordView().layout.value?.pageCount} pages`);
      const m = await typingSpeed(h, page, enters);
      speedRows[id] = m;
      s.check(m.p95 <= 50, `key → paint p50 ${m.p50} ms, p95 ${m.p95} ms, max ${m.max} ms`);
      await s.shot();
    });
  }
}

// ─── 8. Copy a table between Word and a sheet ───

async function copyOut(h: Harness, sheet: SheetFile, wordFile: string) {
  const clip = recordClipboard();
  await h.step("wh2-c1", "Copy two rows of a Word table, paste them into a sheet", "Select Mục…Bút bi…5.000 in table A, ⌘C: the clipboard holds a tab-separated grid (or HTML table); ⌘V on A20 of the sheet fills A20:D21 cell by cell.", async (s) => {
    await openFromTree(wordFile);
    await wordReady();
    await settled();
    await at("Mục", 0);
    await endOf("5.000", true);
    await key("c", { meta: true });
    await sleep(300);
    s.note(`clipboard text ${JSON.stringify(clip.text)} html ${clip.html ? clip.html.length : 0} chars`);
    s.check(clip.text === "Mục\tMô tả\tSL\tGiá\nA1\tBút bi\t10\t5.000" || clip.text === "Mục\tMô tả\tSL\tGiá\nA1\tBút bi\t10\t5.000\n", `copied text is a tab-separated grid: ${JSON.stringify(clip.text)}`);
    s.check(!!clip.html && /<table/i.test(clip.html), "an HTML table flavour is copied too");
    await openFromTree(sheet.path);
    await waitFor(() => byTestId("canvas-sheet-viewer"), "the sheet", 20_000);
    await waitFor(() => version(), "the sheet layout", 20_000);
    await clickCell(19, 0);
    const g = grid();
    g.el.focus({ preventScroll: true });
    const data = new DataTransfer();
    data.setData("text/plain", clip.text ?? "");
    if (clip.html) data.setData("text/html", clip.html);
    const v0 = version();
    g.el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
    await waitFor(() => version() !== v0, "the paste written", 10_000).catch(() => null);
    await sleep(500);
    const cells = await displayed(sheet, 19, 0, 2, 4);
    const got = [0, 1].map((r) => [0, 1, 2, 3].map((c) => cells.get(`${"ABCD"[c]}${20 + r}`)?.text ?? "").join("|")).join(" / ");
    s.check(got.replace("5,000", "5.000") === "Mục|Mô tả|SL|Giá / A1|Bút bi|10|5.000", `A20:D21 = ${got}`); // the sheet reads "5.000" as the number 5000 and shows it grouped
    await s.shot();
  });
  await h.step("wh2-c2", "Copy a sheet range, paste it into the Word document", "Select A1:B2 of the sheet, ⌘C, then ⌘V at the end of “Hết bảng.” in Word: a 2 × 2 table with R1A R1B / R2A R2B.", async (s) => {
    await dragCells(0, 0, 1, 1);
    await gridKey("c", { meta: true });
    await sleep(300);
    s.note(`clipboard text ${JSON.stringify(clip.text)} html ${clip.html?.length ?? 0} chars`);
    await openFromTree(wordFile);
    await wordReady();
    await settled();
    await endOf("Hết bảng.");
    await key("Enter");
    await pasteClip(clip.text ?? "", clip.html ?? undefined);
    await settled();
    const xml = await documentXml(WORD_ABS);
    const t = tableOf(xml, "R1A");
    s.check(rowsOf(t) === "R1A|R1B / R2A|R2B", `table ${JSON.stringify(rowsOf(t))}; notice "${notice()}"`);
    await s.shot();
  });
}
let WORD_ABS = "";
const NOTES: string[] = [];

const HF_MODE = /^Đang sửa đầu trang/;
const REVIEWED = /^Đã (chấp nhận|từ chối) \d+ thay đổi$/;

const scenario: Scenario = {
  ref: "w-hunt2",
  title: "Word whole tasks, round 2 (bug hunt)",
  async run(h: Harness) {
    h.stepDeadlineMs = 150_000;
    const rows: Row[] = [];
    const speedRows: Record<string, unknown> = {};
    let abs: (r: string) => string = (r) => r;
    let projectId = "";
    const ok = await h.step("wh2-0", "Open the hunt project", "Nine synthetic files in one project.", async () => {
      const p = await projectWith(h, "Word Hunt 2", FILES);
      abs = p.abs;
      projectId = p.project.id;
    });
    if (!ok) return;
    const journey = async (name: string, file: string, run: (j: Journey) => Promise<void>) => {
      const opened = await h.step(`open-${name}`, `Open ${file}`, `${file} opens laid out.`, async () => {
        await openFromTree(file);
        await wordReady();
        await settled();
      });
      if (opened) await run(new Journey(h, rows, name, abs(file))).catch((e) => h.skip(`${name}-abort`, `${name} stopped`, "", String(e)));
    };
    const only = (globalThis as unknown as { __whunt2Only?: string[] }).__whunt2Only;
    const want = (n: string) => !only || only.includes(n);
    if (want("hf")) await journey("headers", FILES[0][1], (j) => headers(j, () => j.abs));
    if (want("notes")) await journey("notes", FILES[1][1], (j) => notes(j, () => j.abs));
    if (want("pic")) await journey("picture", FILES[2][1], picture);
    if (want("review")) await journey("review", FILES[3][1], review);
    if (want("table")) await journey("tables", FILES[4][1], tables);
    if (want("toc")) await journey("find-toc", FILES[5][1], findToc);
    if (want("speed")) await journey("speed", FILES[6][1], () => speed(h, speedRows));
    WORD_ABS = abs(FILES[7][1]);
    if (want("copy")) await copyOut(h, { projectId, path: FILES[8][1], sheet: "Grid" }, FILES[7][1]);
    h.metrics = { red: rows.filter((r) => r.red.length).length, total: rows.length, rows: rows.filter((r) => r.red.length), speed: speedRows, notes: NOTES };
  },
};

export default scenario;
