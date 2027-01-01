/**
 * Filters by the colour of a fill and of a text, against the real app, on the synthetic
 * `filter-colors-xlsx` (sheet "Công nợ": Khách, Nợ in the rows 2 to 7; row 3 is yellow by a
 * conditional format). Every check reads the file on disk.
 */
import { click, clickAt, frames, press, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { clickCell, grid, gridKey, nextVersion, version, viewerRoot } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/Cong-no.xlsx";

const scenario: Scenario = {
  ref: "x-filter-colors",
  title: "Filter by colour",
  async run(h: Harness) {
    const p = await projectWith(h, "Filter colours QA", [["filter-colors-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const root = () => viewerRoot() as HTMLElement;
    const xml = async () => (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
    const hidden = async () =>
      [...(await xml()).matchAll(/<row\b[^>]*>/g)]
        .filter(([tag]) => /\bhidden="(1|true)"/.test(tag))
        .map(([tag]) => /\br="(\d+)"/.exec(tag)![1])
        .join(",");
    const written = async (what: string, act: () => unknown) => {
      const before = version();
      await act();
      await nextVersion(before, what, 20_000);
      await frames(3);
    };
    const swatches = () => [...root().querySelectorAll<HTMLElement>('[data-testid="canvas-filter-color"]')];
    const names = () => swatches().map((e) => `${e.dataset.cell === "true" ? "fill" : "text"} ${e.dataset.color}`).join(", ");
    const swatch = (color: string) => waitFor(() => swatches().find((e) => e.dataset.color === color), `${color} in the list`, 8000);
    const openList = async () => {
      const b = await waitFor(() => root().querySelector<HTMLElement>('[data-testid="canvas-filter-btn"][data-col="1"]'), "the button of Nợ", 8000);
      const r = b.getBoundingClientRect();
      clickAt(r.left + r.width / 2, r.top + r.height / 2);
      await swatch("FFFF00");
    };
    const sees = async (s: StepContext, want: string, what: string) => {
      const got = await hidden();
      s.check(got === want, `${what}: the hidden rows are ${got || "none"}`);
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `${what}: the file is sound${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
    };
    let first: Uint8Array;

    await h.step("x-filter-colors-1", "By the fill", "Open Cong-no.xlsx, press Ctrl+Shift+L, press the button of Nợ: yellow and no fill, red and automatic are offered. Press yellow: the rows 2, 3 and 4 stay, row 3 by its conditional format.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 30_000);
      first = await fileBytes(abs);
      await clickCell(2, 1);
      await written("the filter turned on", () => press("L", { ctrl: true, shift: true }, grid().el));
      await openList();
      s.check(names() === "fill FFFF00, fill none, text none, text FF0000", `the colours are ${names()}`);
      await s.shot("colours");
      await written("the filter", async () => click(await swatch("FFFF00")));
      await sees(s, "5,6,7", "yellow");
      s.check(/<colorFilter dxfId="\d+"\/>/.test(await xml()), "the file keeps the colour");
    });

    await h.step("x-filter-colors-2", "By the text, and undo", "Press the button again: yellow is marked. Press red: row 5 alone stays. Press ⌘Z until the file is as it was.", async (s) => {
      await openList();
      s.check((await swatch("FFFF00")).getAttribute("aria-pressed") === "true", "yellow is marked");
      await written("the filter", async () => click(await swatch("FF0000")));
      await sees(s, "2,3,4,6,7", "red");
      for (let i = 0; i < 3; i++) await written(`undo ${i + 1}`, () => gridKey("z", { meta: true }));
      s.check(sameBytes(await fileBytes(abs), first), "the file is as it was opened");
    });
  },
};

export default scenario;
