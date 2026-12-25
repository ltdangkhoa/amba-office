/**
 * A legacy `.ods` opens in the canvas grid, read-only, against the real app
 * on a synthetic book (`ods-values`: sheets `Số liệu` and
 * `Ghi chú`, B2 = 2.500). Per format: the file opens with the banner and the grid's cells; typing
 * shows the "Save as .xlsx" prompt, opens no editor and leaves the file bytes alone; a click on
 * the banner button writes `<name>.xlsx`, opens it on the same sheet and cell, editable; a cell
 * typed there is saved and ⌘Z restores it. The source file's bytes never change.
 */
import { byTestId, click, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, fileExists, openFromTree, projectWith, sameBytes } from "../files";
import { a1, clickCell, displayed, grid, gridKey, settle, version, type SheetFile } from "../grid";
import type { Harness } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FORMATS = [
  { ext: "ods", rel: "desk/Values.ods", kind: "ods-values" },
] as const;

/** Open tabs keep their previews mounted, stacked: the ones on top are the file on screen. */
function onTop(sel: string): HTMLElement[] {
  return Array.from(document.querySelectorAll<HTMLElement>(sel)).filter((e) => {
    const r = e.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && e.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2));
  });
}
const tabs = () => onTop("[data-testid='sheet-tab']").map((e) => e.textContent?.trim() ?? "");
const banner = () => onTop("[data-testid='canvas-legacy-banner']")[0];
const prompts = { has: (text: string) => host().texts("canvas_legacy_save_as").includes(text) };
/** The notice over the grid on screen (it does not take pointer events, so it is found through its scroller). */
const notice = () => (onTop("[data-testid='canvas-scroller']")[0]?.closest(".canvas-body")?.querySelector("[data-testid='canvas-notice']")?.textContent ?? "").trim();

