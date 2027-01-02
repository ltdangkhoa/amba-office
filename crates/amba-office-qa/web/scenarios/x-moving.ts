/**
 * `OFFSET` and `INDIRECT`: formulas that find their cells when they are calculated, typed into the grid, against the
 * real app, on the synthetic `filter-colors-xlsx` (B2:B7 = 10, 60, 20, 30, 40, 45). The cells they read are in no text, so each
 * step changes one that only the calculation leads to. Every check reads the value the grid has and the file on disk.
 */
import { decodeTile } from "amba-office-render";
import { frames, press, testId, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import { clickCell, nextVersion, typeAtFocus, version } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/Cong-no.xlsx";

const scenario: Scenario = {
  ref: "x-moving",
  title: "OFFSET and INDIRECT",
  async run(h: Harness) {
    const p = await projectWith(h, "OFFSET and INDIRECT QA", [["filter-colors-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const type = async (row: number, col: number, text: string) => {
      await clickCell(row, col);
      const before = version();
      const field = await typeAtFocus(text);
      await frames(2);
      press("Enter", {}, field);
      await nextVersion(before, text, 20_000);
      await frames(3);
    };
    const shown = async () => {
      const tile = decodeTile(await host().tile({ projectId: p.project.id, path: FILE, sheet: "Công nợ" }, { row: 1, col: 4, rows: 3, cols: 1 }, "en"));
      return [1, 2, 3].map((r) => tile.cells.find((c) => c.row === r && c.col === 4)?.text ?? "").join(" ");
    };
    const sound = async (s: StepContext) => {
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `the file is sound${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
      const xml = (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
      s.check(!/<f ca="1">/.test(xml), "no value of the file counts as old");
    };

    await h.step("x-moving-1", "The functions have a value", "Type 2 in F2, =OFFSET(B1,F2,0) in E2, =SUM(OFFSET(B2,0,0,F2)) in E3 and =INDIRECT(\"B\"&F2) in E4: 60, 70 and 10.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 30_000);
      await type(1, 5, "2");
      await type(1, 4, "=OFFSET(B1,F2,0)");
      await type(2, 4, "=SUM(OFFSET(B2,0,0,F2))");
      await type(3, 4, "=INDIRECT(\"B\"&F2)");
      s.check((await shown()) === "60 70 10", `E2:E4 are ${await shown()}`);
      await s.shot("typed");
      await sound(s);
    });

    await h.step("x-moving-2", "They follow the cell that says where", "Type 4 in F2: 30, 120 and 20.", async (s) => {
      await type(1, 5, "4");
      s.check((await shown()) === "30 120 20", `E2:E4 are ${await shown()}`);
      await sound(s);
    });

    await h.step("x-moving-3", "They follow a cell they do not name", "Type 99 in B4: 30, 199 and 99. Then make B5 the formula =B4+1: 100, 269 and 99, and with 9 in B4 10, 89 and 9.", async (s) => {
      await type(3, 1, "99");
      s.check((await shown()) === "30 199 99", `E2:E4 are ${await shown()}`);
      await type(4, 1, "=B4+1");
      s.check((await shown()) === "100 269 99", `E2:E4 are ${await shown()}`);
      await type(3, 1, "9");
      s.check((await shown()) === "10 89 9", `E2:E4 are ${await shown()}`);
      await s.shot("followed");
      await sound(s);
    });
  },
};

export default scenario;
