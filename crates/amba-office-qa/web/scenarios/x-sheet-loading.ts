/**
 * A sheet that is slow to open shows a loading veil over the grid, never for a
 * fast one, and the veil goes away once the sheet is painted, on a sheet change and on close.
 * Fixture `big-styled-blank` (synthetic, generated into the scratch work folder at run time,
 * never committed): `Tóm tắt` with a few values and `Chi tiết`, 900 rows of values whose rows are
 * styled out to 4,096 columns (A = 1000 + row) (millions of styled blank cells: little data, a slow read).
 *
 * The indicator is watched every animation frame while a switch runs; its show delay is 300 ms,
 * so a switch under 250 ms must never show it and one over 600 ms must.
 */
import { click, frames, sleep, waitFor } from "../dom";
import { closeFile, openFromTree, projectWith } from "../files";
import { grid, viewerRoot } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/Styled-blank.xlsx";
const SMALL = "Tóm tắt";
const HEAVY = "Chi tiết";
const NO_FLASH_MS = 250;
/** A1 of `Chi tiết` (1000 + its row). */
const HEAVY_A1 = "1001";
const MUST_SHOW_MS = 600;

const veil = () => viewerRoot().querySelector<HTMLElement>('[data-testid="canvas-sheet-loading"]');
const textAt = (row: number, col: number) => grid().cellAt?.(row, col)?.cell.text ?? null;
const sheetShown = () => grid().sheet?.() ?? null;

function tabOf(name: string): HTMLElement | null {
  return Array.from(viewerRoot().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name) ?? null;
}

/** Watches the veil every frame until `stop()`; returns whether it was ever shown. */
function watchVeil() {
  let seen = false;
  let firstAt = 0;
  let on = true;
  const t0 = performance.now();
  const tick = () => {
    if (!on) return;
    if (veil() && !seen) {
      seen = true;
      firstAt = performance.now() - t0;
    }
    requestAnimationFrame(tick);
  };
  tick();
  return {
    stop: () => {
      on = false;
      return { seen, firstAt };
    },
  };
}

/** Clicks the tab of `name` and waits until its A1 is painted; checks the veil's behaviour. */
async function switchTo(s: StepContext, name: string, a1: string) {
  const tab = await waitFor(() => tabOf(name), `the tab ${name}`, 10_000);
  const w = watchVeil();
  const t0 = performance.now();
  click(tab);
  await waitFor(() => (sheetShown() === name && textAt(0, 0) === a1 && !veil() ? true : null), `${name} painted (A1 = ${a1}) with no veil`, 180_000);
  const ms = performance.now() - t0;
  await frames(2);
  const r = w.stop();
  s.note(`${name}: painted ${Math.round(ms)} ms after the click; veil ${r.seen ? `shown at ${Math.round(r.firstAt)} ms` : "not shown"}`);
  if (ms < NO_FLASH_MS) s.check(!r.seen, `a ${Math.round(ms)} ms switch never shows the veil`);
  if (ms > MUST_SHOW_MS) s.check(r.seen, `a ${Math.round(ms)} ms switch shows the veil`);
  if (r.seen) s.check(r.firstAt >= 290, `the veil waited ${Math.round(r.firstAt)} ms (≥ 300 ms) before showing`);
  s.check(!veil(), "the veil is gone once the sheet is painted");
  s.check(!viewerRoot().querySelector(".sheet-loading-error"), "no error shown");
  return { ms, seen: r.seen };
}

const scenario: Scenario = {
  ref: "x-sheet-loading",
  title: "Slow sheet: loading veil after 300 ms, gone when painted, on sheet change and on close",
  async run(h: Harness) {
    await projectWith(h, "Sheet Loading QA", [["big-styled-blank", FILE]]);

    const opened = await h.step("sl-1", "Mở file, sheet nhỏ hiện ngay", `Mở ${FILE}: sheet "${SMALL}" hiện, A1 = 1, không còn lớp phủ đang tải.`, async (s) => {
      await openFromTree(FILE);
      await waitFor(() => (sheetShown() === SMALL && textAt(0, 0) === "1" ? true : null), `${SMALL} painted`, 180_000);
      await waitFor(() => (!veil() ? true : null), "no veil", 10_000);
      s.check(true, `${SMALL} shown`);
      await s.shot("small");
    });
    if (!opened) {
      for (const id of ["sl-2", "sl-3", "sl-4", "sl-5"]) h.skip(id, "", "", "skipped: sl-1 failed");
      return;
    }

    await h.step("sl-2", "Chuyển sang sheet nặng: có lớp phủ đang tải, rồi tự mất", `Bấm tab "${HEAVY}" (900 hàng, hàng triệu ô trống có định dạng): nếu đọc lâu hơn 600 ms thì lớp phủ "Đang tải sheet…" hiện (sau ≥ 300 ms); khi sheet vẽ xong lớp phủ biến mất, không lỗi.`, async (s) => {
      await switchTo(s, HEAVY, HEAVY_A1);
      await s.shot("heavy");
    });

    await h.step("sl-3", "Quay lại sheet nhỏ rồi mở lại sheet nặng", `Bấm "${SMALL}" rồi lại "${HEAVY}": lớp phủ theo đúng quy tắc 300 ms ở cả hai lần, rồi biến mất.`, async (s) => {
      await switchTo(s, SMALL, "1");
      await switchTo(s, HEAVY, HEAVY_A1);
    });

    await h.step("sl-4", "Đổi sheet khi đang tải: lớp phủ cũ không kẹt", `Bấm "${SMALL}", bấm "${HEAVY}" rồi ngay lập tức "${SMALL}": sheet nhỏ hiện, lớp phủ biến mất, không lỗi.`, async (s) => {
      await switchTo(s, SMALL, "1");
      click(tabOf(HEAVY)!);
      await sleep(30);
      click(tabOf(SMALL)!);
      await waitFor(() => (sheetShown() === SMALL && textAt(0, 0) === "1" && !veil() ? true : null), `${SMALL} back with no veil`, 180_000);
      // The heavy read finishing late must not bring the veil back.
      await sleep(1_500);
      s.check(!veil(), "no veil after the abandoned heavy load finished");
      s.check(sheetShown() === SMALL, `${SMALL} still shown`);
    });

    await h.step("sl-5", "Đóng file khi đang tải", `Bấm "${HEAVY}" rồi đóng file ngay: không lỗi, không còn lớp phủ nào trong trang.`, async (s) => {
      click(tabOf(HEAVY)!);
      await sleep(350);
      s.note(`veil at close: ${veil() ? "shown" : "not shown"}`);
      await closeFile(FILE);
      await frames(3);
      s.check(!document.querySelector('[data-testid="canvas-sheet-loading"]'), "no veil left in the page");
    });
  },
};

export default scenario;
