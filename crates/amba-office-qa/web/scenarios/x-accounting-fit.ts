/**
 * Accounting numbers in tight columns, against the real app on `accounting-fit-xlsx` (sheet `Pivot`): accounting
 * numbers (`_(* #,##0_);…;_(* "-"??_)`, Calibri 11) in the bestFit widths saved for a pivot
 * (B 15.27, C 9.00, D 8.71, E–G 10.18, H 8.63, I 10.14 characters), and zeros J1 / K1 (= IF(…))
 * in 7.45-character columns that have to show as "-". The painted text is read from the paper
 * canvas's `fillText` calls: no cell may draw `####`, also after a double-click AutoFit.
 */
import { frames, sleep, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { colEdgeX, grid, headerY, settle, version, viewerRoot, zoomPicker } from "../grid";
import { fontFor } from "amba-office-render";
import type { Harness } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/Accounting.xlsx";

/** fillText calls seen by the last `painted`, on any canvas (diagnostics). */
const calls = { all: 0 };

/** Strings the paper canvas draws while `fn` runs and the grid repaints. */
async function painted(fn: () => void | Promise<void>, settleMs = 1200): Promise<string[]> {
  // On the prototype: the grid may hold its context through another reference than ours.
  const proto = CanvasRenderingContext2D.prototype;
  const root = viewerRoot();
  calls.all = 0;
  const seen: string[] = [];
  const orig = proto.fillText;
  proto.fillText = function (this: CanvasRenderingContext2D, text: string, x: number, y: number, max?: number) {
    calls.all++;
    if (this.canvas instanceof HTMLCanvasElement && root.contains(this.canvas)) seen.push(text);
    return max === undefined ? orig.call(this, text, x, y) : orig.call(this, text, x, y, max);
  };
  try {
    await fn();
    await waitFor(() => grid().cellAt?.(0, 4) || null, "the Pivot tile", 10_000);
    await frames(4);
    await sleep(settleMs);
    grid().flush();
    await frames(2);
  } finally {
    proto.fillText = orig;
  }
  return seen;
}

/** Repaints the whole view from scratch (dev-only cold reset) and returns what it drew. */
const repaint = () => painted(() => grid().resetCold?.());

const hashed = (t: string[]) => t.filter((s) => /^#+$/.test(s.trim()));
/** Drawn text without spaces and digit-group separators (the app's locale picks `,` or `.`). */
const flat = (t: string[]) => t.join("").replace(/[\s.,\u00a0]/g, "");
const digits = (n: string) => n.replace(/,/g, "");

/** Picks `pct` % in the grid's zoom picker, as a user does. */
async function pickZoom(pct: number): Promise<boolean> {
  const sel = zoomPicker();
  if (!sel || ![...sel.options].some((o) => o.value === String(pct))) return false;
  sel.value = String(pct);
  sel.dispatchEvent(new Event("change", { bubbles: true }));
  await waitFor(() => Math.abs((grid().zoom?.value ?? 1) - pct / 100) < 1e-6 || null, `zoom ${pct}%`, 5000);
  await frames(3);
  return true;
}

function colPx(col: number): number {
  return grid().geometry.value!.cols.size(col);
}

const scenario: Scenario = {
  ref: "x-accounting-fit",
  title: "Accounting numbers in saved bestFit widths and AutoFit widths never show ####",
  async run(h: Harness) {
    await projectWith(h, "Accounting fit QA", [["accounting-fit-xlsx", FILE]]);

    await h.step("x-accounting-fit-1", "Số kế toán vừa độ rộng bestFit đã lưu", "Mở Accounting.xlsx sheet Pivot: B1:I2 hiện đủ số (1,008,948, 100,198, 196,864…), không ô nào vẽ ####.", async (s) => {
      await openFromTree(FILE);
      await waitFor(() => grid().sheet?.() === "Pivot" || null, "the Pivot sheet", 20_000);
      const t = await repaint();
      const c = (viewerRoot() as HTMLElement).querySelector<HTMLCanvasElement>("canvas.canvas-paper")!.getContext("2d")!;
      c.font = fontFor({ fontName: "Calibri", fontSize: 11, bold: false, italic: false });
      s.note(`devicePixelRatio ${window.devicePixelRatio}, zoom ${grid().zoom?.value ?? 1}, "0" ${c.measureText("0").width.toFixed(3)} px, " 1,008,948 " ${c.measureText(" 1,008,948 ").width.toFixed(3)} px, col E ${colPx(4)} px, maxDigitWidth ${grid().geometry.value!.mdw}`);
      s.note(`fillText: ${t.length} on the grid, ${calls.all} in all`);
      s.check(hashed(t).length === 0, `no #### drawn (${hashed(t).length}: ${hashed(t).slice(0, 3).join(" ")})`);
      const all = flat(t);
      for (const n of ["872,505", "100,198", "807,952", "600,391", "1,008,948", "1,429,012", "1,318,657", "196,864"]) s.check(all.includes(digits(n)), `${n} is drawn`);
      await s.shot("bestfit");
    });

    await h.step("x-accounting-fit-2", "Số 0 hiện dấu - trong cột hẹp", "J1 = 0 và K1 = IF(L1<>\"Vietnam\";1;0) = 0 (định dạng kế toán, cột rộng 7,45): hiện dấu \"-\", không phải ####.", async (s) => {
      const tile = grid().cellAt?.(0, 9)?.cell;
      const k1 = grid().cellAt?.(0, 10)?.cell;
      s.note(`J1 text ${JSON.stringify(tile?.text)}, K1 text ${JSON.stringify(k1?.text)}`);
      s.check((tile?.text ?? "").trim() === "-", `J1 shows "-" (${JSON.stringify(tile?.text)})`);
      s.check((k1?.text ?? "").trim() === "-", `K1 shows "-" (${JSON.stringify(k1?.text)})`);
      grid().scrollTo?.(grid().geometry.value!.cols.offset(6), 0);
      await frames(3);
      const t = await repaint();
      s.check(hashed(t).length === 0, "no #### drawn on the sheet");
      s.check(t.filter((x) => x.trim() === "-").length >= 2, `"-" is drawn twice (${t.filter((x) => x.trim() === "-").length})`);
    });

    await h.step("x-accounting-fit-zoom", "Thu phóng 90 % và 125 % vẫn không ra ####", "Chọn thu phóng 90 % rồi 125 % (tỉ lệ điểm ảnh lẻ, 1,8 / 2,5 trên màn Retina): số và dấu \"-\" vẫn hiện, không ô nào vẽ ####; rồi về 100 %.", async (s) => {
      for (const pct of [90, 125]) {
        const ok = await pickZoom(pct);
        s.check(ok, `the zoom picker offers ${pct}%`);
        if (!ok) continue;
        const t = await repaint();
        s.note(`zoom ${pct}%: device ratio ${(window.devicePixelRatio * (grid().zoom?.value ?? 1)).toFixed(2)}`);
        s.check(hashed(t).length === 0, `no #### at ${pct}% (${hashed(t).length})`);
        s.check(flat(t).includes("1008948") && t.filter((x) => x.trim() === "-").length >= 2, `numbers and "-" drawn at ${pct}%`);
      }
      await pickZoom(100);
    });

    await h.step("x-accounting-fit-3", "Tự khớp độ rộng (nhấp đúp mép cột) không ra ####", "Nhấp đúp mép phải tiêu đề cột E, H và I: cột đổi độ rộng theo số dài nhất và các ô vẫn hiện số, không ####.", async (s) => {
      for (const col of [4, 7, 8]) {
        grid().scrollTo?.(0, 0);
        await frames(2);
        const before = colPx(col);
        const prev = version();
        const x = colEdgeX(col);
        grid().el.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, button: 0, clientX: x, clientY: headerY() }));
        await settle(prev, `AutoFit of column ${col + 1}`).catch(() => null);
        s.note(`column ${col + 1}: ${before} → ${colPx(col)} px`);
      }
      const t = await repaint();
      s.check(hashed(t).length === 0, `no #### after AutoFit (${hashed(t).length})`);
      const all = flat(t);
      for (const n of ["1,008,948", "196,864"]) s.check(all.includes(digits(n)), `${n} is drawn`);
      await s.shot("autofit");
    });
  },
};

export default scenario;
