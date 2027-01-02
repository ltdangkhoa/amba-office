/**
 * Filters and sorts by the colour of a fill and of a text, against the real app, on the synthetic
 * `filter-colors-xlsx` (sheet "Công nợ": Khách, Nợ in the rows 2 to 7; row 3 is yellow by a
 * conditional format). Every check reads the file on disk.
 */
import { menuItem } from "../cellMenu";
import { byTestId, click, clickAt, frames, press, testId, typeInto, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { cellPoint, clickCell, displayed, grid, gridKey, nextVersion, version, viewerRoot } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/Cong-no.xlsx";
/** Sheet "Điểm": Khách, Điểm with traffic lights, under a filter. */
const ICONS = "desk/Diem.xlsx";

const scenario: Scenario = {
  ref: "x-filter-colors",
  title: "Filter and sort by colour, filter by icon",
  async run(h: Harness) {
    const p = await projectWith(h, "Filter colours QA", [["filter-colors-xlsx", FILE], ["filter-icons-xlsx", ICONS]]);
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

    const menuOn = async (row: number, col: number, id: string) => {
      await clickCell(row, col);
      const at = cellPoint(row, col);
      grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: at.x, clientY: at.y, button: 2, buttons: 2 }));
      click(await menuItem(id));
      await frames(2);
    };
    const people = async () => {
      const cells = await displayed({ projectId: p.project.id, path: FILE, sheet: "Công nợ" }, 1, 0, 6, 1);
      return [2, 3, 4, 5, 6, 7].map((r) => cells.get(`A${r}`)?.text).join(" ");
    };

    await h.step("x-filter-colors-3", "Sort by colour", "Right-click B2, Sort…: the order offers the fills and the texts. Choose the fill colour at the bottom: yellow is chosen. Add a level by Nợ, the text colour on top, then Sort: K4 (red), K5, K6 and then the yellow K1, K2, K3. One ⌘Z brings the file back.", async (s) => {
      await menuOn(1, 1, "sort-custom");
      const dialog = await testId("canvas-sort-dialog", document, 8000);
      const pick = async (id: string, value: string) => {
        const select = (await testId(id, dialog)) as HTMLSelectElement;
        select.value = value;
        select.dispatchEvent(new Event("change", { bubbles: true }));
        await frames(2);
      };
      const order = (await testId("canvas-sort-order", dialog)) as HTMLSelectElement;
      await waitFor(() => order.options.length === 6, "the colours in the order", 8000);
      await pick("canvas-sort-order", "fill true");
      const chosen = (level: number) => dialog.querySelector<HTMLElement>(`[data-testid="canvas-sort-color"][data-level="${level}"][aria-pressed="true"]`)?.dataset.color;
      s.check(chosen(0) === "FFFF00", `the first colour is chosen: ${chosen(0)}`);
      click(await testId("canvas-sort-add", dialog));
      await frames(2);
      await pick("canvas-sort-then-col", "1");
      await waitFor(() => (byTestId("canvas-sort-then-order", dialog) as HTMLSelectElement).options.length === 6, "the colours of the level", 8000);
      await pick("canvas-sort-then-order", "text false");
      s.check(chosen(1) === "FF0000", `the red text is chosen: ${chosen(1)}`);
      await s.shot("sort");
      await written("the sort", async () => click(await testId("canvas-sort-ok", dialog)));
      const got = await people();
      s.check(got === "K4 K5 K6 K1 K2 K3", `the rows are ${got}`);
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `the file is sound${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
      await written("undo", () => gridKey("z", { meta: true }));
      s.check(sameBytes(await fileBytes(abs), first), "one undo brings the file back");
    });

    await h.step("x-filter-colors-4", "A note does not lie over the filter", "Write a note on B2 and turn the filter on: its bubble shows. Press the button of Nợ: the list is open and the bubble is gone. Esc: the bubble is back.", async (s) => {
      await menuOn(1, 1, "comment");
      await waitFor(() => byTestId("canvas-note-dialog", root()), "the note", 5000);
      typeInto(byTestId("canvas-note-text", root()) as HTMLInputElement, "Ask again in May");
      await written("the note", async () => click(await testId("canvas-note-save", root())));
      await clickCell(1, 1);
      await written("the filter turned on", () => press("L", { ctrl: true, shift: true }, grid().el));
      await waitFor(() => byTestId("canvas-note-popover", root()), "the bubble", 5000);
      await openList();
      s.check(!byTestId("canvas-note-popover", root()), "no bubble over the list");
      await s.shot("note and filter");
      press("Escape", {}, document.activeElement as HTMLElement);
      await waitFor(() => byTestId("canvas-note-popover", root()), "the bubble again", 5000);
      s.check(!byTestId("canvas-filter-popover", root()), "the list is closed");
    });

    await h.step("x-filter-colors-5", "Filter by icon", "Open Diem.xlsx and press the button of Điểm: three traffic lights are offered, green first. Press green: the rows 4 and 7 stay. Press the button again: green is marked.", async (s) => {
      const icons = () => [...root().querySelectorAll<HTMLElement>('[data-testid="canvas-filter-icon"]')];
      const openIcons = async () => {
        const b = await waitFor(() => root().querySelector<HTMLElement>('[data-testid="canvas-filter-btn"][data-col="1"]'), "the button of Điểm", 8000);
        const r = b.getBoundingClientRect();
        clickAt(r.left + r.width / 2, r.top + r.height / 2);
        await waitFor(() => icons().length > 0, "the icons", 8000);
      };
      const shown = version();
      await openFromTree(ICONS);
      await waitFor(() => version() && version() !== shown, "the other file", 30_000);
      await openIcons();
      const names = icons().map((e) => `${e.dataset.set} ${e.dataset.index}`).join(", ");
      s.check(names === "3TrafficLights1 2, 3TrafficLights1 1, 3TrafficLights1 0", `the icons are ${names}`);
      await s.shot("icons");
      await written("the filter", () => click(icons()[0]));
      const part = (await zipPart(p.abs(ICONS), "xl/worksheets/sheet1.xml")) ?? "";
      const hiddenRows = [...part.matchAll(/<row\b[^>]*>/g)].filter(([tag]) => /\bhidden="(1|true)"/.test(tag)).map(([tag]) => /\br="(\d+)"/.exec(tag)![1]).join(",");
      s.check(hiddenRows === "2,3,5,6", `the hidden rows are ${hiddenRows || "none"}`);
      const v = await officeVerify(p.abs(ICONS));
      s.check(v.problems.length === 0, `the file is sound${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
      s.check(part.includes('<iconFilter iconSet="3TrafficLights1" iconId="2"/>'), "the file keeps the icon");
      await openIcons();
      s.check(icons()[0].getAttribute("aria-pressed") === "true", "green is marked");
      press("Escape", {}, document.activeElement as HTMLElement);
    });
  },
};

export default scenario;
