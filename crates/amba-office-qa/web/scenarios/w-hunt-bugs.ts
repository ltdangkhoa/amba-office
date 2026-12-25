/**
 * Known bugs: one step per bug the `w-hunt` journeys found, each on its own fresh
 * synthetic document. Every step FAILS on the code it was written for and passes once its
 * bug is fixed; the gate does not run QA scenarios, so these stay out of it.
 */
import { byTestId, frames, sleep, waitFor } from "../dom";
import { openFromTree, projectWith, sameBytes } from "../files";
import { control, pickControl, pressControl } from "../grid";
import type { Harness } from "../harness";
import { clickText, notice, paraIndex, paraText, typeText, wordKey, wordReady, wordView } from "../word";
import { breakBefore, bytesOf, caretPt, centred, dblclickText, has, Journey, level, pasteClip, reveal, seq, settled, type Row } from "../wordHunt";
import type { Scenario } from "../scenario";

const len = (t: string) => Array.from(t.normalize("NFC")).length;
const at = async (start: string, off: number) => {
  const i = paraIndex(start);
  await reveal(i);
  await clickText(i, off);
};
const endOf = async (start: string) => {
  const i = paraIndex(start);
  await reveal(i);
  await clickText(i, len(paraText(i)));
};

const HOM = "Hôm nay, các bên gồm Bên A và Bên B thỏa thuận như sau.";

const BUGS: Array<[id: string, kind: string, file: string]> = [
  ["wh-b1", "hunt-blank-docx", "desk/B1.docx"],
  ["wh-b2", "hunt-long-docx", "desk/B2.docx"],
  ["wh-b3", "hunt-contract-docx", "desk/B3.docx"],
  ["wh-b4", "hunt-contract-docx", "desk/B4.docx"],
  ["wh-b5", "hunt-contract-docx", "desk/B5.docx"],
  ["wh-b6", "hunt-contract-docx", "desk/B6.docx"],
  ["wh-b7", "hunt-contract-docx", "desk/B7.docx"],
  ["wh-b8", "hunt-contract-docx", "desk/B8.docx"],
  ["wh-b9", "hunt-contract-docx", "desk/B9.docx"],
  ["wh-b10", "hunt-contract-docx", "desk/B10.docx"],
  ["wh-b11", "hunt-long-docx", "desk/B11.docx"],
];

const TERM = "Thời hạn thực hiện là mười hai tháng kể từ ngày ký.";
const TOTAL = "Tổng giá trị là 120.000.000 đồng, chưa gồm thuế.";
const ADVISE = "Tư vấn chế độ kế toán khi Bên A yêu cầu.";

