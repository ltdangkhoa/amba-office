/**
 * Editing cells by hand, against the real app on the synthetic `parity2-xlsx` (sheet `Dữ liệu`: A1:A6 =
 * 1..6, B1:B6 = 10..60, C1 = SUM(A1:A6), C2 = A3*2, D1 = A4, the merge E2:F2, J1:J6 = 1..6, K
 * and L empty, a table on H10:I12):
 *
 * - a paste of values only ends a cut (the source stays, the marching ants go);
 * - a double-click on the fill handle fills down as far as the data beside it (left, else right);
 * - dragging the fill handle or a selection past the grid's edge scrolls it, faster further out;
 * - AutoFit (double-click on a column border) of an empty column, widened or hidden, sets the
 *   sheet's default width;
 * - Insert / Delete cells with a shift (⌘⇧= / ⌘-, the cell menu's "Insert cells…" / "Delete
 *   cells…"), formulas following; a table or a merge the shift would cut refuses with a warning
 *   and the file stays as it was; "Entire row" through the same dialog.
 *
 * Every step undoes its own writes and compares the file's bytes with how the step found them.
 */
import { menuItem } from "../cellMenu";
import { byTestId, click, drag, frames, press, sleep, testId, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import { cellPoint, clickCell, colEdgeX, displayed, dragCells, grid, gridKey, headerY, selection, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import { typeCell } from "../xls";
import type { Scenario } from "../scenario";

const FILE = "desk/Parity2.xlsx";
const SHEET = "Dữ liệu";
const K = 10;
const L = 11;

const notice = () => byTestId("canvas-notice", viewerRoot() as HTMLElement)?.textContent?.trim() ?? "";
/** Whether the notice shows one of `want` (English or Vietnamese). */
const shows = (want: string[]) => want.some((w) => notice().includes(w));
/** The notice `key` for two cells. */
const twoCells = (key: string) => host().texts(key).map((w) => w.replace("{count}", "2"));
const ants = () => byTestId("canvas-cut-ants", viewerRoot() as HTMLElement);

/** A pointer event as the grid gets it from the mouse. */
function pointer(type: string, target: EventTarget, x: number, y: number, buttons = 1) {
  target.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons, pointerId: 1, pointerType: "mouse", isPrimary: true }));
}

/** ⌘V (or ⌘⇧V) with `text` on the clipboard: the key, then the native `paste` event. */
function paste(text: string, valuesOnly: boolean) {
  const g = grid();
  g.el.focus({ preventScroll: true });
  if (valuesOnly) press("v", { meta: true, shift: true }, g.el);
  const data = new DataTransfer();
  data.setData("text/plain", text);
  g.el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
}

/** A double-click on the canvas at client (x, y) (a column border in the header). */
function dblclickAt(x: number, y: number) {
  grid().el.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, detail: 2 }));
}

/** Right-clicks cell (row, col) and clicks the menu item `id` (inside its submenu). */
async function cellMenu(row: number, col: number, id: string) {
  const pt = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: pt.x, clientY: pt.y, button: 2, buttons: 2 }));
  click(await menuItem(id));
  await frames(2);
}

/** The Insert / Delete dialog: the option checked when it opened, then `choice` picked and OK. */
async function answerStructure(choice: string): Promise<string> {
  const dlg = await testId("canvas-structure-dialog", viewerRoot(), 4000);
  const first = dlg.querySelector<HTMLInputElement>("input:checked")?.dataset.testid?.replace("canvas-structure-", "") ?? "";
  const radio = byTestId(`canvas-structure-${choice}`, dlg) as HTMLInputElement | null;
  if (!radio) throw new Error(`the dialog has no option ${choice}`);
  click(radio);
  await frames(2);
  if (!radio.checked) throw new Error(`the option ${choice} did not check`);
  click(byTestId("canvas-structure-ok", dlg)!);
  await waitFor(() => !byTestId("canvas-structure-dialog", viewerRoot()), "the dialog to close", 3000);
  return first;
}

