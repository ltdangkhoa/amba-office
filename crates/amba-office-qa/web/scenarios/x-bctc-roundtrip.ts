/**
 * A round trip of financial statements through the real UI. The made-up `bctc-roundtrip-xlsx`
 * (`src/fixtures/statements.rs`) has sheets CĐKT, KQKD, LCTT and Data (a 20-line journal with an
 * autofilter and a frozen header). An accountant's session types, points, fills, inserts and
 * deletes rows, pastes values, styles, paints formats, adds / renames / moves a sheet, sorts and
 * filters, replaces, checks the numbers and closes the file. Every step checks its own effect from
 * the host; the last steps read the saved file again from disk (the office verifier, the crate's
 * reader via `qa_office_check`, the XML, and independent readers via `qa_xlsx_readers`) against a
 * model of the session built here.
 *
 * A step that fails because of a known gap stays failed (this scenario measures) and carries a
 * "known gap" note from `KNOWN`, so the report reads as a gap list.
 */
import { invoke } from "@tauri-apps/api/core";
import { currentCopy } from "amba-office-render";
import { menuItem } from "../cellMenu";
import { byTestId, click, clickAt, drag, frames, press, sleep, testId, typeInto, waitFor } from "../dom";
import { closeFile, officeVerify, openFromTree, projectWith, zipPart } from "../files";
import { bar, cellPoint, clickCell, control, displayed, dragCells, engineFormat, grid, gridKey, pickControl, pressControl, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/BCTC-2025.xlsx";
const NEW_SHEET = "Ghi chú";
const NOTE = "Ghi chú: số liệu đã đối chiếu với sổ cái và sao kê ngân hàng ngày 31/12/2025";

/** Steps that fail on a known gap. */
const KNOWN: Record<string, string> = {};

// ─── The model of the session (mirrors `src/fixtures/statements.rs`) ───

type Line = { debit: string; credit: string; amount: number; what: string };
const DEBIT = ["111", "112", "131", "156", "211"];
const CREDIT = ["511", "632", "331"];
const journal = (): Line[] =>
  Array.from({ length: 20 }, (_, i) => {
    const credit = CREDIT[i % 3];
    return { debit: DEBIT[i % 5], credit, amount: (i + 1) * 125_000, what: credit === "511" ? "Bán hàng" : credit === "632" ? "Giá vốn" : "Mua chịu" };
  });
/** The line typed into the inserted row, and the journal index of the deleted row (row 3 of the sheet). */
const TYPED: Line = { debit: "111", credit: "511", amount: 2_000_000, what: "Bán hàng" };
const DELETED = 1;

function model(lines: Line[]) {
  const debit = (a: string) => lines.filter((l) => l.debit === a).reduce((n, l) => n + l.amount, 0);
  const credit = (a: string) => lines.filter((l) => l.credit === a).reduce((n, l) => n + l.amount, 0);
  const now = DEBIT.map(debit);
  const total = now.reduce((a, b) => a + b, 0);
  const revenue = credit("511");
  // SUMPRODUCT((C="511")*D) compares exactly: a typed 511 is a number, not the text "511".
  const revenueText = lines.filter((l) => l.credit === "511" && l !== TYPED).reduce((n, l) => n + l.amount, 0);
  const gross = revenue - credit("632");
  return { now, total, revenue, revenueText, cogs: credit("632"), gross, ratio: Math.round((gross / total) * 10_000) / 10_000, count511: lines.filter((l) => l.credit === "511").length, max: Math.max(...lines.map((l) => l.amount)) };
}
const START = model(journal());
const FINAL = model([...journal().filter((_, i) => i !== DELETED), TYPED]);

// ─── Driving ───

const root = () => viewerRoot() as HTMLElement;
const part = (id: string) => byTestId(id, root());
const tabs = () => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]'));
const tabNames = () => tabs().map((t) => t.dataset.sheet ?? "");
const tabOf = (name: string) => tabs().find((t) => t.dataset.sheet === name) ?? null;
const activeTab = () => tabs().find((t) => t.classList.contains("active"))?.dataset.sheet ?? null;

let projectId = "";
const on = (sheet: string): SheetFile => ({ projectId, path: FILE, sheet });
const num = (c: { value: unknown } | undefined) => (c?.value as { value?: number } | undefined)?.value;
const near = (a: number | undefined, b: number) => a !== undefined && Math.abs(a - b) < 0.005;

async function toSheet(name: string) {
  if (activeTab() === name) return;
  const t = await waitFor(() => tabOf(name), `the tab ${name}`, 5000);
  click(t);
  await waitFor(() => (activeTab() === name && (grid().sheet?.() ?? name) === name) || null, `the sheet ${name} in front`, 8000);
  await sleep(200);
  await frames(2);
}

/** One write by `act`: waits for the file's next version. */
async function wrote(what: string, act: () => Promise<void> | void) {
  const prev = version();
  await act();
  await settle(prev, what);
}

/** Types `text` into a cell as a person does (a key opens the editor, Enter commits). */
async function typeIn(row: number, col: number, text: string) {
  await clickCell(row, col);
  await wrote(`typing ${text}`, async () => {
    press("x", {}, grid().el);
    const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
    ed.value = text;
    ed.dispatchEvent(new Event("input", { bubbles: true }));
    await sleep(100);
    press("Enter", {}, ed);
  });
}

