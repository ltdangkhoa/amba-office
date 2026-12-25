/**
 * The dropdown of a list-validated cell in the canvas grid, against the real app on
 * the synthetic `dropdown-xlsx` (sheet "Nhập", row 2 empty: A2 an inline list that refuses other
 * values, B2 a range on "Danh mục", C2 a range on this sheet, D2 a defined name, E2 a list that
 * only warns, F2 no rule). The user drives the grid with the pointer and keys; every check on a
 * written value reads the file on disk (the host's tile of it and its bytes).
 */
import { byTestId, clickAt, frames, press, sleep, testId, waitFor } from "../dom";
import { answerDialog, waitDialog } from "../dialog";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { cellPoint, clickCell, displayed, grid, gridKey, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/Dropdown.xlsx";
const SHEET = "Nhập";

const root = () => viewerRoot() as HTMLElement;
const button = () => root().querySelector<HTMLElement>('[data-testid="canvas-validation-btn"]');
const list = () => root().querySelector<HTMLElement>('[data-testid="canvas-validation-list"]');
const itemTexts = () => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="canvas-validation-item"]')).map((e) => e.textContent?.trim() ?? "");

async function textAt(f: SheetFile, row: number, col: number): Promise<string> {
  return (await displayed(f, row, col, 1, 1)).get(`${String.fromCharCode(65 + col)}${row + 1}`)?.text ?? "";
}

/** The value of A2 (row 1) as the host shows it for the file on disk. */
async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

/** Clicks the ▾ button where the user would (the element at its centre must be the button). */
function clickButton() {
  const b = button();
  if (!b) throw new Error("the ▾ button is not shown");
  const r = b.getBoundingClientRect();
  clickAt(r.left + r.width / 2, r.top + r.height / 2);
}

