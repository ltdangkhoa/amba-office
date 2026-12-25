/**
 * Links on drawings and on cells of the grid. `Links.xlsx` (`shape-links-xlsx`): sheet `Menu` with a
 * green rounded "Grand totals" button over E2:G4 linked to `'GRAND TOTALS'!C5`, a picture over
 * E8:F11 linked to a web address with a tooltip, a blue "Sheet ẩn" rectangle over E13:G15 linked to
 * the hidden sheet `Ẩn`, and cell links in A3 (to `Ẩn`) and A5 (to a sheet `Đã xoá` that does not
 * exist). The web link is only hovered: a click would leave the app. Steps 6-8 edit the button's
 * link from its right-click menu (Sửa liên kết… → another sheet and cell → Xoá liên kết) against
 * `Báo cáo`, a visible sheet with B3 filled. Step 9 gives the cell under the "Sheet ẩn" button a
 * link of its own to `Báo cáo`: ⌘-click there is the button's (its notice), not the cell's (a jump).
 */
import { byTestId, click, clickAt, frames, press, sleep, typeInto, waitFor } from "../dom";
import { openFromTree, projectWith } from "../files";
import { cellPoint, clickCell, grid, gridKey, nextVersion, version, viewerRoot } from "../grid";
import { notice } from "../xls";
import { texts } from "../slides";
import type { Harness } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/Links.xlsx";

const tabOf = (name: string) => Array.from(document.querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet === name || t.textContent?.trim() === name) ?? null;
const onSheet = (name: string) => grid().sheet?.() === name;

/** The notice shows the text of `key` with `sheet`, in any wording the host accepts. */
const says = (key: "canvas_link_sheet_hidden" | "canvas_link_sheet_missing", sheet: string) => {
  const text = notice()?.textContent ?? "";
  return texts(key, { sheet }).some((m) => text.includes(m));
};

async function hover(x: number, y: number) {
  grid().el.dispatchEvent(new PointerEvent("pointermove", { bubbles: true, clientX: x, clientY: y, pointerType: "mouse" }));
  grid().el.dispatchEvent(new MouseEvent("mousemove", { bubbles: true, clientX: x, clientY: y }));
  await frames(1);
}

const rootMenu = () => document.querySelector<HTMLElement>('.document-context-menu, [data-testid="context-menu"]');
const menuRow = (id: string) => rootMenu()?.querySelector<HTMLElement>(`[data-item-id="${id}"]`) ?? null;
const byId = (id: string) => document.querySelector<HTMLElement>(`[data-testid="${id}"]`);
const labelIs = (el: HTMLElement | null, key: "canvas_dlink_add" | "canvas_dlink_edit" | "canvas_dlink_remove") => !!el && texts(key).some((m) => (el.textContent ?? "").includes(m));

/** Right-clicks the "Grand totals" button and waits for its menu. */
async function buttonMenu() {
  const b = cellPoint(2, 5);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: b.x, clientY: b.y, button: 2, buttons: 2 }));
  await waitFor(() => (rootMenu() && rootMenu()!.querySelector("[data-item-id]") ? true : null), "the object menu", 5000);
  await frames(2);
}

async function showMenu() {
  if (onSheet("Menu")) return;
  click(tabOf("Menu")!);
  await waitFor(() => onSheet("Menu") || null, "the Menu sheet", 10_000);
  await frames(4);
}

