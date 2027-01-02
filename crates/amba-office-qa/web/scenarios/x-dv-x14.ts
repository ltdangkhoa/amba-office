/**
 * A list validation stored in the worksheet `extLst` (`x14:dataValidations`, what Excel
 * writes for a list on another sheet), against the real app on the synthetic `dropdown-x14-xlsx`
 * (sheet "Nhập", B2:B20 take the values of `Lists!$A$1:$A$5`; a second ext holds an x14
 * data bar and a rule that goes by a cell of `Lists`). The dropdown works like a classic rule, and the save keeps the rule in
 * the extLst (not copied into a classic `<dataValidations>`) with the other ext untouched.
 */
import { decodeTile } from "amba-office-render";
import { frames, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { clickCell, displayed, gridKey, settle, typeAtFocus, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/DropdownX14.xlsx";
const SHEET = "Nhập";
const SHEET_PART = "xl/worksheets/sheet1.xml";

const root = () => viewerRoot() as HTMLElement;
const button = () => root().querySelector<HTMLElement>('[data-testid="canvas-validation-btn"]');
const list = () => root().querySelector<HTMLElement>('[data-testid="canvas-validation-list"]');
const itemTexts = () => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="canvas-validation-item"]')).map((e) => e.textContent?.trim() ?? "");

async function textAt(f: SheetFile, row: number, col: number): Promise<string> {
  return (await displayed(f, row, col, 1, 1)).get(`${String.fromCharCode(65 + col)}${row + 1}`)?.text ?? "";
}

const scenario: Scenario = {
  ref: "x-dv-x14",
  title: "Validation in extLst (x14): dropdown from another sheet, pick, save keeps the rule",
  async run(h: Harness) {
    const p = await projectWith(h, "DV x14 QA", [["dropdown-x14-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };
    const original = await fileBytes(abs);

    const opened = await h.step("x-dv-x14-1", "Ô có danh sách x14 từ sheet khác: hiện ▾ và các giá trị nguồn", "Open DropdownX14.xlsx and click B2 (a list stored in the sheet's extLst, source Lists!A1:A5): the ▾ button shows and its list holds Đỏ, Xanh, Vàng, Tím, Cam. A1 has no rule and no button.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      await clickCell(1, 1);
      const b = await waitFor(() => button(), "the ▾ button of B2", 8000);
      b.click();
      await waitFor(() => list(), "the list of B2", 5000);
      s.check(itemTexts().join("|") === "Đỏ|Xanh|Vàng|Tím|Cam", `the list shows ${itemTexts().join(", ")}`);
      await s.shot("x14-list");
      await gridKey("Escape");
      await frames(2);
      s.check(sameBytes(await fileBytes(abs), original), "Esc leaves the file unchanged");
      await clickCell(0, 0);
      await frames(4);
      s.check(!button(), "A1 has no rule and no button");
    });
    if (!opened) {
      for (const id of ["x-dv-x14-2", "x-dv-x14-3"]) h.skip(id, id, "", "skipped: step x-dv-x14-1 failed");
      return;
    }

    await h.step("x-dv-x14-2", "Chọn một giá trị, lưu: giá trị còn, luật vẫn nằm trong extLst", "Pick Xanh in B2 with ↓ and Enter. The file on disk reads Xanh in B2, the sheet XML still holds the x14 validation (Lists!$A$1:$A$5, B2:B20) and the x14 conditional format, has no classic dataValidations, and the Office verifier finds no problem. Selecting B2 again still offers the list.", async (s) => {
      await clickCell(1, 1);
      const b = await waitFor(() => button(), "the ▾ button of B2", 8000);
      b.click();
      await waitFor(() => list(), "the list of B2", 5000);
      const prev = version();
      await gridKey("ArrowDown");
      await gridKey("Enter");
      await settle(prev, "the picked value");
      s.check((await textAt(f, 1, 1)) === "Xanh", `B2 reads "${await textAt(f, 1, 1)}" in the file`);
      s.check(!sameBytes(await fileBytes(abs), original), "the file differs from the original");
      const xml = (await zipPart(abs, SHEET_PART)) ?? "";
      s.check(/<x14:dataValidations[^>]*>/.test(xml) && xml.includes("Lists!$A$1:$A$5") && xml.includes(">B2:B20<"), "the x14 validation is kept in the extLst");
      s.check(!/<dataValidations[ >]/.test(xml), "no classic dataValidations was written");
      s.check((xml.match(/<x14:dataValidation[ >]/g) ?? []).length === 1, "the rule is not duplicated");
      s.check(xml.includes("{78C0D931-6437-407d-A8EE-F0AAD7539E65}") && xml.includes("<x14:dataBar"), "the x14 conditional format ext is kept");
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
      await clickCell(3, 1);
      await frames(4);
      await clickCell(1, 1);
      await waitFor(() => button(), "the ▾ button of B2 after the save", 8000);
      s.check((await textAt(f, 1, 1)) === "Xanh", "B2 still reads Xanh");
      await s.shot("x14-saved");
    });

    await h.step("x-dv-x14-3", "A colour by a cell of another sheet, kept in the extLst", "B2 reads Xanh as Lists!A2 does, so the rule of the extLst makes it green. Type Lam into Lists!A2 and go back: B2 is not green any more.", async (s) => {
      const fill = async () => {
        const tile = decodeTile(await host().tile({ projectId: p.project.id, path: FILE, sheet: SHEET }, { row: 1, col: 1, rows: 1, cols: 1 }, "en"));
        const c = tile.cells.find((x) => x.row === 1 && x.col === 1);
        const color = c ? tile.styles[c.style]?.fill : null;
        return color ? (color >>> 8).toString(16).padStart(6, "0").toUpperCase() : "-";
      };
      const go = async (name: string) => {
        const tab = [...root().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')].find((t) => t.dataset.sheet === name);
        (tab as HTMLElement).click();
        await frames(15);
      };
      s.check((await fill()) === "92D050", `B2 is ${await fill()}`);
      await s.shot("green");
      await go("Lists");
      const prev = version();
      await clickCell(1, 0);
      await typeAtFocus("Lam");
      await gridKey("Enter");
      await settle(prev, "Lam");
      await go(SHEET);
      s.check((await fill()) === "-", `B2 is ${await fill()} after the edit`);
      await s.shot("plain");
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `the file is sound${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
    });
  },
};

export default scenario;
