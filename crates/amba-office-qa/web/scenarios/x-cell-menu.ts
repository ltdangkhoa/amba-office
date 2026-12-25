/**
 * The compact right-click menu of a spreadsheet cell, against the real app on the synthetic
 * `sort-filter-xlsx` (sheet "BCTC", codes in A2:A6 = 110, 120, 130, 310, 410). A person
 * right-clicks a cell: a short top level, Insert / Delete / Sort & filter as flyout submenus, and
 * the app's own group, if it has one, after a separator. Hover cannot be simulated from script, so the
 * label's position is measured on keyboard focus (the same background-only state) and the
 * stylesheet's :hover rules for a row are checked to touch only colour.
 */
import { click, frames, press, sleep, testId, waitFor } from "../dom";
import { menuItem } from "../cellMenu";
import { officeVerify, openFromTree, projectWith } from "../files";
import { cellPoint, clickCell, displayed, grid, nextVersion, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/BCTC.xlsx";
const SHEET = "BCTC";

/** The menu itself, in the app's own box or in the package's. */
const rootMenu = () => document.querySelector<HTMLElement>('.document-context-menu, [data-testid="context-menu"]');
const topRows = () => Array.from(rootMenu()?.querySelectorAll<HTMLElement>(":scope > .context-menu-list > button.context-menu-row") ?? []);
const sub = () => document.querySelector<HTMLElement>("[data-ctx-submenu]");
const row = (id: string) => rootMenu()?.querySelector<HTMLElement>(`[data-item-id="${id}"]`) ?? null;
const hover = (el: Element) => {
  const r = el.getBoundingClientRect();
  el.dispatchEvent(new MouseEvent("mouseenter", { bubbles: false, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2 }));
};

function rightClick(x: number, y: number) {
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 2, buttons: 2 }));
}

async function openMenuAt(x: number, y: number) {
  rightClick(x, y);
  await waitFor(() => rootMenu() && topRows().length > 0, "the cell menu", 5000);
  await frames(3);
}

async function closeMenu() {
  press("Escape", {}, document.activeElement ?? document.body);
  press("Escape", {}, document.activeElement ?? document.body);
  await waitFor(() => !rootMenu(), "the menu to close", 3000).catch(() => {});
  await frames(2);
}

/** The cell nearest the grid's bottom-right corner that is on screen, as client coordinates. */
function cornerPoint(): { x: number; y: number } {
  const g = grid().el.getBoundingClientRect();
  const xMax = Math.min(g.right, window.innerWidth) - 14;
  const yMax = Math.min(g.bottom, window.innerHeight) - 14;
  let best: { x: number; y: number } | null = null;
  for (let col = 60; col >= 0 && !best; col--) {
    for (let r = 300; r >= 0; r--) {
      try {
        const p = cellPoint(r, col);
        if (p.x <= xMax && p.y <= yMax) {
          best = p;
          break;
        }
      } catch {
        /* not on screen */
      }
    }
  }
  if (!best) throw new Error("no cell near the grid corner");
  return best;
}

const inWindow = (r: DOMRect) => r.left >= 0 && r.top >= 0 && r.right <= window.innerWidth && r.bottom <= window.innerHeight;

async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

/** What an app adds to the menu of a cell. */
export interface CellMenuApp {
  /** Which entries it has on the top level, beside cut and clear. */
  entries?: string[];
  /** Its own group, the last row after a separator, by the item's id and what the checks call it. */
  group?: { id: string; name: string };
  /** The words of step `x-cell-menu-1`, which name that group. */
  layout?: { short: string; text: string };
}

const LAYOUT = {
  short: "Menu gọn: tối đa 14 dòng",
  text: "Mở BCTC.xlsx, chuột phải vào ô D3: cấp trên cùng có không quá 14 dòng; Chèn, Xóa, Định dạng, Sắp xếp & lọc là menu con.",
};