/** The last row of `col` the grid shows now (rows off screen have no box). */
function lastVisibleRow(col: number): number {
  const g = grid();
  const geo = g.geometry.value!;
  let last = 0;
  for (let r = 0; r < 2000; r++) {
    if (geo.boxes({ firstRow: r, lastRow: r, firstCol: col, lastCol: col }, g.view.value).length) last = r;
    else if (r > last + 1) break;
  }
  return last;
}

/** How far the grid scrolls in `ms` while the pointer is held at (x, y) during a drag. */
async function scrolledWhileHeld(x: number, y: number, ms: number, axis: "top" | "left"): Promise<number> {
  const v = () => (axis === "top" ? grid().view.value.scrollTop : grid().view.value.scrollLeft);
  pointer("pointermove", window, x, y);
  await sleep(60);
  const from = v();
  await sleep(ms);
  return v() - from;
}

const scenario: Scenario = {
  ref: "x-parity-2",
  title: "Paste values ends a cut, fill handle double-click and autoscroll, AutoFit of empty columns, Insert / Delete cells with a shift",
  async run(h: Harness) {
    const p = await projectWith(h, "Parity 2 QA", [["parity2-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };
    const cells = () => displayed(f, 0, 0, 14, 14);
    const text = async (at: string) => (await cells()).get(at)?.text ?? "";
    const formula = async (at: string) => (await cells()).get(at)?.formula ?? "";
    const colSize = (col: number) => grid().geometry.value!.cols.size(col);
    const defaultCol = () => grid().geometry.value!.cols.defaultSize;

    /** One write: waits until it landed. */
    async function wrote(what: string, act: () => Promise<void> | void) {
      const prev = version();
      await act();
      await settle(prev, what);
    }

    /** ⌘Z `n` times, then the file must equal `before` byte for byte. */
    async function undoTo(s: StepContext, n: number, before: Uint8Array) {
      for (let i = 0; i < n; i++) await wrote(`⌘Z ${i + 1}`, () => gridKey("z", { meta: true }));
      await sleep(300);
      s.check(sameBytes(await fileBytes(abs), before), `${n} × ⌘Z give back the file byte for byte`);
    }

    const opened = await h.step("xp2-1", "Dán giá trị kết thúc cắt", "Chọn A1, ⌘X (viền chạy quanh A1). Chọn G1, ⌘⇧V. G1 = 1, A1 vẫn còn 1, viền cắt biến mất; ⌘V sau đó vào H1 dán bản sao, không chuyển ô.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => (grid().sheet?.() === SHEET ? version() : null), "the sheet layout", 20_000);
      const before = await fileBytes(abs);
      await clickCell(0, 0);
      await gridKey("x", { meta: true });
      await waitFor(() => ants(), "the marching ants around A1", 3000);
      // G1 and H1: empty and inside the default viewport (M and N are off screen).
      await clickCell(0, 6);
      await wrote("paste values", () => paste("1", true));
      s.check((await text("G1")) === "1", `G1 = ${await text("G1")}`);
      s.check((await text("A1")) === "1", `A1 keeps 1 (${await text("A1")})`);
      await waitFor(() => !ants(), "the marching ants to go", 3000).catch(() => null);
      s.check(!ants(), "the cut mark is gone");
      await clickCell(0, 7);
      await wrote("paste", () => paste("1", false));
      s.check((await text("H1")) === "1" && (await text("A1")) === "1", `⌘V copies: H1 = ${await text("H1")}, A1 = ${await text("A1")}`);
      await s.shot("pasted");
      await undoTo(s, 2, before);
    });
    if (!opened) {
      for (const id of ["xp2-2", "xp2-3", "xp2-4", "xp2-5", "xp2-6", "xp2-7", "xp2-8"]) h.skip(id, id, "", "skipped: step xp2-1 failed");
      return;
    }

    await h.step("xp2-2", "Bấm đúp tay nắm điền", "Gõ =J1*10 vào K1, chọn K1, bấm đúp tay nắm điền: K1:K6 được điền (tới hàng cuối dữ liệu liền kề của cột J bên trái). Hoàn tác bỏ cả vùng. Xóa J1:J6, gõ 1..3 vào L1:L3, bấm đúp lại trên K1: K1:K3 (cột bên phải).", async (s) => {
      const before = await fileBytes(abs);
      const fillDown = async (what: string) => {
        await clickCell(0, K);
        await sleep(300);
        const handle = await testId("canvas-fill-handle", viewerRoot(), 3000);
        await wrote(what, () => {
          handle.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, composed: true, detail: 2 }));
        });
      };
      await typeCell(0, K, "=J1*10");
      await fillDown("fill down beside J");
      s.check((await formula("K6")) === "J6*10" && (await text("K6")) === "60", `K6 = ${await formula("K6")} → ${await text("K6")}`);
      s.check((await formula("K7")) === "", `K7 stays empty (${await formula("K7")})`);
      await wrote("undo the fill", () => gridKey("z", { meta: true }));
      s.check((await formula("K2")) === "" && (await formula("K1")) === "J1*10", "⌘Z takes back K2:K6 at once, K1 stays");
      await dragCells(0, 9, 5, 9);
      await wrote("clear J1:J6", () => gridKey("Delete"));
      for (let r = 0; r < 3; r++) await typeCell(r, L, String(r + 1));
      await fillDown("fill down beside L");
      s.check((await formula("K3")) === "J3*10", `K3 = ${await formula("K3")}`);
      s.check((await formula("K4")) === "", `K4 stays empty (${await formula("K4")})`);
      await s.shot("right");
      await undoTo(s, 6, before);
    });

    await h.step("xp2-3", "Tự cuộn khi kéo tay nắm điền", "Chọn K1, kéo tay nắm điền xuống quá mép dưới lưới và giữ: lưới tự cuộn xuống, càng xa mép càng nhanh; thả ra: vùng điền tới hàng đang chỉ. Kéo vùng chọn quá mép phải: tự cuộn sang phải.", async (s) => {
      const before = await fileBytes(abs);
      grid().scrollTo?.(0, 0);
      await frames(3);
      await typeCell(0, K, "=J1*10");
      await clickCell(0, K);
      await sleep(300);
      const shownBefore = lastVisibleRow(K);
      const handle = await testId("canvas-fill-handle", viewerRoot(), 3000);
      const hr = handle.getBoundingClientRect();
      const box = grid().el.getBoundingClientRect();
      const x = hr.left + hr.width / 2;
      pointer("pointerdown", handle, x, hr.top + hr.height / 2);
      let released = false;
      try {
        // The sheet's scroll room is finite (its used rows plus a pad), so each speed is measured
        // from the top over a short hold: a long fast hold would only meet the end of the room.
        const near = await scrolledWhileHeld(x, box.bottom + 10, 200, "top");
        grid().scrollTo?.(0, 0);
        const far = await scrolledWhileHeld(x, box.bottom + 40, 200, "top");
        s.check(near > 0, `held past the bottom edge the grid scrolls down (${near}px in 200 ms)`);
        s.check(far > near, `further past the edge it scrolls faster (${far}px vs ${near}px)`);
        await s.shot("fill-scrolling");
        const prev = version();
        pointer("pointermove", window, x, box.bottom - 5);
        await frames(2);
        pointer("pointerup", window, x, box.bottom - 5, 0);
        released = true;
        await settle(prev, "the fill");
      } finally {
        if (!released) pointer("pointerup", window, x, box.bottom - 5, 0);
      }
      const filled = selection();
      s.check(filled.firstRow === 0 && filled.lastRow > shownBefore, `the fill reached row ${filled.lastRow + 1}, past the rows shown before the drag (${shownBefore + 1})`);
      await undoTo(s, 2, before);

      grid().scrollTo?.(0, 0);
      await frames(3);
      await clickCell(0, 0);
      const a = cellPoint(0, 0);
      const right = grid().el.getBoundingClientRect().right;
      pointer("pointerdown", grid().el, a.x, a.y);
      pointer("mousedown", grid().el, a.x, a.y);
      try {
        const moved = await scrolledWhileHeld(right + 60, a.y, 500, "left");
        s.check(moved > 0, `a selection held past the right edge scrolls right (${moved}px in 500 ms)`);
      } finally {
        pointer("pointerup", window, right - 5, a.y, 0);
        pointer("mouseup", grid().el, right - 5, a.y, 0);
      }
      await frames(2);
      s.check(selection().lastCol > 0 && selection().firstRow === 0, `the selection grew to column ${selection().lastCol + 1}`);
      s.check(sameBytes(await fileBytes(abs), before), "selecting wrote nothing");
      grid().scrollTo?.(0, 0);
      await frames(3);
    });

    await h.step("xp2-4", "Bấm đúp mép cột trống", "Kéo cột K rộng 200 px (trống). Bấm đúp mép phải tiêu đề K: K về độ rộng mặc định. Ẩn cột L (trống), bấm đúp đường kép: L hiện lại với độ rộng mặc định.", async (s) => {
      const before = await fileBytes(abs);
      const z = () => grid().zoom?.value ?? 1;
      // K widened to 200 px must stay inside the grid: scroll so column F comes first.
      grid().scrollTo?.(grid().geometry.value!.cols.offset(5), 0);
      await frames(3);
      const x0 = colEdgeX(K);
      await wrote("widen K", () => drag(grid().el, x0, headerY(), x0 + (200 - colSize(K)) * z(), headerY(), 4));
      s.check(Math.abs(colSize(K) - 200) <= 4, `K is ${colSize(K)}px wide`);
      await wrote("AutoFit K", () => dblclickAt(colEdgeX(K), headerY()));
      s.check(Math.abs(colSize(K) - defaultCol()) <= 1, `AutoFit of the empty K gives the default width (${colSize(K)}px, default ${defaultCol()}px)`);
      const xl = colEdgeX(L);
      await wrote("hide L", () => drag(grid().el, xl, headerY(), xl - (colSize(L) + 8) * z(), headerY(), 4));
      s.check(colSize(L) === 0, `L is hidden (${colSize(L)}px)`);
      await wrote("AutoFit hidden L", () => dblclickAt(colEdgeX(K) + 1, headerY()));
      s.check(Math.abs(colSize(L) - defaultCol()) <= 1, `L is shown again at the default width (${colSize(L)}px)`);
      s.check(Math.abs(colSize(K) - defaultCol()) <= 1, `K keeps the default width (${colSize(K)}px)`);
      await s.shot("autofit");
      await undoTo(s, 4, before);
      grid().scrollTo?.(0, 0);
      await frames(3);
    });

    await h.step("xp2-5", "Chèn ô dời xuống", "Chọn A3:A4, ⌘⇧=: hộp thoại mở, chọn \"Dời ô xuống dưới\", OK. A5 = 3, A3:A4 trống, B3 = 30 (không đổi); C1 = =SUM(A1:A8), C2 = =A5*2, D1 = =A6. Hoàn tác trả lại như cũ.", async (s) => {
      const before = await fileBytes(abs);
      await dragCells(2, 0, 3, 0);
      await gridKey("=", { meta: true, shift: true });
      let first = "";
      await wrote("insert cells", async () => {
        first = await answerStructure("shift-down");
      });
      s.check(first === "shift-right", `a selection taller than wide starts on "shift cells right" (${first})`);
      const t = await cells();
      s.check(t.get("A5")?.text === "3" && t.get("A6")?.text === "4", `A5 = ${t.get("A5")?.text}, A6 = ${t.get("A6")?.text}`);
      s.check(!t.get("A3")?.text && !t.get("A4")?.text, "A3:A4 are empty");
      s.check(t.get("B3")?.text === "30", `B3 stays 30 (${t.get("B3")?.text})`);
      s.check(t.get("C1")?.formula === "SUM(A1:A8)", `C1 = ${t.get("C1")?.formula}`);
      s.check(t.get("C2")?.formula === "A5*2", `C2 = ${t.get("C2")?.formula}`);
      s.check(t.get("D1")?.formula === "A6", `D1 = ${t.get("D1")?.formula}`);
      s.check(shows(twoCells("canvas_cells_inserted")), `the notice reads "${notice()}"`);
      await s.shot("inserted");
      await undoTo(s, 1, before);
    });

    await h.step("xp2-6", "Xóa ô dời sang trái", "Chọn B2:B3, chuột phải ▸ Xóa ▸ \"Xóa ô…\", chọn \"Dời ô sang trái\", OK: C2 cũ sang B2, hàng 1 và 4 không đổi.", async (s) => {
      const before = await fileBytes(abs);
      await dragCells(1, 1, 2, 1);
      await cellMenu(1, 1, "delete-cells");
      await wrote("delete cells", async () => {
        await answerStructure("shift-left");
      });
      const t = await cells();
      s.check(t.get("B2")?.formula === "A3*2", `B2 holds the old C2 (${t.get("B2")?.formula})`);
      s.check(!t.get("C2")?.text && !t.get("B3")?.text, "C2 and B3 are empty");
      s.check(t.get("B1")?.text === "10" && t.get("C1")?.formula === "SUM(A1:A6)" && t.get("B4")?.text === "40", "rows 1 and 4 are unchanged");
      s.check(shows(twoCells("canvas_cells_deleted")), `the notice reads "${notice()}"`);
      await undoTo(s, 1, before);
    });

    await h.step("xp2-7", "Từ chối khi cắt bảng/ô gộp", "Chọn H11 (trong bảng), ⌘⇧=, \"Dời ô xuống dưới\", OK: thông báo \"Không thể dời ô trong bảng…\", file không đổi. Chọn E1 (trên ô gộp E2:F2), ⌘-, \"Dời ô lên trên\", OK: thông báo về ô đã gộp, file không đổi.", async (s) => {
      const before = await fileBytes(abs);
      for (const [row, col, key, choice, refusal] of [
        [10, 7, "=", "shift-down", "canvas_shift_refused_table"],
        [0, 4, "-", "shift-up", "canvas_shift_refused_merge"],
      ] as const) {
        await clickCell(row, col);
        await gridKey(key, { meta: true, shift: key === "=" });
        await answerStructure(choice);
        const want = host().texts(refusal);
        await waitFor(() => (shows(want) ? true : null), `the refusal "${want[0]}"`, 8000).catch(() => null);
        s.check(shows(want), `${refusal}: the notice reads "${notice()}"`);
        await sleep(300);
        s.check(sameBytes(await fileBytes(abs), before), `${refusal}: the file did not change`);
        await s.shot(refusal);
      }
    });

    await h.step("xp2-8", "Cả hàng qua hộp thoại", "Chọn A2:B2, ⌘⇧=, \"Cả hàng\", OK: một hàng mới chèn trên hàng 2 (như trước).", async (s) => {
      const before = await fileBytes(abs);
      await dragCells(1, 0, 1, 1);
      await gridKey("=", { meta: true, shift: true });
      await wrote("insert entire row", async () => {
        await answerStructure("rows");
      });
      const t = await cells();
      s.check(!t.get("A2")?.text && !t.get("B2")?.text, "row 2 is new and empty");
      s.check(t.get("A3")?.text === "2" && t.get("B3")?.text === "20", `the old row 2 moved to row 3 (A3 = ${t.get("A3")?.text})`);
      s.check(t.get("C1")?.formula === "SUM(A1:A7)" && t.get("C3")?.formula === "A4*2", `C1 = ${t.get("C1")?.formula}, C3 = ${t.get("C3")?.formula}`);
      await undoTo(s, 1, before);
    });
  },
};

export default scenario;