const scenario: Scenario = {
  ref: "w-hunt-bugs",
  title: "Word bugs found by the W-hunt journeys (fail until fixed)",
  async run(h: Harness) {
    h.stepDeadlineMs = 90_000;
    const rows: Row[] = [];
    let abs: (r: string) => string = (r) => r;
    const ok = await h.step("whb-0", "Open the bug project", "Eleven fresh synthetic documents in one project.", async () => {
      abs = (
        await projectWith(
          h,
          "Word Hunt Bugs",
          BUGS.map(([, k, f]) => [k, f]),
        )
      ).abs;
    });
    if (!ok) return;
    const open = async (file: string) => {
      await openFromTree(file);
      await wordReady();
      await settled();
      return new Journey(h, rows, "bugs", abs(file));
    };
    const file = (id: string) => BUGS.find((b) => b[0] === id)![2];

    let j = await open(file("wh-b1"));
    await clickText(0, 0);
    await j.act("wh-b1", "WH-1 typing in an empty paragraph draws text with the wrong font", () => typeText("CỘNG HÒA XÃ HỘI CHỦ NGHĨA VIỆT NAM"));

    j = await open(file("wh-b2"));
    {
      const body = wordView().el.querySelector<HTMLElement>('[data-testid="word-pages-body"]');
      if (body) body.scrollTop = wordView().tops.value[2] ?? 0;
      await waitFor(() => wordView().fragmentsOf(2).length, "page 3 painted", 10_000);
      const i = Math.max(...wordView().fragmentsOf(2).map((f) => f.paragraph));
      await clickText(i, 0);
      await j.act("wh-b2", "WH-2 Enter that pushes a paragraph onto the next page: caret drawn on the old page", () => wordKey("Enter"), { waits: "enter" });
    }

    j = await open(file("wh-b3"));
    await h.step("wh-b3", "WH-3 five fast ⌘Z after a list Enter, a join and typing wipe the undo history", "Enter twice at the end of a numbered item (split, then the empty item leaves the list), type, Backspace join, Shift+→×5 + type, type at the end; ⌘Z five times without waiting: five steps are undone, then ⌘Z back gives the original bytes.", async (s) => {
      const original = await bytesOf(abs(file("wh-b3")));
      await endOf("Giá trị hợp đồng");
      await wordKey("Enter");
      await settled();
      await wordKey("Enter");
      await settled();
      await typeText("Cuối");
      await settled();
      await at("Cuối", 0);
      await wordKey("Backspace");
      await settled();
      await at(HOM, 0);
      for (let i = 0; i < 5; i++) await wordKey("ArrowRight", { shift: true });
      await typeText("Ngày");
      await settled();
      await endOf("Hợp đồng lập");
      await typeText(" Hết.");
      await settled();
      const kinds = () => wordView().editor.undoStack.value.map((x) => x.kind).join(",");
      const stack = kinds();
      const before = wordView().editor.undoStack.value.length;
      const notices = new Set<string>();
      for (let i = 0; i < 5; i++) {
        await wordKey("z", { meta: true });
        await frames(1);
      }
      for (let t = 0; t < 60 && wordView().editor.saving.value; t++) {
        notices.add(notice());
        await sleep(50);
      }
      await settled();
      await sleep(800);
      notices.add(notice());
      await settled();
      const left = wordView().editor.undoStack.value.length;
      s.check(left === before - 5, `undo stack ${before} → ${left} after five fast ⌘Z (Word ${before - 5}; stack ${stack}; notices ${[...notices].filter(Boolean).join(" / ")})`);
      for (let i = 0; i < 20 && wordView().editor.undoStack.value.length; i++) {
        await wordKey("z", { meta: true });
        await settled();
        notices.add(notice());
      }
      s.check(sameBytes(await bytesOf(abs(file("wh-b3"))), original), "⌘Z back to the start gives the original bytes");
      s.note(`notices: ${[...notices].filter(Boolean).join(" / ")}`);
      await s.shot();
    });

    j = await open(file("wh-b4"));
    await endOf("Đợt 2 và 3");
    await typeText(" cuối");
    await settled();
    await h.step("wh-b4", "WH-4 the table menu is unavailable in a row with a vertically merged cell", "Caret in the merged cell “Đợt 2 và 3” after typing: the format bar's table menu is enabled and offers Insert row below.", async (s) => {
      const menu = await control("table").catch(() => null);
      s.check(!!menu && !menu.hasAttribute("disabled") && menu.getAttribute("aria-disabled") !== "true", `table menu ${menu ? (menu.hasAttribute("disabled") ? "disabled" : "enabled") : "missing"}`);
      await pickControl("table", "rowBelow").then(
        () => s.check(true, "row below picked"),
        (e) => s.check(false, `row below: ${String(e)}`),
      );
      await s.shot();
    });

    j = await open(file("wh-b5"));
    await at(TOTAL, 5);
    await j.act("wh-b5", "WH-5 page break in a list item does nothing", async () => {
      const b = byTestId("fb-pageBreak", wordView().el.ownerDocument);
      if (b?.hasAttribute("disabled")) throw new Error("the page break button is disabled in a list item");
      await pressControl("pageBreak");
    }, { expect: breakBefore("giá trị là 120"), noCaret: true });

    j = await open(file("wh-b6"));
    await endOf(ADVISE);
    await typeText(" Thêm.");
    await j.act("wh-b6", "WH-6 Centre on a list item right after typing in it", () => pickControl("align", "center"), { expect: centred(ADVISE), noCaret: true });

    j = await open(file("wh-b7"));
    await at("Giá trị hợp đồng", 0);
    await j.act("wh-b7", "WH-7 Numbering off on a numbered item", () => pressControl("numbering"), { expect: level("Giá trị hợp đồng", null), noCaret: true });

    j = await open(file("wh-b8"));
    await endOf("Hôm nay");
    await j.act("wh-b8", "WH-8 pasting two lines of text is refused", () => pasteClip("\nDòng một\nDòng hai"), { waits: "command", expect: seq("Hôm nay, các bên gồm Bên A và Bên B thỏa thuận như sau.", "Dòng một", "Dòng hai") });

    j = await open(file("wh-b9"));
    await at(TERM, 10);
    await j.act("wh-b9", "WH-9 double-click a word and type leaves a double space", async () => {
      await dblclickText(paraIndex(TERM), 10);
      await typeText("triển khai ");
    }, { expect: has("Thời hạn triển khai hiện là mười hai tháng kể từ ngày ký.") });

    j = await open(file("wh-b10"));
    await clickText(0, 0);
    await wordKey("a", { meta: true });
    await typeText("Mới");
    await settled();
    await j.act("wh-b10", "WH-10 one ⌘Z after ⌘A + typing leaves an empty document", () => wordKey("z", { meta: true }), { waits: "undo", expect: has("Thanh toán theo bảng dưới đây.") });

    j = await open(file("wh-b11"));
    await at("Đoạn 010", 8);
    await h.step("wh-b11", "WH-11 typing after scrolling away does not bring the caret back into view", "Caret in Đoạn 010 on page 1, scroll to page 6, type K: the text goes in at the caret and the view scrolls back so the caret is drawn.", async (s) => {
      const body = wordView().el.querySelector<HTMLElement>('[data-testid="word-pages-body"]');
      if (body) body.scrollTop = wordView().tops.value[5] ?? 99_999;
      await sleep(400);
      await typeText("K");
      await settled();
      s.check(!!caretPt(), `caret drawn after typing (${JSON.stringify(caretPt())})`);
      await s.shot();
    });
    h.metrics = { rows };
  },
};

export default scenario;