/** Right-clicks cell (row, col) and runs the host menu's item `id`. */
async function menuOn(row: number, col: number, id: string) {
  await clickCell(row, col);
  const p = cellPoint(row, col);
  grid().el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
  let item = await menuItem(id);
  if (item.hasAttribute("disabled")) {
    await sleep(1500);
    item = await menuItem(id);
  }
  if (item.hasAttribute("disabled")) throw new Error(`the menu item ${id} is disabled`);
  click(item);
  await frames(2);
}

/** Opens the Number menu and picks `fb-number-<value>`. */
async function pickNumber(value: string) {
  click(await control("number"));
  const item = await waitFor(() => Array.from(bar().querySelectorAll<HTMLElement>('[data-testid^="fb-number-"]')).find((e) => e.dataset.testid === `fb-number-${value}`) ?? null, `the Number menu entry ${value}`, 3000);
  click(item);
  await frames(2);
}

/** The worksheet part of sheet `name` (workbook.xml → its relationship target). */
async function sheetXml(abs: string, name: string): Promise<string> {
  const wb = (await zipPart(abs, "xl/workbook.xml")) ?? "";
  const rels = (await zipPart(abs, "xl/_rels/workbook.xml.rels")) ?? "";
  const esc = name.replace(/&/g, "&amp;");
  const tag = Array.from(wb.matchAll(/<sheet\b[^>]*>/g)).map((m) => m[0]).find((t) => t.includes(`name="${esc}"`));
  const rid = tag && /r:id="([^"]+)"/.exec(tag)?.[1];
  const rel = rid && Array.from(rels.matchAll(/<Relationship\b[^>]*>/g)).map((m) => m[0]).find((t) => t.includes(`Id="${rid}"`));
  const target = rel && /Target="([^"]+)"/.exec(rel)?.[1];
  if (!target) return "";
  return (await zipPart(abs, target.startsWith("/") ? target.slice(1) : `xl/${target}`)) ?? "";
}

async function fileSheetNames(abs: string): Promise<string[]> {
  const wb = (await zipPart(abs, "xl/workbook.xml")) ?? "";
  return Array.from(wb.matchAll(/<sheet\b[^>]*name="([^"]*)"/g)).map((m) => m[1].replace(/&amp;/g, "&"));
}

async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

/** The totals every statement shows now, from the host. */
async function totals() {
  const c = await displayed(on("CĐKT"), 2, 2, 6, 1);
  const k = await displayed(on("KQKD"), 2, 1, 5, 3);
  const l = await displayed(on("LCTT"), 2, 1, 6, 2);
  return {
    c3: num(c.get("C3")), c4: num(c.get("C4")), c8: num(c.get("C8")),
    b3: num(k.get("B3")), b4: num(k.get("B4")), b5: num(k.get("B5")), b6: num(k.get("B6")), b7: num(k.get("B7")), c5: num(k.get("C5")), d5: num(k.get("D5")),
    l3: num(l.get("B3")), l5: num(l.get("B5")), l8: num(l.get("B8")),
    c3f: c.get("C3")?.formula ?? "", l8f: l.get("B8")?.formula ?? "", d5f: k.get("D5")?.formula ?? null, c5f: k.get("C5")?.formula ?? "",
  };
}

/** What an app says in its own words, and what it adds at the end. */
export interface RoundtripApp {
  /** The words of step `x-bctc-16`, which name the readers the app has. */
  readers?: { short: string; text: string };
  /** Runs after the last step. */
  last?: (h: Harness) => void;
}

const READERS = { short: "Hai bộ đọc độc lập thấy đúng số", text: "Hai bộ đọc độc lập đọc bản sao: CĐKT!C3/C4/C8, KQKD!B3/B4/B5/C5/D5/B7, LCTT!B3/B5/B8 khớp mô hình của buổi sửa." };

