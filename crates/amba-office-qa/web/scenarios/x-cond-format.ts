/**
 * Conditional formats made, changed, moved and taken away from the toolbar, against the real app, on the
 * synthetic `filter-colors-xlsx` (sheet "Công nợ": B2:B7 = 10, 60, 20, 30, 40, 45; the cells B2 and B4 are
 * yellow, and a rule makes what is over 50 yellow). Every check reads the file on disk or the tile that the
 * grid paints.
 */
import { decodeTile } from "amba-office-render";
import { click, frames, testId, typeInto, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { clickCell, dragCells, gridKey, nextVersion, pickControl, version, viewerRoot } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/Cong-no.xlsx";
const YELLOW = "FFFF00";
const RED = "FFC7CE";

const scenario: Scenario = {
  ref: "x-cond-format",
  title: "Conditional formatting",
  async run(h: Harness) {
    const p = await projectWith(h, "Conditional formats QA", [["filter-colors-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const root = () => viewerRoot() as HTMLElement;
    const part = (id: string) => testId(`canvas-cf-${id}`, root(), 8000);
    const input = async (id: string) => (await part(id)) as HTMLInputElement;
    let writes = 0;
    const written = async (what: string, act: () => unknown) => {
      const before = version();
      await act();
      await nextVersion(before, what, 20_000);
      writes++;
      await frames(3);
    };
    const gone = () => waitFor(() => !root().querySelector('[data-testid="canvas-cf-dialog"]'), "the dialog to close", 8000);
    const rules = () => [...root().querySelectorAll<HTMLElement>('[data-testid="canvas-cf-rule"]')];
    const ruleCount = (n: number) => waitFor(() => rules().length === n, `${n} rules in the list`, 8000);
    const inRule = (i: number, id: string) =>
      waitFor(() => {
        const b = rules()[i]?.querySelector<HTMLButtonElement>(`[data-testid="canvas-cf-${id}"]`);
        return b && !b.disabled ? b : null;
      }, `${id} of rule ${i + 1}`, 8000);
    const painted = async () => decodeTile(await host().tile({ projectId: p.project.id, path: FILE, sheet: "Công nợ" }, { row: 1, col: 1, rows: 6, cols: 1 }, "en"));
    /** The fills of B2 to B7. */
    const fills = async () => {
      const tile = await painted();
      return [0, 1, 2, 3, 4, 5]
        .map((i) => {
          const c = tile.cells.find((x) => x.row === i + 1 && x.col === 1);
          const fill = c ? tile.styles[c.style]?.fill : null;
          return fill ? (fill >>> 8).toString(16).padStart(6, "0").toUpperCase() : "-";
        })
        .join(" ");
    };
    const sees = async (s: StepContext, want: string, what: string) => {
      const got = await fills();
      s.check(got === want, `${what}: B2 to B7 are ${got}`);
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `${what}: the file is sound${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
    };
    let first: Uint8Array;

    await h.step("x-cond-format-1", "A rule by value", "Open Cong-no.xlsx, select B2:B7, take Conditional formatting, By value: greater than 35. OK waits for the value. B3, B6 and B7 turn red: the new rule counts before the yellow one.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 30_000);
      first = await fileBytes(abs);
      await sees(s, `${YELLOW} ${YELLOW} ${YELLOW} - - -`, "as opened");
      await clickCell(1, 1);
      await dragCells(1, 1, 6, 1);
      await pickControl("condFormat", "form:value");
      s.check((await input("range")).value === "B2:B7", `the form is for ${(await input("range")).value}`);
      s.check(((await part("ok")) as HTMLButtonElement).disabled, "OK waits for the value");
      typeInto(await input("a"), "35");
      await frames(2);
      await s.shot("form");
      await written("the rule", async () => click(await part("ok")));
      await gone();
      await sees(s, `${YELLOW} ${RED} ${YELLOW} - ${RED} ${RED}`, "over 35");
    });

    await h.step("x-cond-format-2", "The rules of the sheet", "Take Manage rules: both are there, the new one first. Move it down: B3 is yellow again. Change it to 25: B5 turns red too. Give it the range zz: nothing is written and the form stays.", async (s) => {
      await pickControl("condFormat", "manage");
      await ruleCount(2);
      s.check(rules()[0].textContent!.includes("35") && rules()[1].textContent!.includes("50"), `the rules are ${rules().map((e) => e.textContent).join(" | ")}`);
      await s.shot("rules");
      await written("the order", async () => click(await inRule(0, "down")));
      await waitFor(() => rules()[1]?.textContent?.includes("35"), "the new order in the list", 8000);
      await sees(s, `${YELLOW} ${YELLOW} ${YELLOW} - ${RED} ${RED}`, "moved down");
      click(await inRule(1, "edit"));
      const range = await input("range");
      typeInto(range, "zz");
      await frames(2);
      const before = version();
      click(await part("ok"));
      await frames(20);
      s.check(version() === before && !!root().querySelector('[data-testid="canvas-cf-form"]'), "a range that is none writes nothing and leaves the form open");
      typeInto(await input("range"), "B2:B7");
      typeInto(await input("a"), "25");
      await frames(2);
      await written("the changed rule", async () => click(await part("ok")));
      await waitFor(() => rules()[1]?.textContent?.includes("25"), "the changed rule in the list", 8000);
      await sees(s, `${YELLOW} ${YELLOW} ${YELLOW} ${RED} ${RED} ${RED}`, "over 25");
      await written("the deletion", async () => click(await inRule(0, "delete")));
      await ruleCount(1);
      await sees(s, `${YELLOW} ${RED} ${YELLOW} ${RED} ${RED} ${RED}`, "without the yellow rule");
      click(await part("close"));
      await gone();
    });

    await h.step("x-cond-format-3", "Scale, bars and icons at once, clear and undo", "Take a colour scale, data bars and icons: each is there at once. Clear the sheet's rules. Press ⌘Z until the file is as it was.", async (s) => {
      await dragCells(1, 1, 6, 1);
      for (const [type, tag] of [["scale", "colorScale"], ["bar", "dataBar"], ["icons", "iconSet"]]) {
        await written(type, () => pickControl("condFormat", `add:${type}`));
        s.check(((await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "").includes(`type="${tag}"`), `the file has the ${tag}`);
      }
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `the file is sound${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
      const cells = (await painted()).cells;
      s.check(cells.length === 6 && cells.every((c) => c.bar?.kind === "dataBar" && c.graphic?.kind === "icon"), "every cell has its bar and its icon");
      await sees(s, "F8696B 63BE7B FB9D75 FED17F E0E282 C1D980", "the scale before the red rule");
      await s.shot("all three");
      await written("the clearing", () => pickControl("condFormat", "clear:sheet"));
      s.check(!((await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "").includes("conditionalFormatting"), "no rule is left");
      await sees(s, `${YELLOW} - ${YELLOW} - - -`, "cleared");
      for (let i = writes; i > 0; i--) await written(`undo ${i}`, () => gridKey("z", { meta: true }));
      s.check(sameBytes(await fileBytes(abs), first), "the file is as it was opened");
    });
  },
};

export default scenario;
