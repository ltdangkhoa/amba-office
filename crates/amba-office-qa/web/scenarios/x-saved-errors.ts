/**
 * What an edit saves for the formulas that depend on it, read from the file and not from the screen: an
 * error that is the true result is saved as one, and goes again with its cause; a percent sign counts.
 * In the empty columns E and G of the synthetic `grid-xlsx` (sheet "Grid", text in A1:C20).
 */
import { press, testId, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import { a1, clickCell, gridKey, settle, version } from "../grid";
import { host } from "../host";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/Loi cong thuc.xlsx";
const [E, G, I] = [4, 6, 8];
const FORMULAS = ["=SUM(E2:E4)", "=G2*2", "=IFERROR(G2,0)", "=E2%"] as const;

const scenario: Scenario = {
  ref: "x-saved-errors",
  title: "Lỗi thật của công thức được lưu là lỗi, và hết lỗi thì lưu lại số",
  async run(h: Harness) {
    const p = await projectWith(h, "Saved errors QA", [["grid-xlsx", FILE]]);
    const abs = p.abs(FILE);
    /** The saved value of a cell: its number, or `!` and its error. */
    const inFile = async (row: number, col: number): Promise<string> => {
      const xml = (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
      const m = new RegExp(`<c r="${a1(row, col)}"([^>]*)>(?:(?!</c>).)*?<v>([^<]*)</v>`, "s").exec(xml);
      if (!m) return "";
      return / t="e"/.test(m[1]) ? `!${m[2]}` : m[2];
    };
    const check = async (s: StepContext, want: readonly string[], when: string) => {
      for (const [i, w] of want.entries()) {
        const got = await inFile(i + 1, G);
        s.check(got === w, `${when}: ${a1(i + 1, G)} (${FORMULAS[i]}) is ${got} in the file (expected ${w})`);
      }
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
    };
    const type = async (row: number, col: number, text: string) => {
      await clickCell(row, col);
      await gridKey(text.charAt(0));
      const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
      ed.setSelectionRange(0, ed.value.length);
      ed.dispatchEvent(new InputEvent("beforeinput", { bubbles: true, cancelable: true, data: text, inputType: "insertText" }));
      ed.setRangeText(text, 0, ed.value.length, "end");
      ed.dispatchEvent(new InputEvent("input", { bubbles: true, data: text, inputType: "insertText" }));
      const prev = version();
      press("Enter", {}, ed);
      await settle(prev, `the typed ${text}`);
    };
    const was = host().setLanguage("en");
    try {
      const ready = await h.step(
        "x-saved-errors-1",
        "Gõ ba số và bốn công thức",
        "Mở Loi cong thuc.xlsx, gõ 1, 2, 3 vào E2:E4 và =SUM(E2:E4), =G2*2, =IFERROR(G2,0), =E2% vào G2:G5: file lưu 6, 12, 6 và 0.01.",
        async (s) => {
          await openFromTree(FILE);
          await testId("canvas-sheet-viewer", document, 20_000);
          await waitFor(() => version(), "the sheet layout", 20_000);
          for (const [i, n] of ["1", "2", "3"].entries()) await type(i + 1, E, n);
          for (const [i, f] of FORMULAS.entries()) await type(i + 1, G, f);
          await check(s, ["6", "12", "6", "0.01"], "typed");
        },
      );
      if (!ready) {
        for (const i of [2, 3]) h.skip(`x-saved-errors-${i}`, `x-saved-errors-${i}`, "", "skipped: step x-saved-errors-1 failed");
        return;
      }
      await h.step(
        "x-saved-errors-2",
        "E2 thành =1/0",
        "Gõ =1/0 vào E2: file lưu lỗi #DIV/0! ở G2, G3 và G5, còn G4 (IFERROR) là 0.",
        async (s) => {
          await type(1, E, "=1/0");
          await check(s, ["!#DIV/0!", "!#DIV/0!", "0", "!#DIV/0!"], "after =1/0");
          await s.shot("error");
        },
      );
      await h.step(
        "x-saved-errors-3",
        "E2 lại là 1, rồi sửa một ô ở xa",
        "Gõ 1 vào E2: file lại lưu 6, 12, 6 và 0.01. Gõ 5 vào I12, ô không công thức nào đọc: bốn giá trị không đổi.",
        async (s) => {
          await type(1, E, "1");
          await check(s, ["6", "12", "6", "0.01"], "E2 is 1 again");
          await type(11, I, "5");
          await check(s, ["6", "12", "6", "0.01"], "an edit far away");
          await s.shot("back");
        },
      );
    } finally {
      host().setLanguage(was);
    }
  },
};

export default scenario;