export const bctcRoundtrip = ({ readers = READERS, last }: RoundtripApp = {}): Scenario => ({
  ref: "x-bctc-roundtrip",
  title: "BCTC round trip: một buổi làm việc của kế toán, lưu, đọc lại",
  async run(h: Harness) {
    const p = await projectWith(h, "BCTC round trip QA", [["bctc-roundtrip-xlsx", FILE]]);
    projectId = p.project.id;
    const abs = p.abs(FILE);

    /** A step whose failure is annotated from `KNOWN`. */
    const step = (id: string, short: string, text: string, body: (s: StepContext) => Promise<void>) =>
      h.step(id, short, text, async (s) => {
        let thrown = false;
        try {
          await body(s);
        } catch (e) {
          thrown = true;
          throw e;
        } finally {
          if (KNOWN[id] && (thrown || s.checks.some((c) => !c.ok))) s.note(`known gap: ${KNOWN[id]}`);
        }
      });

    const opened = await step("x-bctc-1", "Mở BCTC: 4 sheet, ô cố định, bộ lọc, công thức đúng", "Mở BCTC-2025.xlsx: tab CĐKT, KQKD, LCTT, Data; CĐKT cố định 2 dòng đầu; Data có nút ▾ lọc; CĐKT!C8, KQKD!B5, LCTT!B3 hiện đúng tổng của sổ.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      await waitFor(() => tabs().length === 4 || null, "four sheet tabs", 8000);
      s.check(tabNames().join(",") === "CĐKT,KQKD,LCTT,Data", `tabs ${tabNames().join(", ")}`);
      const t = await totals();
      s.check(t.c8 === START.total && t.b5 === START.gross && t.l3 === START.now[0], `C8 ${t.c8}, KQKD!B5 ${t.b5}, LCTT!B3 ${t.l3}`);
      s.check(near(t.b6, START.ratio) && t.b7 === START.count511 && t.l8 === START.revenue, `ROUND ${t.b6}, COUNTIFS ${t.b7}, SUMPRODUCT ${t.l8}`);
      await toSheet("Data");
      await waitFor(() => root().querySelectorAll('[data-testid="canvas-filter-btn"]').length === 5 || null, "five ▾ on Data", 8000).catch(() => null);
      s.check(root().querySelectorAll('[data-testid="canvas-filter-btn"]').length === 5, "Data shows five ▾ filter buttons");
      await s.shot("opened");
    });
    if (!opened) {
      for (const id of ["2", "3", "4", "5", "6", "6b", "9b", "10b", "13b", ...Array.from({ length: 11 }, (_, i) => String(i + 7))]) h.skip(`x-bctc-${id}`, `x-bctc-${id}`, "", "skipped: step x-bctc-1 failed");
      return;
    }

    await step("x-bctc-2", "Chèn dòng trong sổ: SUMIFS ở sheet khác giãn theo, gõ bút toán mới", "Ở Data, chuột phải dòng 11 → Chèn dòng bên dưới, gõ dòng 12: 111 / 511 / 2000000 / Bán hàng. CĐKT!C3 đổi thành SUMIFS(Data!$D$2:$D$22,…) và cộng thêm 2.000.000; autoFilter giãn tới E22.", async (s) => {
      await toSheet("Data");
      await wrote("insert a row", () => menuOn(10, 0, "insert-rows-below"));
      await typeIn(11, 1, "111");
      await typeIn(11, 2, "511");
      await typeIn(11, 3, "2000000");
      await typeIn(11, 4, "Bán hàng");
      const d = await displayed(on("Data"), 11, 1, 1, 4);
      s.check(d.get("B12")?.text === "111" && num(d.get("D12")) === 2_000_000, `row 12 reads ${d.get("B12")?.text} / ${d.get("C12")?.text} / ${d.get("D12")?.text}`);
      const t = await totals();
      s.check(t.c3f.includes("$D$2:$D$22") && t.c3f.includes("$B$2:$B$22"), `CĐKT!C3 = ${t.c3f}`);
      s.check(t.l8f.includes("$C$2:$C$22"), `LCTT!B8 = ${t.l8f}`);
      s.check(t.c3 === START.now[0] + 2_000_000, `CĐKT!C3 = ${t.c3} (want ${START.now[0] + 2_000_000})`);
      s.check(t.b3 === START.revenue + 2_000_000, `KQKD!B3 = ${t.b3}`);
      const xml = await sheetXml(abs, "Data");
      s.check(/<autoFilter ref="A1:E22"/.test(xml), `autoFilter ${/<autoFilter ref="([^"]+)"/.exec(xml)?.[1]}`);
      await verified(s, abs, "after the insert");
    });

    await step("x-bctc-3", "Gõ công thức bằng cách bấm ô (KQKD!C5 = B3-B4)", "Ở KQKD chọn C5, gõ = rồi bấm B3, gõ -, bấm B4, Enter: C5 = B3-B4 bằng lợi nhuận gộp.", async (s) => {
      await toSheet("KQKD");
      await clickCell(4, 2);
      await wrote("the pointed formula", async () => {
        press("=", {}, grid().el);
        const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
        const set = (text: string) => {
          ed.focus();
          ed.value = text;
          ed.setSelectionRange(text.length, text.length);
          ed.dispatchEvent(new Event("input", { bubbles: true }));
        };
        set("=");
        await sleep(100);
        await clickCell(2, 1);
        await waitFor(() => (ed.value === "=B3" ? true : null), `B3 in the formula (${ed.value})`, 4000);
        set("=B3-");
        await sleep(100);
        await clickCell(3, 1);
        await waitFor(() => (ed.value === "=B3-B4" ? true : null), `B4 in the formula (${ed.value})`, 4000);
        press("Enter", {}, ed);
      });
      const t = await totals();
      s.check(t.c5f === "B3-B4" && t.c5 === t.b5, `C5 = ${t.c5f} → ${t.c5} (B5 ${t.b5})`);
      // A formula typed into a General cell takes its first reference's number format.
      const [b3f, c5f] = [await engineFormat(on("KQKD"), 2, 1), await engineFormat(on("KQKD"), 4, 2)];
      const k = await displayed(on("KQKD"), 4, 1, 1, 2);
      s.check(c5f.numFormat === b3f.numFormat && k.get("C5")?.text === k.get("B5")?.text, `C5 format ${c5f.numFormat} (B3 ${b3f.numFormat}), shows ${k.get("C5")?.text} like B5 ${k.get("B5")?.text}`);
    });

    await step("x-bctc-4", "Kéo nút điền: F2 = D2*10% điền xuống F6", "Ở Data gõ F2 = D2*10%, kéo nút điền tới F6: F6 = D6*10%.", async (s) => {
      await toSheet("Data");
      await typeIn(1, 5, "=D2*10%");
      await clickCell(1, 5);
      await sleep(300);
      const handle = await testId("canvas-fill-handle", root(), 3000);
      const r = handle.getBoundingClientRect();
      const to = cellPoint(5, 5);
      await wrote("the fill", () => drag(handle, r.left + r.width / 2, r.top + r.height / 2, to.x, to.y));
      const d = await displayed(on("Data"), 1, 3, 5, 3);
      s.check(d.get("F6")?.formula === "D6*10%", `F6 = ${d.get("F6")?.formula}`);
      s.check(near(num(d.get("F6")), (num(d.get("D6")) ?? 0) * 0.1), `F6 shows ${d.get("F6")?.text}`);
    });

    await step("x-bctc-5", "Xoá dòng 3 của sổ: công thức co lại, tổng đúng", "Chuột phải dòng 3 → Xoá dòng: CĐKT!C3 trở về SUMIFS(Data!$D$2:$D$21,…), CĐKT!C4 (112) giảm 250.000, KQKD!B4 giảm 250.000, F2:F5 vẫn trỏ đúng dòng của mình.", async (s) => {
      await toSheet("Data");
      await wrote("delete a row", () => menuOn(2, 0, "delete-rows"));
      const t = await totals();
      s.check(t.c3f.includes("$D$2:$D$21"), `CĐKT!C3 = ${t.c3f}`);
      s.check(t.c4 === FINAL.now[1] && t.b4 === FINAL.cogs, `CĐKT!C4 = ${t.c4} (want ${FINAL.now[1]}), KQKD!B4 = ${t.b4} (want ${FINAL.cogs})`);
      const d = await displayed(on("Data"), 1, 5, 5, 1);
      s.check(d.get("F3")?.formula === "D3*10%" && d.get("F5")?.formula === "D5*10%" && !d.get("F6")?.formula, `F3 ${d.get("F3")?.formula}, F5 ${d.get("F5")?.formula}, F6 ${d.get("F6")?.formula ?? "empty"}`);
      const xml = await sheetXml(abs, "Data");
      s.check(/<autoFilter ref="A1:E21"/.test(xml), `autoFilter ${/<autoFilter ref="([^"]+)"/.exec(xml)?.[1]}`);
    });

    await step("x-bctc-6", "Sao chép, dán giá trị (KQKD!B5 → D5)", "Ở KQKD chuột phải B5 → Sao chép, chọn D5, ⌘⇧V (dán giá trị): D5 là số (không có công thức) bằng lợi nhuận gộp.", async (s) => {
      await toSheet("KQKD");
      await menuOn(4, 1, "copy");
      await sleep(300);
      const copy = currentCopy();
      s.must(!!copy, "the grid remembers its copy");
      await clickCell(4, 3);
      // ⌘⇧V and the `paste` event the WebView sends with the clipboard's text (as x-edit-core-5);
      // x-bctc-6b drives the menu's "Dán giá trị".
      await wrote("paste values", () => {
        const g = grid();
        g.el.focus({ preventScroll: true });
        press("v", { meta: true, shift: true }, g.el);
        const data = new DataTransfer();
        data.setData("text/plain", copy!.text);
        g.el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
      });
      const t = await totals();
      s.check(t.d5f == null && t.d5 === FINAL.gross, `D5 = ${t.d5} (formula ${t.d5f ?? "none"}, want ${FINAL.gross})`);
    });

    await step("x-bctc-6b", "Dán giá trị bằng menu chuột phải (KQKD!B4 → E5)", "Ở KQKD chuột phải B4 → Sao chép, chuột phải E5 → Dán giá trị: E5 là số (không có công thức) bằng giá vốn, không cần bấm nút Dán của hệ thống.", async (s) => {
      await toSheet("KQKD");
      const cogs = (await totals()).b4;
      await menuOn(3, 1, "copy");
      await sleep(300);
      s.must(!!currentCopy(), "the grid remembers its copy");
      // The grid's own copy pastes from memory, without navigator.clipboard.read().
      await wrote("paste values from the menu", () => menuOn(4, 4, "paste-values"));
      const e5 = (await displayed(on("KQKD"), 4, 4, 1, 1)).get("E5");
      s.check(!e5?.formula && num(e5) === cogs, `E5 = ${num(e5)} (formula ${e5?.formula ?? "none"}, want ${cogs})`);
    });

    await step("x-bctc-7", "Nghiêng, khung đậm, định dạng ₫ trên CĐKT; % trên KQKD", "Ở CĐKT chọn A8:D8 (dòng tổng, đã đậm), ⌘I, Khung → Viền ngoài đậm; chọn C3:D8 → Số → #,##0 \"₫\". Ở KQKD chọn B6 → Số → %.", async (s) => {
      await toSheet("CĐKT");
      await dragCells(7, 0, 7, 3);
      await wrote("italic", () => gridKey("i", { meta: true }));
      await wrote("borders", () => pickControl("borders", "thickOutside"));
      await dragCells(2, 2, 7, 3);
      await wrote("dong", () => pickNumber('code:#,##0 "₫"'));
      const a8 = await engineFormat(on("CĐKT"), 7, 0);
      const c3 = await engineFormat(on("CĐKT"), 2, 2);
      s.check(a8.bold && a8.italic, `A8 bold ${a8.bold}, italic ${a8.italic}`);
      s.check(c3.numFormat.includes("₫"), `C3 format ${c3.numFormat}`);
      const c = await displayed(on("CĐKT"), 2, 2, 1, 1);
      s.check(/₫/.test(c.get("C3")?.text ?? ""), `C3 shows ${c.get("C3")?.text}`);
      await toSheet("KQKD");
      await clickCell(5, 1);
      await wrote("percent", () => pickNumber("percent"));
      const b6 = await engineFormat(on("KQKD"), 5, 1);
      s.check(b6.numFormat.includes("%"), `B6 format ${b6.numFormat}`);
    });

    await step("x-bctc-8", "Gộp ô và xuống dòng cho ghi chú dài (LCTT A10:C10)", "Ở LCTT gõ ghi chú dài vào A10, chọn A10:C10, bấm Gộp ô rồi Xuống dòng: A10:C10 gộp, ô xuống dòng.", async (s) => {
      await toSheet("LCTT");
      await typeIn(9, 0, NOTE);
      await dragCells(9, 0, 9, 2);
      await wrote("merge", () => pressControl("merge"));
      await clickCell(9, 0);
      await wrote("wrap", () => pressControl("wrap"));
      const a10 = await engineFormat(on("LCTT"), 9, 0);
      s.check(!!a10.merged && a10.merged.lastCol === 2, `A10 merged ${JSON.stringify(a10.merged)}`);
      s.check(a10.wrap, `A10 wrap ${a10.wrap}`);
    });

    await step("x-bctc-9", "Chổi định dạng: A8 → B3 trên CĐKT", "Ở CĐKT chọn A8 (đậm nghiêng, khung đậm), bấm Chổi định dạng, bấm B3: B3 đậm nghiêng, chữ giữ nguyên.", async (s) => {
      await toSheet("CĐKT");
      await clickCell(7, 0);
      await pressControl("painter");
      await wrote("paint", () => clickCell(2, 1));
      const b3 = await engineFormat(on("CĐKT"), 2, 1);
      const d = await displayed(on("CĐKT"), 2, 1, 1, 1);
      s.check(b3.bold && b3.italic && d.get("B3")?.text === "Tiền mặt", `B3 bold ${b3.bold}, italic ${b3.italic}, text ${d.get("B3")?.text}`);
    });

    await step("x-bctc-9b", "Gạch chân, phông, cỡ chữ, màu chữ, căn giữa (LCTT!A3)", "Ở LCTT chọn A3, bấm Gạch chân, chọn phông Times New Roman, cỡ 14, màu chữ đỏ, Căn giữa: đọc lại file thấy A3 gạch chân, Times New Roman 14, chữ đỏ, căn giữa, chữ giữ nguyên.", async (s) => {
      await toSheet("LCTT");
      await clickCell(2, 0);
      await wrote("underline", () => pressControl("underline"));
      for (const [id, value] of [["font", "Times New Roman"], ["size", "14"]]) {
        await wrote(id, async () => {
          const box = (await control(id)) as HTMLInputElement;
          box.focus();
          box.value = value;
          box.dispatchEvent(new Event("input", { bubbles: true }));
          box.dispatchEvent(new Event("change", { bubbles: true }));
        });
      }
      await wrote("font colour", () => pickControl("fontColor", "FF0000", true));
      await wrote("centre", () => pickControl("align", "center"));
      const r = await invoke<{ problems: string[]; cells: Array<{ format?: { underline: boolean; hAlign: string; fontName: string; fontSize: number; fontColor: string | null } | null; error?: string | null }> }>("qa_office_check", { path: abs, cells: [{ sheet: "LCTT", row: 2, col: 0 }] });
      const f = r.cells[0]?.format;
      s.check(!!f?.underline, `A3 underline ${f?.underline}`);
      s.check(f?.fontName === "Times New Roman" && f?.fontSize === 14, `A3 font ${f?.fontName} ${f?.fontSize}`);
      s.check(/FF0000$/i.test(f?.fontColor ?? ""), `A3 font colour ${f?.fontColor}`);
      s.check(f?.hAlign === "center", `A3 alignment ${f?.hAlign}`);
      const d = await displayed(on("LCTT"), 2, 0, 1, 1);
      s.check(d.get("A3")?.text === "Tiền mặt cuối kỳ", `A3 text ${d.get("A3")?.text}`);
    });

    await step("x-bctc-10", "Thêm sheet, đổi tên \"Ghi chú\", dời sang trái", "Bấm +, nhấp đúp tab mới, gõ \"Ghi chú\", Enter; chuột phải → Dời sang trái. workbook.xml theo đúng thứ tự tab; công thức CĐKT/KQKD/LCTT không đổi.", async (s) => {
      const before = tabNames();
      await wrote("add a sheet", () => click(part("sheet-add")!));
      await frames(2);
      const added = tabNames().find((n) => !before.includes(n));
      s.must(!!added, `a new tab (${tabNames().join(", ")})`);
      tabOf(added!)!.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true }));
      const input = (await waitFor(() => root().querySelector<HTMLInputElement>('[data-testid="sheet-rename-input"]'), "the rename field", 4000)) as HTMLInputElement;
      typeInto(input, NEW_SHEET);
      await frames(2);
      await wrote("rename", () => press("Enter", {}, input));
      s.check(tabNames().includes(NEW_SHEET), `tabs ${tabNames().join(", ")}`);
      const at = tabNames().indexOf(NEW_SHEET);
      const t = tabOf(NEW_SHEET)!.getBoundingClientRect();
      tabOf(NEW_SHEET)!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: t.left + t.width / 2, clientY: t.top + t.height / 2, button: 2, buttons: 2 }));
      const item = await waitFor(() => document.querySelector<HTMLElement>('[data-item-id="sheet-move-left"]'), "Move left", 5000);
      await wrote("move left", () => click(item));
      s.check(tabNames().indexOf(NEW_SHEET) === at - 1, `after Move left: ${tabNames().join(", ")}`);
      const names = await fileSheetNames(abs);
      s.check(names.join(",") === tabNames().join(","), `workbook.xml order ${names.join(", ")}`);
      const tt = await totals();
      s.check(tt.c8 === FINAL.total && tt.b5 === FINAL.gross, `totals unchanged (C8 ${tt.c8}, B5 ${tt.b5})`);
    });

    await step("x-bctc-10b", "Màu tab sheet: KQKD xanh lá", "Chuột phải tab KQKD → Màu tab → xanh lá (#00B050): tab có viền màu, file ghi <tabColor rgb=\"FF00B050\"/> cho KQKD.", async (s) => {
      const t = tabOf("KQKD")!.getBoundingClientRect();
      tabOf("KQKD")!.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: t.left + t.width / 2, clientY: t.top + t.height / 2, button: 2, buttons: 2 }));
      click(await waitFor(() => document.querySelector<HTMLElement>('[data-item-id="sheet-color"]'), "Tab colour", 5000));
      const swatch = await waitFor(() => root().querySelector<HTMLElement>('[data-testid="sheet-color"][data-color="00B050"]'), "the green swatch", 5000);
      await wrote("tab colour", () => click(swatch));
      s.check((tabOf("KQKD")?.getAttribute("style") ?? "").includes("#00B050"), `the KQKD tab style: ${tabOf("KQKD")?.getAttribute("style")}`);
      const xml = await sheetXml(abs, "KQKD");
      s.check(/<tabColor rgb="FF00B050"\/>/i.test(xml), `KQKD ${/<tabColor[^>]*>/.exec(xml)?.[0] ?? "has no tabColor"}`);
      await verified(s, abs, "after the tab colour");
    });

    await step("x-bctc-11", "Sắp xếp sổ theo Số tiền giảm dần: tổng không đổi", "Ở Data chuột phải D2 → Sắp xếp giảm dần: D2 là bút toán lớn nhất, D giảm dần, các tổng trên CĐKT/KQKD/LCTT giữ nguyên, F2 = 10% của D2.", async (s) => {
      await toSheet("Data");
      await wrote("sort", () => menuOn(1, 3, "sort-desc"));
      const d = await displayed(on("Data"), 1, 1, 20, 5);
      const amounts = Array.from({ length: 20 }, (_, i) => num(d.get(`D${i + 2}`)) ?? -1);
      s.check(amounts[0] === FINAL.max && amounts.every((a, i) => i === 0 || a <= amounts[i - 1]), `D2:D21 ${amounts.slice(0, 5).join(", ")}…`);
      s.check(d.get("B2")?.text === "211" || d.get("B2")?.text === DEBIT[19 % 5], `B2 moved with its row (${d.get("B2")?.text})`);
      s.check(near(num(d.get("F2")), FINAL.max * 0.1), `F2 = ${d.get("F2")?.formula} → ${d.get("F2")?.text}`);
      const t = await totals();
      s.check(t.c8 === FINAL.total && t.b3 === FINAL.revenue && t.b4 === FINAL.cogs && t.l8 === FINAL.revenueText, `C8 ${t.c8}/${FINAL.total}, B3 ${t.b3}/${FINAL.revenue}, B4 ${t.b4}/${FINAL.cogs}, LCTT!B8 ${t.l8}`);
      await verified(s, abs, "after the sort");
    });

    await step("x-bctc-12", "Lọc TK Có: bỏ 632, các dòng giá vốn bị ẩn", "Bấm ▾ ở cột TK Có, bỏ chọn 632, OK: 6 dòng giá vốn ẩn trong file, autoFilter ghi filterColumn; các tổng (SUMIFS) không đổi.", async (s) => {
      await toSheet("Data");
      const btn = await waitFor(() => root().querySelector<HTMLElement>('[data-testid="canvas-filter-btn"][data-col="2"]'), "the ▾ of TK Có", 8000);
      const r = btn.getBoundingClientRect();
      clickAt(r.left + r.width / 2, r.top + r.height / 2);
      const items = () => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="canvas-filter-item"]'));
      await waitFor(() => items().length > 1 || null, "the filter values", 8000);
      const it = items().find((e) => e.textContent?.trim() === "632");
      s.must(!!it, `632 in the list (${items().map((e) => e.textContent?.trim()).join(", ")})`);
      click(it!);
      await frames(2);
      await wrote("the filter", () => click(part("canvas-filter-ok")!));
      const xml = await sheetXml(abs, "Data");
      const hidden = Array.from(xml.matchAll(/<row\b[^>]*>/g)).filter((m) => /\bhidden="(1|true)"/.test(m[0])).length;
      s.check(hidden === 6, `${hidden} hidden rows (want 6)`);
      s.check(/<filterColumn colId="2">/.test(xml), "autoFilter has a filter on column C");
      const t = await totals();
      s.check(t.b4 === FINAL.cogs, `KQKD!B4 still ${t.b4}`);
    });

    await step("x-bctc-13", "Tìm và thay: \"Bán hàng\" → \"Doanh thu bán hàng\"", "Ở Data bấm Ctrl+H, tìm \"Bán hàng\", thay \"Doanh thu bán hàng\", Thay tất cả: đã thay 8 ô.", async (s) => {
      await toSheet("Data");
      await clickCell(0, 0);
      press("h", { ctrl: true }, grid().el);
      const find = (await waitFor(() => part("canvas-find"), "the find box", 5000)) as HTMLInputElement;
      typeInto(find, "Bán hàng");
      typeInto((await waitFor(() => part("canvas-replace-input"), "the replace box", 5000)) as HTMLInputElement, "Doanh thu bán hàng");
      await waitFor(() => /\d/.test(part("canvas-replace-total")?.textContent ?? "") || null, "the match count", 8000);
      await sleep(150);
      await wrote("replace all", () => click(part("canvas-replace-all")!));
      const status = await waitFor(() => /(Đã thay|Replaced) \d/.test(part("canvas-replace-status")?.textContent ?? "") && part("canvas-replace-status")?.textContent, "the count", 5000).catch(() => "");
      s.check(/(Đã thay|Replaced) 8\b/.test(String(status)), `status "${status}"`);
      press("Escape", {}, find);
      await frames(2);
    });

    await step("x-bctc-13b", "EOMONTH và TEXT tính lại sau khi sửa (LCTT!B6, C6)", "Ở LCTT gõ B6 = EOMONTH(DATE(2026,2,1),0): B6 hiện 28/02/2026 (giữ dạng ngày), C6 = TEXT(B6,\"dd/mm/yyyy\") tự đổi thành \"28/02/2026\"; calamine đọc file thấy cùng giá trị.", async (s) => {
      await toSheet("LCTT");
      await typeIn(5, 1, "=EOMONTH(DATE(2026,2,1),0)");
      const want = 46081; // 28/02/2026
      const d = await displayed(on("LCTT"), 5, 1, 1, 2);
      s.check(num(d.get("B6")) === want && /28/.test(d.get("B6")?.text ?? "") && /2026/.test(d.get("B6")?.text ?? ""), `B6 = ${num(d.get("B6"))}, shows ${d.get("B6")?.text}`);
      s.check(d.get("C6")?.text === "28/02/2026", `C6 shows ${d.get("C6")?.text}`);
      const r = await invoke<{ calamine: Record<string, string> }>("qa_xlsx_readers", { path: abs, cells: ["LCTT!B6", "LCTT!C6"] });
      // calamine reads a date cell as a date (`2026-02-28…`) or its serial.
      const b6 = r.calamine["LCTT!B6"] ?? "";
      s.check((Number(b6) === want || b6.startsWith("2026-02-28")) && r.calamine["LCTT!C6"] === "28/02/2026", `saved B6 ${r.calamine["LCTT!B6"]}, C6 ${r.calamine["LCTT!C6"]}`);
    });

    await step("x-bctc-14", "Kiểm số: không có ô lệch sau buổi sửa", "Bấm ⋯ → Kiểm số: thanh ghi \"Không có ô lệch\" (giá trị đã lưu khớp với tính lại ở mọi sheet).", async (s) => {
      await toSheet("CĐKT");
      await host().checkNumbers();
      await waitFor(() => (part("canvas-numcheck") && !part("canvas-numcheck-text")?.textContent?.includes("…")) || null, "the check result", 20_000);
      const n = part("canvas-numcheck")?.getAttribute("data-count");
      s.check(n === "0", `${n} cells differ: "${part("canvas-numcheck-text")?.textContent?.trim()}"`);
      s.note(`unchecked cells: ${part("canvas-numcheck-unchecked")?.textContent ?? "0"}`);
      await s.shot("kiemso");
    });

    await step("x-bctc-15", "Đóng file; đọc lại từ đĩa bằng mô hình của crate: định dạng, gộp ô, cấu trúc", "Đóng tab. qa_office_check đọc lại file: không lỗi; CĐKT!A8 đậm nghiêng có khung đậm, C3 dạng ₫, B3 đậm nghiêng; KQKD!B6 dạng %; LCTT A10:C10 gộp và xuống dòng; CĐKT vẫn cố định 2 dòng, Data cố định 1 dòng; thứ tự sheet giữ nguyên.", async (s) => {
      const tabsBefore = tabNames();
      await closeFile(FILE);
      await verified(s, abs, "the saved file");
      const probes = [
        { sheet: "CĐKT", row: 7, col: 0 }, { sheet: "CĐKT", row: 2, col: 2 }, { sheet: "CĐKT", row: 2, col: 1 },
        { sheet: "KQKD", row: 5, col: 1 }, { sheet: "LCTT", row: 9, col: 0 },
      ];
      type Probe = { sheet: string; row: number; col: number; format?: { bold: boolean; italic: boolean; numFormat: string; merged: { lastCol: number } | null } | null; border?: { bottom?: { style: string } } | null; error?: string | null };
      const r = await invoke<{ problems: string[]; notes: string[]; cells: Probe[] }>("qa_office_check", { path: abs, cells: probes });
      s.check(r.problems.length === 0, `re-read problems: ${r.problems.join("; ") || "none"}`);
      const [a8, c3, b3, b6, a10] = r.cells;
      s.check(!!a8?.format?.bold && !!a8?.format?.italic && !!a8?.border?.bottom && a8.border.bottom.style !== "thin", `CĐKT!A8 bold ${a8?.format?.bold}, italic ${a8?.format?.italic}, bottom border ${a8?.border?.bottom?.style}`);
      s.check(!!c3?.format?.numFormat.includes("₫"), `CĐKT!C3 ${c3?.format?.numFormat}`);
      s.check(!!b3?.format?.bold && !!b3?.format?.italic, `CĐKT!B3 bold ${b3?.format?.bold}, italic ${b3?.format?.italic}`);
      s.check(!!b6?.format?.numFormat.includes("%"), `KQKD!B6 ${b6?.format?.numFormat}`);
      s.check(a10?.format?.merged?.lastCol === 2, `LCTT!A10 merged ${JSON.stringify(a10?.format?.merged)}`);
      const cdkt = await sheetXml(abs, "CĐKT");
      const data = await sheetXml(abs, "Data");
      const lctt = await sheetXml(abs, "LCTT");
      s.check(/<pane\b[^>]*ySplit="2"[^>]*state="frozen"/.test(cdkt), "CĐKT keeps its 2 frozen rows");
      s.check(/<pane\b[^>]*ySplit="1"[^>]*state="frozen"/.test(data), "Data keeps its frozen header");
      s.check(/<mergeCell ref="A10:C10"\/>/.test(lctt) && /<mergeCell ref="A1:C1"\/>/.test(lctt), "LCTT keeps A1:C1 and has A10:C10 merged");
      s.check(/<autoFilter ref="A1:E21">/.test(data), `Data autoFilter ${/<autoFilter ref="([^"]+)"/.exec(data)?.[1]}`);
      const names = await fileSheetNames(abs);
      s.check(names.join(",") === tabsBefore.join(","), `sheets ${names.join(", ")}`);
      s.check(/<c r="C3"[^>]*><f>SUMIFS\(Data!\$D\$2:\$D\$21,Data!\$B\$2:\$B\$21,A3\)<\/f>/.test(cdkt), "CĐKT!C3 keeps its re-pointed SUMIFS");
    });

    await step("x-bctc-16", readers.short, readers.text, async (s) => {
      const want: Record<string, number> = {
        "CĐKT!C3": FINAL.now[0], "CĐKT!C4": FINAL.now[1], "CĐKT!C8": FINAL.total,
        "KQKD!B3": FINAL.revenue, "KQKD!B4": FINAL.cogs, "KQKD!B5": FINAL.gross, "KQKD!C5": FINAL.gross, "KQKD!D5": FINAL.gross, "KQKD!B7": FINAL.count511,
        "LCTT!B3": FINAL.now[0], "LCTT!B5": FINAL.now[0] + FINAL.gross, "LCTT!B8": FINAL.revenueText,
      };
      const cells = Object.keys(want);
      const r = await invoke<{ calamine: Record<string, string>; converted?: Record<string, string> | null; convertedSkip?: string | null }>("qa_xlsx_readers", { path: abs, cells });
      const off = (got: Record<string, string>) => cells.filter((c) => Math.abs(Number(got[c]) - want[c]) > 0.005).map((c) => `${c}=${got[c]} (want ${want[c]})`);
      const cal = off(r.calamine);
      s.check(cal.length === 0, `calamine: ${cal.join("; ") || "all match"}`);
      if (r.converted) {
        const x = off(r.converted);
        s.check(x.length === 0, `converted copy: ${x.join("; ") || "all match"}`);
      } else s.check(false, `the converter did not run: ${r.convertedSkip}`);
    });

    last?.(h);
  },
});

export default bctcRoundtrip();