const scenario: Scenario = {
  ref: "x-dropdown",
  title: "Dropdown of a list-validated cell: ▾ button, Alt+↓, pick, refuse",
  async run(h: Harness) {
    const p = await projectWith(h, "Dropdown QA", [["dropdown-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };
    const original = await fileBytes(abs);

    const opened = await h.step("x-dropdown-1", "Chọn ô có danh sách: hiện nút ▾ ở mép phải", "Open Dropdown.xlsx and click A2 (a list of Đỏ, Xanh, Vàng): a small ▾ button shows at the cell's right edge. Click F2 (no rule): no button.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      await clickCell(1, 0);
      const b = await waitFor(() => button(), "the ▾ button of A2", 8000);
      const r = b.getBoundingClientRect();
      const cell = cellPoint(1, 0);
      s.check(r.width > 8 && r.height > 8, `the button is ${Math.round(r.width)}×${Math.round(r.height)} px`);
      s.check(r.left > cell.x && r.right <= cell.x + 400, "the button sits on the right of the cell's centre");
      s.check(Math.abs(r.top + r.height / 2 - cell.y) < 14, "the button is on A2's row");
      s.check(!list(), "the list is closed");
      await s.shot("arrow");
      await clickCell(1, 5);
      await sleep(250);
      s.check(!button(), "F2 has no rule and no button");
      await clickCell(1, 0);
      await waitFor(() => button(), "the ▾ button of A2 again", 8000);
    });
    if (!opened) {
      for (const id of ["x-dropdown-2", "x-dropdown-3", "x-dropdown-4", "x-dropdown-5"]) h.skip(id, id, "", "skipped: step x-dropdown-1 failed");
      return;
    }

    await h.step("x-dropdown-2", "Bấm ▾, ↓, Enter: file có giá trị đã chọn, hoàn tác được", "Click ▾, press ArrowDown, then Enter: A2 reads Xanh in the file on disk and the list closes. ⌘Z puts A2 back to empty.", async (s) => {
      clickButton();
      const l = await waitFor(() => list(), "the list", 5000);
      s.check(itemTexts().join("|") === "Đỏ|Xanh|Vàng", `the list shows ${itemTexts().join(", ")}`);
      const bg = getComputedStyle(l).backgroundColor;
      s.check(!/rgba\(.*,\s*0\)$/.test(bg) && bg !== "transparent", `the list has a solid background (${bg})`);
      await s.shot("list");
      const prev = version();
      await gridKey("ArrowDown");
      s.check(l.querySelector(".active")?.textContent?.trim() === "Xanh", "ArrowDown moves to Xanh");
      await gridKey("Enter");
      await settle(prev, "the picked value");
      s.check(!list(), "the list is closed");
      s.check((await textAt(f, 1, 0)) === "Xanh", `A2 reads "${await textAt(f, 1, 0)}" in the file`);
      s.check(!sameBytes(await fileBytes(abs), original), "the file differs from the original");
      await verified(s, abs, "after the pick");
      const written = version();
      await gridKey("z", { meta: true });
      await settle(written, "the undo");
      s.check((await textAt(f, 1, 0)) === "", `after ⌘Z A2 reads "${await textAt(f, 1, 0)}"`);
      await verified(s, abs, "after the undo");
    });

    await h.step("x-dropdown-3", "Alt+↓ mở danh sách (từ một ô khác file/tên); Esc đóng", "Click B2 (a list from sheet Danh mục) and press Alt+↓: the list opens with Cam, Táo, Lê. Esc closes it and the file is unchanged. D2 (a defined name) lists Kho Hà Nội, Kho Đà Nẵng.", async (s) => {
      const before = await fileBytes(abs);
      await clickCell(1, 1);
      await waitFor(() => button(), "the ▾ button of B2", 8000);
      press("ArrowDown", { alt: true }, grid().el);
      await waitFor(() => list(), "the list after Alt+↓", 5000);
      s.check(itemTexts().join("|") === "Cam|Táo|Lê", `the list shows ${itemTexts().join(", ")}`);
      await s.shot("alt-down");
      await gridKey("Escape");
      await frames(2);
      s.check(!list(), "Esc closes the list");
      s.check(sameBytes(await fileBytes(abs), before), "the file is unchanged");
      await clickCell(1, 3);
      await waitFor(() => button(), "the ▾ button of D2", 8000);
      press("ArrowDown", { alt: true }, grid().el);
      await waitFor(() => list(), "the list of D2", 5000);
      s.check(itemTexts().join("|") === "Kho Hà Nội|Kho Đà Nẵng", `D2 lists ${itemTexts().join(", ")}`);
      await clickCell(1, 2);
      await waitFor(() => button() && !list(), "the list to close with the selection", 5000);
      press("ArrowDown", { alt: true }, grid().el);
      await waitFor(() => list(), "the list of C2", 5000);
      s.check(itemTexts().join("|") === "M-01|M-02|M-03", `C2 lists ${itemTexts().join(", ")}`);
      await gridKey("Escape");
      s.check(sameBytes(await fileBytes(abs), before), "the file is still unchanged");
    });

    await h.step("x-dropdown-4", "Gõ giá trị ngoài danh sách vào ô `stop`: bị từ chối, file giữ nguyên", "Type Tím into A2 (a stop rule) and press Enter: the value is refused in an alert with the rule's title and text \"Chỉ chọn Đỏ, Xanh hoặc Vàng\"; OK leaves the editor open and the file unchanged. A warning rule (E2) asks Continue? and Yes lets the same value through.", async (s) => {
      await clickCell(1, 0);
      const before = await fileBytes(abs);
      press("T", {}, grid().el);
      const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
      ed.value = "Tím";
      ed.dispatchEvent(new Event("input", { bubbles: true }));
      await frames(2);
      press("Enter", {}, ed);
      // Excel parity 1: Excel's error alert (a stop rule: OK / Retry) instead of a notice.
      const alert = await waitDialog("the stop alert", 5000);
      s.check(alert.kind === "alert" && alert.text.includes("Chỉ chọn Đỏ, Xanh hoặc Vàng") && alert.text.includes("Giá trị không hợp lệ"), `the alert shows the rule's title and text: "${alert.text.trim()}"`);
      await answerDialog("confirm");
      await sleep(400);
      s.check(sameBytes(await fileBytes(abs), before), "the file is unchanged");
      s.check(!!byTestId("canvas-cell-editor", document), "the editor stays open on the typed text");
      await s.shot("refused");
      press("Escape", {}, ed);
      await frames(2);
      s.check((await textAt(f, 1, 0)) === "", "A2 is still empty");
      const prev = version();
      await clickCell(1, 4);
      press("T", {}, grid().el);
      const ed2 = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
      ed2.value = "Tím";
      ed2.dispatchEvent(new Event("input", { bubbles: true }));
      await frames(2);
      press("Enter", {}, ed2);
      const ask = await waitDialog("the warning's Continue? question", 5000);
      s.check(ask.kind === "confirm" && ask.text.includes("Nên chọn Có hoặc Không"), `the warning asks: "${ask.text.trim()}"`);
      await answerDialog("confirm");
      await settle(prev, "the value of the warning rule");
      s.check((await textAt(f, 1, 4)) === "Tím", `E2 reads "${await textAt(f, 1, 4)}": a warning rule allows it`);
      await verified(s, abs, "at the end");
    });

    await h.step("x-dropdown-5", "Danh sách ngày: hiện ngày đã định dạng, chọn ghi số gốc vào ô có định dạng ngày", "Click G2 (a list over dates stored as numbers and formatted dd/mm/yyyy) and press Alt+↓: the list shows 05/01/2026 and 06/01/2026, not 46027. Pick the second: G2 reads 06/01/2026 in the file (the date's number written into the cell's own date format).", async (s) => {
      await clickCell(1, 6);
      await waitFor(() => button(), "the ▾ button of G2", 8000);
      press("ArrowDown", { alt: true }, grid().el);
      await waitFor(() => list(), "the list of G2", 5000);
      s.check(itemTexts().join("|") === "05/01/2026|06/01/2026", `G2 lists ${itemTexts().join(", ")}`);
      await s.shot("dates");
      const prev = version();
      await gridKey("ArrowDown");
      await gridKey("Enter");
      await settle(prev, "the picked date");
      s.check((await textAt(f, 1, 6)) === "06/01/2026", `G2 reads "${await textAt(f, 1, 6)}" in the file`);
      await verified(s, abs, "after the date pick");
    });
  },
};

export default scenario;