const scenario: Scenario = {
  ref: "x-legacy-canvas",
  title: ".xls and .ods in the canvas grid: read-only, save as .xlsx, edit and undo there",
  async run(h: Harness) {
    const p = await projectWith(h, "Legacy canvas QA", FORMATS.map((f) => [f.kind, f.rel]));

    for (const f of FORMATS) {
      const base = f.rel.replace(/\.\w+$/, "");
      const file: SheetFile = { projectId: p.project.id, path: f.rel, sheet: "Số liệu" };
      let before: Uint8Array = new Uint8Array();

      await h.step(`x-legacy-${f.ext}-1`, `Mở Values.${f.ext} trong canvas`, `Bấm Values.${f.ext} trong cây file: bảng canvas hiện (không phải bảng cổ điển), 2 tab "Số liệu" và "Ghi chú", dải chỉ-xem có nút "Lưu thành .xlsx để sửa"; ô B2 hiện 2.500.`, async (s) => {
        before = await fileBytes(p.abs(f.rel));
        await openFromTree(f.rel);
        await waitFor(() => (tabs().includes("Số liệu") && banner() ? true : null), "the canvas grid and its banner", 20_000);
        await sleep(300);
        s.check(JSON.stringify(tabs()) === JSON.stringify(["Số liệu", "Ghi chú"]), `sheet tabs: ${tabs().join(" | ")}`);
        s.check(!!onTop("[data-testid='canvas-legacy-save-as']")[0], "the banner has the save-as button");
        s.check(onTop(".spreadsheet-viewer").length === 0, "the classic grid is not shown");
        const b2 = await waitFor(() => grid().cellAt?.(1, 1)?.cell.text || null, "B2 painted", 8000);
        s.check(/^2[.,]500$/.test(b2), `B2 shows ${b2}`);
        s.check((await displayed(file, 0, 0, 4, 3)).get("A4")?.text === "Gộp", "the host serves A4 = Gộp");
        await s.shot(`opened-${f.ext}`);
      });

      await h.step(`x-legacy-${f.ext}-2`, `Gõ vào ô của Values.${f.ext}: hiện lời nhắc, file không đổi`, `Bấm ô B2 rồi gõ chữ "x", bấm F2, Delete, ⌘V: mỗi lần hiện dòng nhắc "Lưu thành .xlsx để sửa", không mở ô sửa, B2 vẫn 2.500, file ${f.ext} không đổi byte.`, async (s) => {
        await clickCell(1, 1);
        for (const [key, mods] of [["x", {}], ["F2", {}], ["Delete", {}], ["v", { meta: true }]] as const) {
          await waitFor(() => !notice() || null, "the previous notice to clear", 6000).catch(() => {});
          await gridKey(key, mods);
          await waitFor(() => (prompts.has(notice()) ? true : null), `the prompt after ${key}`, 3000).catch(() => {});
          s.check(prompts.has(notice()), `after ${key} the notice reads: ${notice()}`);
          s.check(!byTestId("canvas-cell-editor"), `no cell editor after ${key}`);
        }
        s.check(/^2[.,]500$/.test(grid().cellAt?.(1, 1)?.cell.text ?? ""), "B2 still shows 2.500");
        s.check(sameBytes(before, await fileBytes(p.abs(f.rel))), `the .${f.ext} is unchanged`);
      });

      await h.step(`x-legacy-${f.ext}-3`, `Lưu Values.${f.ext} thành .xlsx từ dải chỉ-xem`, `Chọn tab "Ghi chú", bấm ô C3 rồi bấm nút "Lưu thành .xlsx để sửa": Values.xlsx xuất hiện cạnh file, mở ra trong canvas đúng tab "Ghi chú" và ô C3, không còn dải chỉ-xem; file ${f.ext} không đổi byte.`, async (s) => {
        click(await waitFor(() => onTop("[data-testid='sheet-tab']").find((e) => e.textContent?.trim() === "Ghi chú"), "the Ghi chú tab", 5000));
        await sleep(400);
        await clickCell(2, 2);
        await host().willSave(`${base}.xlsx`);
        click(await waitFor(() => onTop("[data-testid='canvas-legacy-save-as']")[0], "the banner's save-as button", 5000));
        await waitFor(() => (tabs().includes("Số liệu") && !banner() ? true : null), "the .xlsx in the canvas grid", 20_000);
        await sleep(400);
        s.check(await fileExists(p.abs(`${base}.xlsx`)), `${base}.xlsx was written`);
        s.check(sameBytes(before, await fileBytes(p.abs(f.rel))), `the .${f.ext} is unchanged`);
        const g = grid();
        s.check(g.sheet?.() === "Ghi chú", `the sheet shown is ${g.sheet?.()}`);
        s.check(g.active.value.row === 2 && g.active.value.col === 2, `the selection is ${a1(g.active.value.row, g.active.value.col)}`);
        await s.shot(`saved-${f.ext}`);
      });

      await h.step(`x-legacy-${f.ext}-4`, `Sửa một ô trong Values.xlsx rồi hoàn tác`, `Trong Values.xlsx gõ "Kiểm tra" vào ô E5: ô hiện chữ đó và file lưu; ⌘Z đưa về ô trống. Gõ chữ không còn hiện lời nhắc.`, async (s) => {
        await clickCell(4, 4);
        const prev = version();
        press("K", {}, grid().el);
        const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
        ed.value = "Kiểm tra";
        ed.dispatchEvent(new Event("input", { bubbles: true }));
        await sleep(100);
        press("Enter", {}, ed);
        await settle(prev, "typing into E5");
        s.check(grid().cellAt?.(4, 4)?.cell.text === "Kiểm tra", `E5 shows ${grid().cellAt?.(4, 4)?.cell.text}`);
        s.check(!prompts.has(notice()), "no save-as prompt in the .xlsx");
        const after = version();
        await gridKey("z", { meta: true });
        await settle(after, "undo");
        await waitFor(() => (!grid().cellAt?.(4, 4)?.cell.text ? true : null), "E5 to be empty again", 6000).catch(() => {});
        s.check(!grid().cellAt?.(4, 4)?.cell.text, `E5 after undo: ${grid().cellAt?.(4, 4)?.cell.text ?? ""}`);
        s.check(sameBytes(before, await fileBytes(p.abs(f.rel))), `the .${f.ext} is still unchanged`);
        await s.shot(`edited-${f.ext}`);
      });
    }
  },
};

export default scenario;