export const cellMenu = ({ entries = ["comment", "link"], group, layout: words = LAYOUT }: CellMenuApp = {}): Scenario => ({
  ref: "x-cell-menu",
  title: "Cell menu: compact top level, flyout submenus, the app's own group after a separator, stable hover, inside the window",
  async run(h: Harness) {
    const p = await projectWith(h, "Cell menu QA", [["sort-filter-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };

    const layout = await h.step(
      "x-cell-menu-1",
      words.short,
      words.text,
      async (s) => {
        await openFromTree(FILE);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => version(), "the sheet layout", 20_000);
        await clickCell(2, 3);
        const pt = cellPoint(2, 3);
        await openMenuAt(pt.x, pt.y);
        const rows = topRows();
        const own = rows.filter((r) => r.dataset.itemId !== group?.id);
        s.check(own.length > 0 && own.length <= 14, `the top level has ${own.length} rows${group ? ` besides ${group.name}` : ""} (≤ 14)`);
        const firstBg = rows[0] ? getComputedStyle(rows[0]).backgroundColor : "";
        s.check(/^rgba\(\d+, \d+, \d+, 0\)$|^transparent$/.test(firstBg), `a mouse-opened menu highlights no row; the first row's background is ${firstBg}`);
        for (const id of ["cut", "clear-contents", ...entries]) s.check(!!row(id), `${id} is on the top level`);
        for (const id of ["insert-menu", "delete-menu", "sort-filter-menu", "format-menu"]) s.check(row(id)?.getAttribute("aria-haspopup") === "menu", `${id} is a submenu row`);
        if (group) {
          const block = row(group.id);
          s.check(!!block, `${group.name} is there`);
          s.check(rows[rows.length - 1] === block, `${group.name} is the last row`);
          s.check(block?.previousElementSibling?.getAttribute("role") === "separator", `a separator sits right above ${group.name}`);
        }
        s.check(!!row("copy") && !!row("paste"), "Copy and Paste stay at the top level");
        const sc = row("copy")?.querySelector(".ctx-shortcut")?.getBoundingClientRect();
        const rr = row("copy")?.getBoundingClientRect();
        s.check(!!sc && !!rr && rr.right - sc.right < 16, "the ⌘C hint is right-aligned");
        hover(row("insert-menu")!);
        await waitFor(() => sub(), "the Insert submenu on hover", 3000);
        await frames(3);
        const ids = Array.from(sub()!.querySelectorAll<HTMLElement>("[data-item-id]")).map((e) => e.dataset.itemId);
        s.check(["insert-rows-above", "insert-rows-below", "insert-cols-left", "insert-cols-right"].every((i) => ids.includes(i)), `Insert holds ${ids.join(", ")}`);
        await sleep(250); // let transition-colors finish
        const open = row("insert-menu")!;
        const fg = getComputedStyle(open.querySelector(".ctx-label")!).color;
        const ch = (fg.match(/\d+/g) ?? []).slice(0, 3).map(Number);
        s.check(ch.length === 3 && ch.every((c) => c >= 240), `the blue open row's label is white (${fg} on ${getComputedStyle(open).backgroundColor})`);
        await s.shot("menu");
      },
    );

    await h.step(
      "x-cell-menu-2",
      "Rê chuột qua dòng: chữ không bị lệch",
      "Đưa trỏ vào từng dòng: vị trí ngang của nhãn không đổi (đo trước và sau khi dòng được chọn), và các luật :hover chỉ đổi màu nền.",
      async (s) => {
        if (!layout) throw new Error("the menu did not open");
        for (const id of ["copy", "paste", "insert-menu", ...(group ? [group.id] : [])]) {
          const el = row(id)!;
          const label = el.querySelector<HTMLElement>(".ctx-label")!;
          const before = label.getBoundingClientRect();
          el.focus();
          hover(el);
          await frames(3);
          const after = label.getBoundingClientRect();
          s.check(Math.abs(before.left - after.left) < 0.5 && Math.abs(before.top - after.top) < 0.5, `${id}: the label stays at x=${before.left.toFixed(1)} (now ${after.left.toFixed(1)})`);
        }
        const lefts = topRows().map((r) => Math.round(r.querySelector<HTMLElement>(".ctx-label")!.getBoundingClientRect().left));
        s.check(new Set(lefts).size === 1, `every label starts at one x (${Array.from(new Set(lefts)).join(", ")}), with or without an icon`);
        const moving = /^(padding|margin|border|font|letter-spacing|width|height|transform|gap|left|right|top|bottom)/;
        const bad: string[] = [];
        for (const sheet of Array.from(document.styleSheets)) {
          let rules: CSSRuleList;
          try {
            rules = sheet.cssRules;
          } catch {
            continue;
          }
          for (const r of Array.from(rules)) {
            if (!(r instanceof CSSStyleRule) || !r.selectorText.includes(":hover")) continue;
            const hit = r.selectorText.split(",").some((sel) => {
              try {
                return sel.includes(":hover") && row("copy")!.matches(sel.replace(/:hover/g, ""));
              } catch {
                return false;
              }
            });
            if (!hit) continue;
            for (let i = 0; i < r.style.length; i++) if (moving.test(r.style[i])) bad.push(`${r.selectorText} { ${r.style[i]} }`);
          }
        }
        s.check(bad.length === 0, `no :hover rule on a row moves it${bad.length ? ` (${bad.join("; ")})` : ""}`);
      },
    );

    await h.step(
      "x-cell-menu-3",
      "Bàn phím: → mở, ← và Esc đóng menu con",
      "Chọn dòng Chèn bằng ↓, bấm →: menu con mở và tiêu điểm vào dòng đầu; ← đóng menu con và trả tiêu điểm về dòng Chèn; mở lại bằng Enter, Esc đóng menu con nhưng menu chính còn; Esc lần nữa đóng menu chính.",
      async (s) => {
        if (!layout) throw new Error("the menu did not open");
        await closeMenu();
        const pt = cellPoint(2, 3);
        await openMenuAt(pt.x, pt.y);
        const ins = row("insert-menu")!;
        ins.focus();
        press("ArrowRight", {}, ins);
        await waitFor(() => sub(), "the submenu on →", 3000);
        await frames(3);
        s.check(!!sub()?.contains(document.activeElement), "→ moves the focus into the submenu");
        // The submenu starts with "Insert cells…", then the row and column items.
        const first = document.activeElement?.getAttribute("data-item-id");
        s.check(first === "insert-cells", `→ focuses the first submenu row, Insert cells… (got ${first})`);
        press("ArrowDown", {}, document.activeElement ?? document.body);
        s.check(document.activeElement?.getAttribute("data-item-id") === "insert-rows-above", "↓ moves down inside the submenu");
        press("ArrowLeft", {}, document.activeElement ?? document.body);
        await waitFor(() => !sub(), "the submenu to close on ←", 3000);
        s.check(document.activeElement === ins, "← returns the focus to the Insert row");
        press("Enter", {}, ins);
        await waitFor(() => sub(), "the submenu on Enter", 3000);
        press("Escape", {}, document.activeElement ?? document.body);
        await waitFor(() => !sub(), "the submenu to close on Esc", 3000);
        s.check(!!rootMenu(), "Esc closes only the submenu, the menu stays");
        press("Escape", {}, document.activeElement ?? document.body);
        await waitFor(() => !rootMenu(), "the menu to close", 3000);
        s.check(!rootMenu(), "Esc again closes the menu");
      },
    );

    await h.step(
      "x-cell-menu-4",
      "Sát mép phải và đáy cửa sổ: menu và menu con vẫn nằm trong cửa sổ",
      "Chuột phải ở góc dưới bên phải của lưới: menu nằm trọn trong cửa sổ; mở Sắp xếp & lọc thì menu con lật sang trái và lên trên, vẫn nằm trong cửa sổ.",
      async (s) => {
        if (!layout) throw new Error("the menu did not open");
        await closeMenu();
        const corner = cornerPoint();
        await openMenuAt(corner.x, corner.y);
        const m = rootMenu()!.getBoundingClientRect();
        s.check(inWindow(m), `the menu is inside the window (${Math.round(m.left)}, ${Math.round(m.top)}, ${Math.round(m.right)}, ${Math.round(m.bottom)} of ${window.innerWidth}×${window.innerHeight})`);
        const sf = row("sort-filter-menu")!;
        hover(sf);
        await waitFor(() => sub(), "the Sort & filter submenu", 3000);
        await frames(4);
        const r = sub()!.getBoundingClientRect();
        s.check(inWindow(r), `the submenu is inside the window (${Math.round(r.left)}, ${Math.round(r.top)}, ${Math.round(r.right)}, ${Math.round(r.bottom)})`);
        s.check(r.right <= m.left + 12, `the submenu flipped to the left of the menu (its right ${Math.round(r.right)}, the menu starts at ${Math.round(m.left)})`);
        await s.shot("edge");
        await closeMenu();
      },
    );

    await h.step(
      "x-cell-menu-5",
      "Chèn dòng từ menu con",
      "Chuột phải vào D3, Chèn > Chèn 1 dòng phía trên: file trên đĩa có dòng trống ở dòng 3, mã 120 xuống dòng 4; file hợp lệ.",
      async (s) => {
        if (!layout) throw new Error("the menu did not open");
        await clickCell(2, 3);
        const pt = cellPoint(2, 3);
        const prev = version();
        await openMenuAt(pt.x, pt.y);
        click(row("insert-menu")!);
        const item = await menuItem("insert-rows-above");
        if (item.hasAttribute("disabled")) throw new Error("insert-rows-above is disabled");
        click(item);
        await settle(prev, "the inserted row");
        await sleep(200);
        const t = await displayed(f, 1, 0, 7, 1);
        s.check(t.get("A2")?.text === "110", `A2 reads ${t.get("A2")?.text}`);
        s.check(!t.get("A3")?.text, `A3 is empty (${JSON.stringify(t.get("A3")?.text)})`);
        s.check(t.get("A4")?.text === "120", `A4 reads ${t.get("A4")?.text}`);
        await verified(s, abs, "after the insert");
      },
    );

    await h.step(
      "x-cell-menu-6",
      "Chuột phải tab sheet khác: menu không tự đóng",
      "Dòng 1 của BCTC cao 60 pt, thêm một sheet mới có dòng thường và chọn ô A1 ở đó. Chuột phải vào tab BCTC: menu của tab mở và vẫn còn sau 300 ms.",
      async (s) => {
        if (!layout) throw new Error("the menu did not open");
        await clickCell(0, 0);
        const before = version();
        await host().resizeRows(f, [{ row: 0, height: 60 }], before!);
        await nextVersion(before, "row 1 made higher");
        await frames(4);
        const root = viewerRoot() as HTMLElement;
        const tab = () => Array.from(root.querySelectorAll<HTMLElement>("[data-sheet]")).find((t) => t.dataset.sheet === SHEET);
        const prev = version();
        click(root.querySelector<HTMLElement>('[data-testid="sheet-add"]')!);
        await settle(prev, "the added sheet");
        await sleep(300);
        await clickCell(0, 0);
        await frames(3);
        const t = tab()!.getBoundingClientRect();
        tab()!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: t.left + t.width / 2, clientY: t.top + t.height / 2, button: 2, buttons: 2 }));
        await waitFor(() => row("sheet-color"), "the tab menu", 5000);
        await sleep(300);
        s.check(!!row("sheet-color"), "the tab menu is still open after 300 ms");
        const field = grid().el.querySelector<HTMLTextAreaElement>("textarea.canvas-cell-standby");
        s.check(!!field && field.scrollHeight <= field.clientHeight, `the waiting field cannot scroll (content ${field?.scrollHeight} px in ${field?.clientHeight} px)`);
        await closeMenu();
      },
    );
  },
});

export default cellMenu();