const scenario: Scenario = {
  ref: "x-shape-links",
  title: "Links on shapes and pictures: a click on a button jumps to its sheet, ⌘-click selects it, hidden and missing sheets say so",
  async run(h: Harness) {
    const p = await projectWith(h, "Shape links QA", [["shape-links-xlsx", FILE]]);
    const objects = async (sheet: string) => (await host().charts({ projectId: p.project.id, path: FILE, sheet }, "en")).charts;

    await h.step("x-shape-links-1", "Nút và ảnh có liên kết", "Mở Links.xlsx: lớp vẽ của sheet Menu có nút \"Grand totals\" trỏ tới 'GRAND TOTALS'!C5, ảnh trỏ tới một địa chỉ web có chú thích, và nút \"Sheet ẩn\" trỏ tới sheet Ẩn.", async (s) => {
      await openFromTree(FILE);
      await waitFor(() => tabOf("Menu"), "the Menu tab", 20_000);
      await waitFor(() => onSheet("Menu") || null, "the Menu sheet", 20_000);
      await frames(4);
      await sleep(500);
      const all = await objects("Menu");
      const btn = all.find((o) => o.anchor === 0);
      const pic = all.find((o) => o.anchor === 1);
      const hid = all.find((o) => o.anchor === 2);
      s.check(btn?.kind === "shape" && btn.link?.place?.sheet === "GRAND TOTALS" && btn.link.place.cell === "C5", `the button links to 'GRAND TOTALS'!C5 (${JSON.stringify(btn?.link)})`);
      s.check(pic?.kind === "picture" && pic.link?.url === "https://example.com/amba-qa" && !!pic.link.tooltip, `the picture links to the web address with a tooltip (${JSON.stringify(pic?.link)})`);
      s.check(hid?.link?.place?.sheet === "Ẩn", `the second button links to the hidden sheet (${JSON.stringify(hid?.link)})`);
      await s.shot("menu");
    });

    await h.step("x-shape-links-2", "Con trỏ bàn tay và chú thích", "Rê chuột lên nút: con trỏ thành bàn tay. Rê lên ảnh: con trỏ bàn tay và hiện chú thích của liên kết. Rê ra ô trống: con trỏ trở lại bình thường.", async (s) => {
      const b = cellPoint(2, 5);
      await hover(b.x, b.y);
      s.check(grid().el.style.cursor === "pointer", `hand cursor over the button (${grid().el.style.cursor || "default"})`);
      const pc = cellPoint(9, 4);
      await hover(pc.x, pc.y);
      s.check(grid().el.style.cursor === "pointer" && grid().el.title.length > 0, `hand cursor and tooltip over the picture ("${grid().el.title}")`);
      const off = cellPoint(10, 1);
      await hover(off.x, off.y);
      s.check(grid().el.style.cursor !== "pointer" && !grid().el.title, "plain cursor, no tooltip off the objects");
    });

    await h.step("x-shape-links-3", "Bấm nút: nhảy tới sheet và ô", "Bấm nút \"Grand totals\": sheet GRAND TOTALS hiện ra và ô C5 được chọn.", async (s) => {
      const b = cellPoint(2, 5);
      clickAt(b.x, b.y, {}, grid().el);
      await waitFor(() => onSheet("GRAND TOTALS") || null, "the GRAND TOTALS sheet", 10_000).catch(() => null);
      s.check(onSheet("GRAND TOTALS"), `the GRAND TOTALS sheet is shown (${grid().sheet?.()})`);
      // The sheet name changes at once; the cell is selected once its layout has loaded.
      await waitFor(() => (grid().active.value.row === 4 && grid().active.value.col === 2) || null, "C5 selected", 10_000).catch(() => null);
      const a = grid().active.value;
      s.check(a.row === 4 && a.col === 2, `C5 is selected (${a.row},${a.col})`);
      await s.shot("jumped");
    });

    await h.step("x-shape-links-4", "⌘-click chọn nút, không nhảy", "Quay lại sheet Menu, giữ ⌘ và bấm nút: nút được chọn (phím → dời nút, ⌘Z trả lại), sheet không đổi.", async (s) => {
      await showMenu();
      const before = (await objects("Menu")).find((o) => o.anchor === 0)!;
      const b = cellPoint(2, 5);
      clickAt(b.x, b.y, { meta: true }, grid().el);
      await frames(3);
      s.check(onSheet("Menu"), `still on Menu (${grid().sheet?.()})`);
      let prev = version();
      await gridKey("ArrowRight");
      await nextVersion(prev, "the button nudged");
      const after = (await objects("Menu")).find((o) => o.anchor === 0)!;
      s.check(after.from.col * 1000 + after.from.dx > before.from.col * 1000 + before.from.dx, `the arrow nudged the selected button (${before.from.col}+${before.from.dx} → ${after.from.col}+${after.from.dx})`);
      s.check(!!after.link?.place, "the button keeps its link after the move");
      await s.shot("selected");
      prev = version();
      await gridKey("z", { meta: true });
      await nextVersion(prev, "undo");
      await gridKey("Escape");
      await frames(2);
    });

    await h.step("x-shape-links-5", "Liên kết tới sheet ẩn hoặc không còn", "Bấm nút \"Sheet ẩn\": báo \"Sheet 'Ẩn' đang ẩn\", vẫn ở sheet Menu. ⌘-click ô A3 (liên kết tới sheet ẩn): cùng thông báo. ⌘-click ô A5 (sheet Đã xoá không có): báo \"Không còn sheet 'Đã xoá' trong file\".", async (s) => {
      await showMenu();
      const b = cellPoint(13, 5);
      clickAt(b.x, b.y, {}, grid().el);
      await waitFor(() => says("canvas_link_sheet_hidden", "Ẩn") || null, "the hidden-sheet notice", 4000).catch(() => null);
      s.check(says("canvas_link_sheet_hidden", "Ẩn"), `the button says the sheet is hidden ("${notice()?.textContent ?? ""}")`);
      s.check(onSheet("Menu"), "still on Menu");
      await sleep(4200);
      const a3 = cellPoint(2, 0);
      clickAt(a3.x, a3.y, { meta: true }, grid().el);
      await waitFor(() => says("canvas_link_sheet_hidden", "Ẩn") || null, "the hidden-sheet notice (cell)", 4000).catch(() => null);
      s.check(says("canvas_link_sheet_hidden", "Ẩn"), `⌘-click A3 says the sheet is hidden ("${notice()?.textContent ?? ""}")`);
      const a5 = cellPoint(4, 0);
      clickAt(a5.x, a5.y, { meta: true }, grid().el);
      await waitFor(() => says("canvas_link_sheet_missing", "Đã xoá") || null, "the missing-sheet notice", 4000).catch(() => null);
      s.check(says("canvas_link_sheet_missing", "Đã xoá"), `⌘-click A5 says the sheet is gone ("${notice()?.textContent ?? ""}")`);
      s.check(onSheet("Menu"), "still on Menu");
      await s.shot("notices");
    });

    await h.step("x-shape-links-6", "Chuột phải nút: Sửa liên kết…", "Bấm chuột phải lên nút \"Grand totals\": menu có \"Sửa liên kết…\" và \"Xoá liên kết\". Chọn \"Sửa liên kết…\": hộp liên kết mở sẵn ở \"Vị trí trong file này\" với sheet GRAND TOTALS, ô C5.", async (s) => {
      await showMenu();
      await buttonMenu();
      s.check(labelIs(menuRow("drawing-link-edit"), "canvas_dlink_edit"), "the menu has Sửa liên kết…");
      s.check(labelIs(menuRow("drawing-link-remove"), "canvas_dlink_remove"), "the menu has Xoá liên kết");
      s.check(!menuRow("drawing-link-add"), "no plain Liên kết… on a linked button");
      click(menuRow("drawing-link-edit")!);
      await waitFor(() => byId("drawing-link-dialog"), "the link dialog", 5000);
      const sheet = byId("drawing-link-sheet") as HTMLSelectElement | null;
      const cell = byId("drawing-link-cell") as HTMLInputElement | null;
      s.check(sheet?.value === "GRAND TOTALS" && cell?.value === "C5", `the dialog shows the current place (${sheet?.value}!${cell?.value})`);
      s.check(!!byId("drawing-link-remove"), "the dialog offers Remove");
      await s.shot("link-dialog");
    });

    await h.step("x-shape-links-7", "Đổi liên kết sang sheet khác, bấm nút nhảy tới đó", "Trong hộp liên kết chọn sheet \"Báo cáo\", ô B3, bấm OK: nút lưu liên kết mới. Bấm nút: sheet Báo cáo hiện ra và ô B3 được chọn.", async (s) => {
      const sheet = byId("drawing-link-sheet") as HTMLSelectElement;
      sheet.value = "Báo cáo";
      sheet.dispatchEvent(new Event("change", { bubbles: true }));
      await frames(2);
      typeInto(byId("drawing-link-cell") as HTMLInputElement, "B3");
      await frames(2);
      const prev = version();
      click(byId("drawing-link-save")!);
      await nextVersion(prev, "the link saved");
      await waitFor(() => !byId("drawing-link-dialog") || null, "the dialog to close", 5000);
      await sleep(500);
      const btn = (await objects("Menu")).find((o) => o.anchor === 0);
      s.check(btn?.link?.place?.sheet === "Báo cáo" && btn.link.place.cell === "B3", `the button links to 'Báo cáo'!B3 (${JSON.stringify(btn?.link)})`);
      const b = cellPoint(2, 5);
      clickAt(b.x, b.y, {}, grid().el);
      await waitFor(() => onSheet("Báo cáo") || null, "the Báo cáo sheet", 10_000).catch(() => null);
      s.check(onSheet("Báo cáo"), `the Báo cáo sheet is shown (${grid().sheet?.()})`);
      await waitFor(() => (grid().active.value.row === 2 && grid().active.value.col === 1) || null, "B3 selected", 10_000).catch(() => null);
      const a = grid().active.value;
      s.check(a.row === 2 && a.col === 1, `B3 is selected (${a.row},${a.col})`);
      await s.shot("jumped-to-new-place");
    });

    await h.step("x-shape-links-8", "Xoá liên kết: hết con trỏ bàn tay", "Quay lại sheet Menu, bấm chuột phải lên nút, chọn \"Xoá liên kết\": con trỏ trên nút không còn là bàn tay và menu chuột phải giờ có \"Liên kết…\".", async (s) => {
      await showMenu();
      await buttonMenu();
      const prev = version();
      click(menuRow("drawing-link-remove")!);
      await nextVersion(prev, "the link removed");
      await sleep(500);
      const btn = (await objects("Menu")).find((o) => o.anchor === 0);
      s.check(btn?.kind === "shape" && !btn.link, `the button has no link any more (${JSON.stringify(btn?.link)})`);
      const b = cellPoint(2, 5);
      await hover(b.x, b.y);
      s.check(grid().el.style.cursor !== "pointer", `no hand cursor over the button (${grid().el.style.cursor || "default"})`);
      await buttonMenu();
      s.check(labelIs(menuRow("drawing-link-add"), "canvas_dlink_add") && !menuRow("drawing-link-edit"), "the menu offers Liên kết… only");
      await s.shot("unlinked");
      press("Escape");
    });

    await h.step("x-shape-links-9", "⌘-click nút nằm trên ô có liên kết: mở liên kết của nút", "Đặt cho ô F14, nằm dưới nút \"Sheet ẩn\", một liên kết tới 'Báo cáo'!B3. Giữ ⌘ và bấm nút: báo \"Sheet 'Ẩn' đang ẩn\" (liên kết của nút), không nhảy sang sheet Báo cáo (liên kết của ô).", async (s) => {
      await showMenu();
      await clickCell(13, 0);
      for (let i = 0; i < 5; i++) await gridKey("ArrowRight");
      const a = grid().active.value;
      s.check(a.row === 13 && a.col === 5, `F14 is selected (${a.row},${a.col})`);
      await gridKey("k", { meta: true });
      await waitFor(() => byTestId("canvas-note-dialog", viewerRoot()), "the link box", 5000);
      const input = byTestId("canvas-link-address", viewerRoot()) as HTMLInputElement;
      typeInto(input, "'Báo cáo'!B3");
      const prev = version();
      press("Enter", {}, input);
      await nextVersion(prev, "the cell's link saved");
      await sleep(500);
      const { links } = await host().notes({ projectId: p.project.id, path: FILE, sheet: "Menu" });
      s.check(links.some((l) => l.row === 13 && l.col === 5 && !!l.location), `F14 has its link (${JSON.stringify(links)})`);
      await sleep(4200);
      const b = cellPoint(13, 5);
      clickAt(b.x, b.y, { meta: true }, grid().el);
      await waitFor(() => says("canvas_link_sheet_hidden", "Ẩn") || null, "the hidden-sheet notice", 4000).catch(() => null);
      s.check(says("canvas_link_sheet_hidden", "Ẩn"), `the button's link was followed ("${notice()?.textContent ?? ""}")`);
      await sleep(500);
      s.check(onSheet("Menu"), `the cell's link was not (${grid().sheet?.()})`);
      await s.shot("cmd-click");
    });
  },
};

export default scenario;
