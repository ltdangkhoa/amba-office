/**
 * The blanks of accounting formats against the real app on `accounting-fit-xlsx` (sheet `Pivot`,
 * Calibri 11, `_(* #,##0_);_(* \(#,##0\);_(* "-"??_);_(@_)`): the `_x` and `?` blanks of an
 * accounting format reach the app's tile decoder as tile section 10 and are laid out at their
 * characters' widths. C1 = 100,198 in a 9.00-character column, J1 = 0 (`"-"??`) in a
 * 7.45-character one. The painted text and its x are read from the paper canvas's `fillText`.
 */
import { frames, sleep, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { grid, viewerRoot, zoomPicker } from "../grid";
import { CELL_PAD, fontFor } from "amba-office-render";
import type { Harness } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/AccountingPads.xlsx";
const FONT = fontFor({ fontName: "Calibri", fontSize: 11, bold: false, italic: false });
const ZERO_PADS = [{ at: 0, ch: "(" }, { at: 2, ch: "0" }, { at: 3, ch: "0" }, { at: 4, ch: ")" }];
const POS_PADS = [{ at: 0, ch: "(" }, { at: 8, ch: ")" }];

interface Drawn {
  text: string;
  x: number;
  ctx: CanvasRenderingContext2D;
}

/** Strings (with x and context) the paper canvas draws while the grid repaints from scratch. */
async function repaint(): Promise<Drawn[]> {
  const proto = CanvasRenderingContext2D.prototype;
  const root = viewerRoot();
  const seen: Drawn[] = [];
  const orig = proto.fillText;
  proto.fillText = function (this: CanvasRenderingContext2D, text: string, x: number, y: number, max?: number) {
    if (this.canvas instanceof HTMLCanvasElement && root.contains(this.canvas)) seen.push({ text, x, ctx: this });
    return max === undefined ? orig.call(this, text, x, y) : orig.call(this, text, x, y, max);
  };
  try {
    grid().resetCold?.();
    await waitFor(() => grid().cellAt?.(0, 9) || null, "the Pivot tile", 10_000);
    await frames(4);
    await sleep(1200);
    grid().flush();
    await frames(2);
  } finally {
    proto.fillText = orig;
  }
  return seen;
}

const hashed = (t: Drawn[]) => t.filter((d) => /^#+$/.test(d.text.trim()));
const flat = (t: Drawn[]) => t.map((d) => d.text).join("").replace(/[\s.,\u00a0]/g, "");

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

/** A glyph's advance as the grid snaps it: to the screen's device pixels. */
function snapped(ctx: CanvasRenderingContext2D, ch: string): number {
  ctx.font = FONT;
  const dpr = window.devicePixelRatio * (grid().zoom?.value ?? 1);
  return Math.round(ctx.measureText(ch).width * dpr) / dpr;
}

const scenario: Scenario = {
  ref: "x-acc-pads",
  title: "Accounting blanks (_x, ?) take their characters' widths in the grid",
  async run(h: Harness) {
    await projectWith(h, "Accounting pads QA", [["accounting-fit-xlsx", FILE]]);

    await h.step("x-acc-pads-1", "Ô kế toán mang các khoảng trống _x và ?", "Mở AccountingPads.xlsx sheet Pivot: ô C1 (100,198) có khoảng trống ( ở đầu và ) ở cuối; J1 (0, hiện \"-\") có (, 0, 0, ); A1 (chữ) không có.", async (s) => {
      await openFromTree(FILE);
      await waitFor(() => grid().sheet?.() === "Pivot" || null, "the Pivot sheet", 20_000);
      await waitFor(() => grid().cellAt?.(0, 9) || null, "the Pivot tile", 10_000);
      const c1 = grid().cellAt?.(0, 2)?.cell;
      const j1 = grid().cellAt?.(0, 9)?.cell;
      const a1 = grid().cellAt?.(0, 0)?.cell;
      s.note(`C1 ${JSON.stringify(c1?.text)} pads ${JSON.stringify(c1?.pads)}; J1 ${JSON.stringify(j1?.text)} pads ${JSON.stringify(j1?.pads)}`);
      s.check(JSON.stringify(c1?.pads) === JSON.stringify(POS_PADS), `C1 pads are ( at 0 and ) at 8 (${JSON.stringify(c1?.pads)})`);
      s.check(JSON.stringify(j1?.pads) === JSON.stringify(ZERO_PADS), `J1 pads are ( 0 0 ) (${JSON.stringify(j1?.pads)})`);
      s.check(a1?.pads === undefined, "A1 (text) has no pads");
      s.check((j1?.text ?? "").trim() === "-", `J1 still shows "-" (${JSON.stringify(j1?.text)})`);
    });

    await h.step("x-acc-pads-2", "Dấu - của số 0 lùi vào bằng độ rộng 0 0 )", "Ở thu phóng 100 %, mép phải của dấu \"-\" trong J1 cách lề phải của ô bằng độ rộng hai chữ số 0 và một dấu ) (khoảng 18 px), không phải ba dấu cách (khoảng 9 px).", async (s) => {
      // J (index 9) in view, as x-accounting-fit scrolls for its zeros.
      grid().scrollTo?.(grid().geometry.value!.cols.offset(6), 0);
      await frames(3);
      const t = await repaint();
      const geo = grid().geometry.value!;
      const view = grid().view.value;
      const x0 = geo.colX(9, view);
      const x1 = geo.colX(10, view);
      const dash = t.find((d) => d.text.includes("-") && d.x >= x0 - 1 && d.x < x1);
      s.note(`J spans x ${x0}…${x1} (scrollLeft ${view.scrollLeft}, width ${view.width}); dashes drawn at ${t.filter((d) => d.text.includes("-")).map((d) => `${JSON.stringify(d.text)}@${d.x.toFixed(1)}`).join(", ")}`);
      s.check(!!dash, "J1's dash is drawn");
      if (!dash) return;
      dash.ctx.font = FONT;
      const right = dash.x + dash.ctx.measureText(dash.text.slice(0, dash.text.indexOf("-") + 1)).width;
      const gap = x1 - 1 - CELL_PAD - right;
      const want = 2 * snapped(dash.ctx, "0") + snapped(dash.ctx, ")");
      const spaces = 3 * snapped(dash.ctx, " ");
      s.note(`devicePixelRatio ${window.devicePixelRatio}: dash right edge ${right.toFixed(2)}, padding edge ${x1 - 1 - CELL_PAD}, gap ${gap.toFixed(2)} px (0 0 ) = ${want}, three spaces = ${spaces})`);
      s.check(Math.abs(gap - want) <= 1, `the dash ends ${gap.toFixed(1)} px before the padding (want ${want} ± 1)`);
      s.check(gap > spaces + 4, `wider than three spaces (${spaces} px)`);
      s.check(hashed(t).length === 0, "no #### drawn");
      await s.shot("pads");
    });

    await h.step("x-acc-pads-3", "100,198 vẫn vừa cột 9,00 ở 100 % và 200 %", "C1 = 100,198 (cột rộng 9,00) hiện đủ số, không ####, ở thu phóng 100 % và 200 %; không ô nào vẽ dấu ( hoặc ) cho số dương.", async (s) => {
      for (const pct of [100, 200]) {
        const ok = await pickZoom(pct);
        s.check(ok, `the zoom picker offers ${pct}%`);
        if (!ok) continue;
        grid().scrollTo?.(0, 0);
        await frames(3);
        const t = await repaint();
        s.note(`zoom ${pct}%: device ratio ${(window.devicePixelRatio * (grid().zoom?.value ?? 1)).toFixed(2)}`);
        s.check(hashed(t).length === 0, `no #### at ${pct}% (${hashed(t).length})`);
        s.check(flat(t).includes("100198"), `100,198 is drawn at ${pct}%`);
        const parens = t.filter((d) => /[()]/.test(d.text));
        s.check(parens.length === 0, `no ( or ) ink at ${pct}% (${parens.map((d) => d.text).slice(0, 3).join(" ")})`);
      }
      await pickZoom(100);
    });
  },
};

export default scenario;
