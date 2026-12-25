/**
 * The spreadsheet toolbar, against the real app on the
 * synthetic `replace-xlsx` (sheet "Bảng": Tên B2:B6 = Tiền mặt, Tiền gửi, Phải thu, Tiền vay,
 * Hàng tồn) and `sheets15-xlsx` (15 sheets). A person drives the real UI: the header's ⋯ file
 * menu, ⌘F / ⇧⌘H / Esc on the grid, the format bar at two widths and the tab footer. Nothing is
 * written to a file; the checks read the DOM and its geometry.
 */
import { byTestId, click, frames, press, sleep, testId, typeInto, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { clickCell, grid, version, viewerRoot, zoomInHeader, zoomInPlace, zoomPicker, zoomPlace } from "../grid";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/Replace.xlsx";
const MANY = "desk/Months.xlsx";

const root = () => viewerRoot() as HTMLElement;
const part = (id: string) => byTestId(id, root());
const formatBar = () => part("office-format-bar") as HTMLElement;
/** The viewer holds a column width of its own while a step narrows it. */
const narrow = (px: number | null) => {
  const el = root();
  el.style.width = px ? `${px}px` : "";
  el.style.maxWidth = px ? `${px}px` : "";
  el.style.flex = px ? "none" : "";
};

/** The zoom %: in the file header, outside the viewer root and its format bar, or in the bar. */
const headerZoom = zoomPicker;
const inlineCount = () => formatBar().querySelectorAll(".fb-items [data-testid^='fb-']").length;
let wideInline = 0;

/** The format bar is one row and nothing of it sticks out. */
function oneRow(s: StepContext, what: string) {
  const b = formatBar();
  const r = b.getBoundingClientRect();
  const kids = Array.from(b.querySelectorAll<HTMLElement>(".fb-items > *, .fb-more")).map((k) => k.getBoundingClientRect());
  const out = kids.filter((k) => k.width > 0 && (k.right > r.right + 1 || k.bottom > r.bottom + 1));
  s.check(b.scrollWidth <= b.clientWidth + 1, `${what}: the bar does not scroll sideways (${b.scrollWidth} ≤ ${b.clientWidth})`);
  s.check(r.height <= 40, `${what}: the bar is one row (${Math.round(r.height)} px)`);
  s.check(out.length === 0, `${what}: no control sticks out of the bar (${out.length})`);
}

async function openBook(rel: string) {
  await openFromTree(rel);
  await testId("canvas-sheet-viewer", document, 20_000);
  await waitFor(() => version(), "the sheet layout", 20_000);
  await sleep(300);
}

const scenario: Scenario = {
  ref: "x-toolbar",
  title: "Spreadsheet toolbar: format bar, zoom in the file header, one file menu, find on ⌘F, footer tabs only",
  async run(h: Harness) {
    const p = await projectWith(h, "Toolbar QA", [
      ["replace-xlsx", FILE],
      ["sheets15-xlsx", MANY],
    ]);
    void p;

    const wide = await h.step("x-toolbar-1", "Rộng 1280: một nút PDF, không nhãn Canvas, zoom ở tiêu đề file", "Mở Replace.xlsx ở cửa sổ rộng: thanh định dạng một hàng có hoàn tác, không còn ô thu phóng % trong thanh (nó nằm ở tiêu đề file); không còn nhãn \"Canvas\"; chân trang không còn ô thu phóng; nút PDF chỉ có một, nằm trong menu ⋯ của tiêu đề file.", async (s) => {
      await openBook(FILE);
      s.note(`window ${window.innerWidth}px, viewer ${Math.round(root().getBoundingClientRect().width)}px`);
      s.check(!root().querySelector(".canvas-badge") && !/\bCanvas\b/.test(root().textContent ?? ""), "no \"Canvas\" badge");
      s.check(zoomInHeader(headerZoom()), "the zoom % control is in the file header, not the format bar");
      s.check(!root().querySelector(".canvas-footer [data-testid='canvas-zoom-control']"), "the footer has no zoom control");
      s.check(!!byTestId("fb-undo", formatBar()) && !!byTestId("fb-redo", formatBar()), "undo and redo lead the bar");
      s.check(!part("canvas-export-pdf"), "the grid has no PDF button of its own");
      const visiblePdf = () => Array.from(document.querySelectorAll<HTMLElement>('[data-testid="preview-export-pdf"]')).filter((e) => e.offsetParent !== null);
      s.check(visiblePdf().length === 0, "the header row has no PDF button");
      const item = await hostCan("openFileMenu")("preview-export-pdf");
      s.check(!!item && visiblePdf().length === 1, `the ⋯ menu has exactly one PDF item (${visiblePdf().length})`);
      s.check(!!byTestId("preview-find-replace"), "the ⋯ menu offers Find and replace");
      hostCan("closeFileMenu")();
      await frames(2);
      oneRow(s, "at full width");
      wideInline = inlineCount();
      s.note(`${wideInline} controls inline${byTestId("fb-more", formatBar()) ? " (the rest in ⋯)" : ""}`);
      s.check(!part("canvas-findbar"), "the find bar is hidden by default");
      await s.shot("wide");
    });
    if (!wide) {
      for (const id of ["x-toolbar-2", "x-toolbar-3", "x-toolbar-4", "x-toolbar-5"]) h.skip(id, id, "", "skipped: step x-toolbar-1 failed");
      return;
    }

    // An app without a file header leaves step 1 out: the others still need the file, and the width.
    if (!wideInline) {
      await openBook(FILE);
      wideInline = inlineCount();
    }

    await h.step("x-toolbar-2", "⌘F mở thanh tìm, gõ ra kết quả, Esc đóng", "Bấm ô A1, bấm Ctrl+F: thanh tìm nổi hiện ở góc trên phải lưới và ô tìm có focus. Gõ \"Tiền\": đếm 3 kết quả; Enter nhảy tới B2 (1/3). Bấm Esc: thanh tìm biến mất và lưới nhận lại focus.", async (s) => {
      await clickCell(0, 0);
      press("f", { ctrl: true }, grid().el);
      const box = await waitFor(() => part("canvas-find") as HTMLInputElement | null, "the find box", 5000);
      s.check(document.activeElement === box, "the find box has the focus");
      const bar = part("canvas-findbar")!.getBoundingClientRect();
      const g = grid().el.getBoundingClientRect();
      s.check(bar.right <= g.right + 1 && bar.top >= g.top - 1 && bar.top - g.top < 40 && g.right - bar.right < 60, "the bar floats at the top right of the grid");
      typeInto(box, "Tiền");
      await waitFor(() => /3/.test(part("canvas-find-count")?.textContent ?? "") || null, "the match count", 8000);
      press("Enter", {}, box);
      await waitFor(() => grid().active.value.row === 1 && grid().active.value.col === 1, "the first match (B2)", 5000);
      s.check(/1\/3/.test(part("canvas-find-count")?.textContent ?? ""), `the count reads ${part("canvas-find-count")?.textContent?.trim()}`);
      await s.shot("find");
      press("Escape", {}, box);
      await waitFor(() => !part("canvas-findbar") || null, "the find bar to close", 3000);
      s.check(!part("canvas-findbar"), "Esc closes the find bar");
      s.check(!!document.activeElement && document.activeElement === grid().el.querySelector("textarea.canvas-cell-standby"), "the grid has the focus again, in the field that waits for text");
    });

    await h.step("x-toolbar-3", "⇧⌘H hiện dòng thay thế", "Bấm ⌘H thường: không mở gì (macOS dành cho Ẩn ứng dụng). Bấm ⇧⌘H trên lưới: thanh tìm hiện cùng dòng \"Thay bằng\" và hai nút thay. Esc đóng cả thanh.", async (s) => {
      await clickCell(0, 0);
      press("h", { meta: true }, grid().el);
      await sleep(300);
      s.check(!part("canvas-findbar"), "plain ⌘H opens nothing");
      press("h", { meta: true, shift: true }, grid().el);
      await waitFor(() => part("canvas-replace-input"), "the replace row", 5000);
      s.check(!!part("canvas-findbar") && !!part("canvas-replace-one") && !!part("canvas-replace-all"), "the find bar shows the replace row and both buttons");
      s.check(!!part("canvas-replace-toggle"), "the replace toggle is in the find bar");
      press("Escape", {}, part("canvas-find")!);
      await waitFor(() => !part("canvas-findbar") || null, "the find bar to close", 3000);
      s.check(!part("canvas-findbar") && !part("canvas-replace"), "Esc closes the find bar and the replace row");
    });

    await h.step("x-toolbar-4", "Hẹp 520px: thanh định dạng không tràn, ⋯ giữ phần còn lại", "Thu khung xem còn 520px: thanh định dạng vẫn một hàng, không tràn; các nút cuối nằm trong ⋯, ô thu phóng vẫn ở tiêu đề file; hàng công thức vẫn hiện.", async (s) => {
      narrow(520);
      await frames(4);
      await sleep(500);
      const w = Math.round(root().getBoundingClientRect().width);
      s.check(w <= 521, `the viewer is ${w}px wide`);
      s.check(inlineCount() < wideInline, `fewer controls are inline (${inlineCount()} < ${wideInline})`);
      oneRow(s, "at 520 px");
      const more = byTestId("fb-more", formatBar());
      s.check(!!more, "the ⋯ overflow button shows");
      s.check(zoomInPlace(headerZoom()), `the zoom control stays in the ${zoomPlace()}`);
      if (more) {
        click(more);
        const pop = await testId("fb-more-pop", formatBar(), 3000);
        const held = pop.querySelectorAll('[data-testid^="fb-"]').length;
        s.check(held > 0, `the ⋯ menu holds ${held} controls`);
        click(more);
      }
      s.check(!!root().querySelector(".canvas-topbar"), "the formula row is still there");
      await s.shot("narrow");
      narrow(null);
      await frames(4);
      await sleep(400);
      oneRow(s, "back at full width");
      s.check(inlineCount() >= wideInline, `the controls come back when the bar widens (${inlineCount()} ≥ ${wideInline})`);
    });

    await h.step("x-toolbar-5", "15 trang tính: chân trang không tràn", "Mở Months.xlsx (15 trang tính): chân trang chỉ có +, ☰ và các tab, trong đúng chiều rộng khung xem, không có ô thu phóng.", async (s) => {
      await openBook(MANY);
      await waitFor(() => root().querySelectorAll('[data-testid="sheet-tab"]').length === 15 || null, "15 tabs", 20_000);
      const footer = root().querySelector<HTMLElement>(".canvas-footer")!;
      const fr = footer.getBoundingClientRect();
      const vr = root().getBoundingClientRect();
      s.check(footer.scrollWidth <= footer.clientWidth + 1, `the footer does not overflow (${footer.scrollWidth} ≤ ${footer.clientWidth})`);
      s.check(fr.left >= vr.left - 1 && fr.right <= vr.right + 1, "the footer stays inside the viewer");
      s.check(!footer.querySelector('[data-testid="canvas-zoom-control"]'), "the footer has no zoom control");
      s.check(!!footer.querySelector('[data-testid="sheet-add"]') && !!footer.querySelector('[data-testid="sheet-list-btn"]'), "+ and ☰ are in the footer");
      narrow(700);
      await frames(4);
      await sleep(400);
      const fn = root().querySelector<HTMLElement>(".canvas-footer")!;
      s.check(fn.scrollWidth <= fn.clientWidth + 1, `the footer does not overflow at 700 px (${fn.scrollWidth} ≤ ${fn.clientWidth})`);
      oneRow(s, "15-sheet book at 700 px");
      await s.shot("tabs");
      narrow(null);
    });
  },
};

export default scenario;
