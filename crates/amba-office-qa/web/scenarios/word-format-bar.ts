/**
 * The Word format bar (the shared office toolbar in the Word page view), on the
 * synthetic `edit-docx` (which defines "heading 1") and `review-docx` (tracked changes):
 * the bar in the default view, ⌘B on part of a run, ⌘I at a caret mid-word, justify and line
 * spacing 1.5 on two paragraphs, the Heading 1 style, ⌘Z back to the original bytes, and a
 * refusal inside a tracked change. Checked in `word/document.xml` on disk (runs' rPr, pPr).
 */
import { byTestId, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { pickControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { bodyParas, clickText, documentXml, fileShows, noNotice, notice, paraIndex, pPrAttr, runs, wordIdle, wordKey, wordReady, wordView, type BodyPara } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Dinh dang.docx";
const REVIEW = "desk/Review.docx";
const P1 = "Đoạn một của bài kiểm tra.";
const P2 = "Đoạn hai nối vào đây.";
const P3 = "Đoạn ba có chữ đậm.";

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

const find = (ps: BodyPara[], text: string) => ps.find((p) => p.text === text);
/** The runs' text that has `prop` on, and the text that has it off. */
function split(p: BodyPara | undefined, prop: string): { on: string; off: string } {
  const rs = p ? runs(p.el, prop) : [];
  return { on: rs.filter((r) => r.on).map((r) => r.text).join(""), off: rs.filter((r) => !r.on).map((r) => r.text).join("") };
}

/** A write of the bar landed: the file changed from `before`. */
async function written(abs: string, before: Uint8Array, what: string) {
  await waitFor(async () => !sameBytes(await fileBytes(abs), before), what, 10_000);
  await wordIdle();
}

const scenario: Scenario = {
  ref: "word-format-bar",
  title: "Word format bar",
  async run(h: Harness) {
    let abs = "";
    let reviewAbs = "";
    let original: Uint8Array | null = null;
    const opened = await h.step("word-bar-1", "The bar is visible in the default Word view", "The bar is visible in the default Word view.", async (s) => {
      const p = await projectWith(h, "Word Format QA", [["edit-docx", FILE], ["review-docx", REVIEW]]);
      abs = p.abs(FILE);
      reviewAbs = p.abs(REVIEW);
      original = await fileBytes(abs);
      await openFromTree(FILE);
      const v = await wordReady();
      const bar = await testId("office-format-bar", document, 10_000);
      s.check(v.el.contains(bar), "the format bar is in the Word page view");
      s.check(bar.getAttribute("aria-disabled") === "false", "the bar is enabled");
      s.check(!!byTestId("fb-bold", bar) && !!(byTestId("fb-style", bar) ?? byTestId("fb-more", bar)), "it shows the Word controls (bold, styles)");
      await s.shot();
    });
    if (!opened || !original) {
      for (const [id, short] of [["word-bar-2", "⌘B on a partial selection"], ["word-bar-3", "Italic at a caret"], ["word-bar-4", "Justify + 1.5 on 2 paragraphs"], ["word-bar-5", "Heading 1"], ["word-bar-6", "Refused in a tracked change"], ["word-bar-7", "⌘Z restores the bytes"]]) h.skip(id, short, "", "skipped: step word-bar-1 failed");
      return;
    }

    await h.step("word-bar-2", "⌘B on a partial selection bolds only that run", "⌘B on a partial selection makes only that run bold (rPr b on the split run, the rest unchanged).", async (s) => {
      const before = await fileBytes(abs);
      const i = paraIndex(P1);
      await clickText(i, 5);
      await clickText(i, 8, true);
      s.must(!!wordView().selection.range.value, "the word \"một\" is selected");
      await wordKey("b", { meta: true });
      await written(abs, before, "the bold written");
      const { paras } = await fileShows(abs, (ps) => split(find(ps, P1), "b").on === "một", "only \"một\" bold in the file", 5000).catch(async () => ({ paras: bodyParas(await documentXml(abs)) }));
      const b = split(find(paras, P1), "b");
      s.check(b.on === "một", `the bold run is exactly "một" (bold: "${b.on}")`);
      s.check(b.off === "Đoạn  của bài kiểm tra.", `the rest is not bold ("${b.off}")`);
      s.check(split(find(paras, P2), "b").on === "", "the next paragraph is unchanged");
      await verified(s, abs);
      await s.shot();
    });

    await h.step("word-bar-3", "Italic at a caret mid-word formats the word", "Italic at a caret mid-word formats the word.", async (s) => {
      const before = await fileBytes(abs);
      await clickText(paraIndex(P2), 6);
      s.must(!wordView().selection.range.value, "a caret, no selection");
      await wordKey("i", { meta: true });
      await written(abs, before, "the italic written");
      const it = split(find(bodyParas(await documentXml(abs)), P2), "i");
      s.check(it.on === "hai", `the word "hai" is italic (italic: "${it.on}")`);
      s.check(it.off === "Đoạn  nối vào đây.", `the rest is not ("${it.off}")`);
      await verified(s, abs);
      await s.shot();
    });

    await h.step("word-bar-4", "Justify and line spacing 1.5 on two paragraphs", "Alignment justify plus line spacing 1.5 on 2 paragraphs is reflected in pPr.", async (s) => {
      const select = async () => {
        await clickText(paraIndex(P2), 1);
        await clickText(paraIndex(P3), 3, true);
        s.must(!!wordView().selection.range.value, "P2–P3 selected");
      };
      await select();
      let before = await fileBytes(abs);
      await pickControl("align", "justify");
      await written(abs, before, "justify written");
      if (!wordView().selection.range.value) {
        s.note("the selection was gone after the write; selected again");
        await select();
      }
      before = await fileBytes(abs);
      await pickControl("spacing", "line:1.5");
      await written(abs, before, "line spacing written");
      const ps = bodyParas(await documentXml(abs));
      for (const t of [P2, P3]) {
        const p = find(ps, t);
        s.check(!!p && pPrAttr(p.el, "jc", "val") === "both", `${t}: w:jc both (${p ? pPrAttr(p.el, "jc", "val") : "missing"})`);
        s.check(!!p && pPrAttr(p.el, "spacing", "line") === "360" && (pPrAttr(p.el, "spacing", "lineRule") ?? "auto") === "auto", `${t}: w:spacing line 360 auto (${p ? pPrAttr(p.el, "spacing", "line") : "missing"})`);
      }
      const p1 = find(ps, P1);
      s.check(!!p1 && pPrAttr(p1.el, "jc", "val") === null, "P1 outside the selection keeps its alignment");
      await verified(s, abs);
      await s.shot();
    });

    await h.step("word-bar-5", "Style Heading 1 sets pStyle", "Style \"Heading 1\", when defined, sets pStyle.", async (s) => {
      const before = await fileBytes(abs);
      await clickText(paraIndex(P3), 2);
      await waitFor(() => byTestId("fb-style"), "the Styles control", 5000);
      await pickControl("style", "Heading1");
      await written(abs, before, "the style written");
      const p = find(bodyParas(await documentXml(abs)), P3);
      s.check(!!p && pPrAttr(p.el, "pStyle", "val") === "Heading1", `P3 has w:pStyle Heading1 (${p ? pPrAttr(p.el, "pStyle", "val") : "missing"})`);
      await verified(s, abs);
      await s.shot();
    });

    await h.step("word-bar-7", "⌘Z restores the bytes", "⌘Z restores the bytes.", async (s) => {
      await wordIdle();
      const steps = wordView().editor.undoStack.value.filter((x) => x.kind === "format").length;
      s.check(steps === 5, `five format steps to undo (${steps})`);
      for (let k = 0; k < steps; k++) {
        const before = await fileBytes(abs);
        await wordKey("z", { meta: true });
        await written(abs, before, `⌘Z ${k + 1}`).catch(() => s.note(`⌘Z ${k + 1} wrote nothing`));
      }
      const back = await fileBytes(abs);
      s.check(sameBytes(back, original!), `the file is byte for byte the original (${back.length} vs ${original!.length} bytes)`);
      await s.shot();
    });

    await h.step("word-bar-6", "Formatting inside a tracked change is refused", "Formatting inside a tracked change is refused.", async (s) => {
      await openFromTree(REVIEW);
      await waitFor(() => {
        try {
          return paraIndex("Câu có phần chèn") >= 0 && !!wordView().textOf(0)?.lines.length;
        } catch {
          return false;
        }
      }, "the review document's text", 20_000);
      const bytes0 = await fileBytes(reviewAbs);
      // Inside An's insertion "phần chèn của An" (after "Câu có ").
      await clickText(paraIndex("Câu có phần chèn"), 9);
      await clickText(paraIndex("Câu có phần chèn"), 13, true);
      await noNotice();
      await wordKey("b", { meta: true });
      const shown = await waitFor(() => notice() || null, "a refusal notice", 5000).catch(() => "");
      s.check(!!shown, `the bar's write is refused with a notice: "${shown}"`);
      await s.shot();
      await sleep(1500);
      await wordIdle();
      s.check(sameBytes(await fileBytes(reviewAbs), bytes0), "the file is unchanged");
    });
  },
};

export default scenario;
