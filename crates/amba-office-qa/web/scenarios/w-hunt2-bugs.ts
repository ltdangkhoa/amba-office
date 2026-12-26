/**
 * Known bugs: one step per bug the `w-hunt2` journeys found, each on its own fresh
 * synthetic document. Every step FAILS on the code it was written for and passes once its bug
 * is fixed; the gate does not run QA scenarios, so these stay out of it.
 */
import { barReach } from "../barReach";
import { byTestId, sleep, testId, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { clickCell, displayed, grid, version } from "../grid";
import type { Harness } from "../harness";
import { clickText, paraIndex, typeText, wordKey, wordReady, wordView } from "../word";
import { caretPt, has, Journey, recordClipboard, settled, type Row } from "../wordHunt";
import { at, endOf, tableIs } from "./w-hunt2";
import type { Scenario } from "../scenario";

const BUGS: Array<[id: string, kind: string, file: string]> = [
  ["wh2-b1", "hunt-pic-docx", "desk/B1.docx"],
  ["wh2-b2", "hunt-table-docx", "desk/B2.docx"],
  ["wh2-b3", "hunt-table-docx", "desk/B3.docx"],
  ["wh2-b4", "hunt-table-docx", "desk/B4.docx"],
  ["wh2-b5", "review-docx", "desk/B5.docx"],
  ["wh2-b6", "hunt-long-docx", "desk/B6.docx"],
  ["wh2-b7", "toc-docx", "desk/B7.docx"],
  ["wh2-b8", "hunt-hf-docx", "desk/B8.docx"],
  ["wh2-b9", "hunt-pic-docx", "desk/B9.docx"],
  ["wh2-b4x", "grid-xlsx", "desk/B4.xlsx"],
];
const TABLE_A = "Mục|Mô tả|SL|Giá / A1|Bút bi|10|5.000 / A2|Giấy in|5|60.000 / A3|Kẹp giấy|20|2.000";

const scenario: Scenario = {
  ref: "w-hunt2-bugs",
  title: "Word bugs found by the W-hunt 2 journeys (fail until fixed)",
  async run(h: Harness) {
    h.stepDeadlineMs = 90_000;
    const rows: Row[] = [];
    let abs: (r: string) => string = (r) => r;
    let projectId = "";
    const ok = await h.step("wh2b-0", "Open the bug project", "Fresh synthetic documents in one project.", async () => {
      const p = await projectWith(h, "Word Hunt 2 Bugs", BUGS.map(([, k, f]) => [k, f]));
      abs = p.abs;
      projectId = p.project.id;
    });
    if (!ok) return;
    const file = (id: string) => BUGS.find((b) => b[0] === id)![2];
    const open = async (id: string) => {
      await openFromTree(file(id));
      await wordReady();
      await settled();
      return new Journey(h, rows, "bugs", abs(file(id)));
    };

    let j = await open("wh2-b1");
    await at("Trước ảnh", 0);
    await j.act("wh2-b1", "WH2-1 typing in a paragraph that holds an inline picture is refused", () => typeText("Ở đây: "), { expect: has("Ở đây: Trước ảnh  sau ảnh.") });

    j = await open("wh2-b2");
    await endOf("Bút bi");
    await j.act("wh2-b2", "WH2-2 Tab in a table cell types a tab instead of moving to the next cell", async () => {
      await wordKey("Tab");
      await typeText("12");
    }, { expect: tableIs("Mục", TABLE_A.replace("Bút bi|10", "Bút bi|12")) });

    j = await open("wh2-b3");
    await endOf("2.000");
    await j.act("wh2-b3", "WH2-3 Tab in the last cell does not add a row", async () => {
      await wordKey("Tab");
      await typeText("A4");
    }, { expect: tableIs("Mục", `${TABLE_A} / A4|||`) });

    await h.step("wh2-b4", "WH2-4 a Word table copied into a sheet lands in one column", "Select Mục…5.000 in table A, ⌘C, ⌘V on A20 of a sheet: A20:D21 hold the two rows cell by cell (the copy has tab-separated text or an HTML table).", async (s) => {
      const clip = recordClipboard();
      await open("wh2-b4");
      await at("Mục", 0);
      await endOf("5.000", true);
      await wordKey("c", { meta: true });
      await sleep(300);
      s.note(`clipboard text ${JSON.stringify(clip.text)}, html ${clip.html?.length ?? 0} chars`);
      await openFromTree(file("wh2-b4x"));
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
      const cells = await displayed({ projectId, path: file("wh2-b4x"), sheet: "Grid" }, 19, 0, 2, 4);
      const got = [0, 1].map((r) => [0, 1, 2, 3].map((c) => cells.get(`${"ABCD"[c]}${20 + r}`)?.text ?? "").join("|")).join(" / ");
      s.check(got.replace("5,000", "5.000") === "Mục|Mô tả|SL|Giá / A1|Bút bi|10|5.000", `A20:D21 = ${got}`); // the sheet reads "5.000" as the number 5000 and shows it grouped
      await s.shot();
    });

    j = await open("wh2-b5");
    await at("Câu có phần chèn", 12);
    await j.act("wh2-b5", "WH2-5 typing inside a tracked insertion is refused", () => typeText("mới "), { expect: has("Câu có phần mới chèn của An ở giữa.") });

    j = await open("wh2-b6");
    await at("Đoạn 002 ", 9);
    await wordKey("f", { meta: true, alt: true });
    await sleep(300);
    await typeText("Ghi chú");
    await settled();
    await clickText(paraIndex("Đoạn 002 "), 10);
    await j.act("wh2-b6", "WH2-6 the caret is drawn 2–4 pt off when typing right after a footnote reference", () => typeText("Z"));

    await h.step("wh2-b7", "WH2-7 the find bar has no Replace", "⌘F opens the find bar with a replace field (Word: Find and Replace, ⌘⇧H / Ctrl+H).", async (s) => {
      await open("wh2-b7");
      await at("Giới thiệu: đoạn 1", 0);
      await wordKey("f", { meta: true });
      await sleep(400);
      s.check(!!document.querySelector("[data-testid*='replace']"), "a replace field in the find bar");
      await s.shot();
    });

    await h.step("wh2-b8", "WH2-8 no command inserts a page number", "In header/footer mode the bar (or menu) offers Insert page number (a PAGE field).", async (s) => {
      await open("wh2-b8");
      const page = wordView().el.querySelector<HTMLElement>('.wpv-page[data-page="0"]')!;
      const r = page.getBoundingClientRect();
      const k = wordView().scale.value;
      page.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, composed: true, button: 0, clientX: r.left + 200 * k, clientY: r.top + 42 * k }));
      await waitFor(() => wordView().stories.hfMode.value, "header/footer mode", 8000);
      // The bar of this Word view: `bar()` would take the one of the sheet left open behind it.
      const r2 = await barReach(await testId("office-format-bar", wordView().el, 3000));
      const seen = [...r2.inline, ...r2.folded];
      s.check(seen.includes("pageNumber"), `a page-number control among ${seen.length}`);
      s.check(r2.lost.length === 0, `out of reach: ${r2.lost.join(", ") || "none"}`);
      await s.shot();
    });

    await open("wh2-b9");
    await h.step("wh2-b9", "WH2-9 a click right before an inline picture does not put the caret there", "Click on the place before the picture (after “Trước ảnh ”): the caret is drawn there, right of the text (x > 130 pt), not at the line start or nowhere.", async (s) => {
      await at("Trước ảnh", 10);
      await settled();
      const c = caretPt();
      s.check(!!c && c.x > 130, `caret ${JSON.stringify(c)}`);
      await s.shot();
    });
    h.metrics = { rows };
  },
};

export default scenario;
