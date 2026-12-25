/**
 * A number in a cell keeps its value in Vietnamese, where `12,345` is 12.345 and `12.345` is 12345. Three
 * numbers (12.345, -999.125 and 0.12345 as a percentage) are typed with a decimal comma into the
 * empty column E of the synthetic `grid-xlsx` (sheet "Grid", text in A1:C20), then copied to F, cut
 * from F to G, edited with F2, undone and redone, typed over, and replaced. In `dropdown-xlsx`
 * (sheet "Nhập": C2 takes the values of H2:H4) such a number is picked from a cell's list. Last, the signs
 * change while a number is being typed, and a formula is typed with `;`. Every check
 * reads the number in the file, not the text on the screen.
 */
import { byTestId, clickAt, press, testId, typeInto, waitFor, click, sleep } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { a1, cellPoint, clickCell, displayed, grid, gridKey, settle, version, viewerRoot, type SheetFile } from "../grid";
import { host } from "../host";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/So le.xlsx";
const LIST = "desk/Danh sach.xlsx";
const [E, F, G] = [4, 5, 6];
/** Row (0-based), what is typed first, its number, the text F2 shows, that text with a digit changed, its number. */
const NUMBERS = [
  { row: 1, typed: "12,345", value: 12.345, shown: "12,345", edited: "12,346", after: 12.346 },
  { row: 2, typed: "-999,125", value: -999.125, shown: "-999,125", edited: "-999,126", after: -999.126 },
  { row: 3, typed: "12,345%", value: 0.12345, shown: "12,345%", edited: "12,346%", after: 0.12346 },
] as const;

const part = (id: string) => byTestId(id, viewerRoot() as HTMLElement);

/** The number the file has in a cell; NaN when it has none, or a text. */
async function inFile(abs: string, row: number, col: number): Promise<number> {
  const xml = (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
  const m = new RegExp(`<c r="${a1(row, col)}"([^>]*)>(?:(?!</c>).)*?<v>([^<]*)</v>`, "s").exec(xml);
  return m && !/ t="(?:s|str|b|e)"/.test(m[1]) ? Number(m[2]) : NaN;
}

/** Text over what is selected in the open editor, as the browser puts it there. */
function insert(ed: HTMLTextAreaElement, text: string) {
  ed.dispatchEvent(new InputEvent("beforeinput", { bubbles: true, cancelable: true, data: text, inputType: "insertText" }));
  ed.setRangeText(text, ed.selectionStart, ed.selectionEnd, "end");
  ed.dispatchEvent(new InputEvent("input", { bubbles: true, data: text, inputType: "insertText" }));
}

async function editor(row: number, col: number, key: string) {
  await clickCell(row, col);
  await gridKey(key);
  return (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
}

async function enter(ed: HTMLTextAreaElement, what: string) {
  const prev = version();
  press("Enter", {}, ed);
  await settle(prev, what);
}

/** ⌘V with `text` on the clipboard: the native `paste` event the grid listens to. */
async function paste(text: string, what: string) {
  const g = grid();
  g.el.focus({ preventScroll: true });
  const data = new DataTransfer();
  data.setData("text/plain", text);
  const prev = version();
  g.el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
  await settle(prev, what);
}

const scenario: Scenario = {
  ref: "x-stored-values",
  title: "Số trong ô giữ đúng giá trị khi chép, cắt, sửa và thay thế",
  async run(h: Harness) {
    const p = await projectWith(h, "Stored values QA", [["grid-xlsx", FILE], ["dropdown-xlsx", LIST]]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: "Grid" };
    const text = async (row: number, col: number) => (await displayed(f, row, col, 1, 1, "vi")).get(a1(row, col))?.text ?? "";
    const check = async (s: StepContext, row: number, col: number, want: number, what: string, of = abs) => {
      const got = await inFile(of, row, col);
      s.check(got === want, `${what}: ${a1(row, col)} is ${got} in the file (expected ${want})`);
    };
    const verified = async (s: StepContext, of = abs) => {
      const v = await officeVerify(of);
      s.check(v.problems.length === 0, `the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
    };
    const type = async (row: number, col: number, typed: string) => {
      const ed = await editor(row, col, typed.charAt(0));
      ed.setSelectionRange(0, ed.value.length);
      insert(ed, typed);
      await enter(ed, `the typed ${typed}`);
    };
    const was = host().setLanguage("vi");
    try {
      const typed = await h.step(
        "x-stored-values-1",
        "Gõ ba số lẻ với dấu phẩy",
        "Giao diện tiếng Việt. Mở So le.xlsx, gõ 12,345 vào E2, -999,125 vào E3 và 12,345% vào E4: file lưu 12.345, -999.125 và 0.12345.",
        async (s) => {
          await openFromTree(FILE);
          await testId("canvas-sheet-viewer", document, 20_000);
          await waitFor(() => version(), "the sheet layout", 20_000);
          for (const n of NUMBERS) {
            await type(n.row, E, n.typed);
            await check(s, n.row, E, n.value, `${n.typed} typed`);
          }
          await s.shot("typed");
        },
      );
      if (!typed) {
        for (const i of [2, 3, 4, 5, 6, 7, 8, 9]) h.skip(`x-stored-values-${i}`, `x-stored-values-${i}`, "", "skipped: step x-stored-values-1 failed");
        return;
      }

      await h.step("x-stored-values-2", "⌘C rồi ⌘V", "Chép từng ô E2, E3, E4 sang F2, F3, F4: file lưu đúng cùng số.", async (s) => {
        for (const n of NUMBERS) {
          await clickCell(n.row, E);
          await gridKey("c", { meta: true });
          await sleep(150);
          const copied = await text(n.row, E);
          await clickCell(n.row, F);
          await paste(copied, "the paste of the copy");
          await check(s, n.row, F, n.value, "pasted");
          await check(s, n.row, E, n.value, "its source");
        }
        await verified(s);
        await s.shot("copied");
      });

      await h.step("x-stored-values-3", "⌘X rồi ⌘V", "Cắt từng ô F2, F3, F4 sang G2, G3, G4: file lưu đúng cùng số ở cột G, cột F trống.", async (s) => {
        for (const n of NUMBERS) {
          await clickCell(n.row, F);
          await gridKey("x", { meta: true });
          await waitFor(() => part("canvas-cut-ants"), "the marching ants", 3000);
          const cut = await text(n.row, F);
          await clickCell(n.row, G);
          await paste(cut, "the paste of the cut");
          await check(s, n.row, G, n.value, "moved");
          s.check((await text(n.row, F)) === "", `${a1(n.row, F)} is empty`);
        }
        await verified(s);
      });

      await h.step(
        "x-stored-values-4",
        "F2 sửa một chữ số, ⌘Z, ⇧⌘Z",
        "Mở từng ô cột E bằng F2 (ô soạn hiện 12,345, -999,125, 12,345%), sửa thành 12,346, -999,126, 12,346% rồi Enter: file lưu 12.346, -999.126, 0.12346. ⌘Z trả về số cũ, ⇧⌘Z lại ra số mới, đều đọc từ file.",
        async (s) => {
          for (const n of NUMBERS) {
            const ed = await editor(n.row, E, "F2");
            s.check(ed.value === n.shown, `the editor shows ${ed.value} (expected ${n.shown})`);
            // The last digits only: the rest of the number stays.
            const same = n.edited.length - (n.edited.endsWith("%") ? 2 : 1);
            ed.setSelectionRange(same, ed.value.length);
            insert(ed, n.edited.slice(same));
            await enter(ed, "the edited number");
            await check(s, n.row, E, n.after, "edited");
            let prev = version();
            await gridKey("z", { meta: true });
            await settle(prev, "the undo");
            await check(s, n.row, E, n.value, "⌘Z");
            prev = version();
            await gridKey("z", { meta: true, shift: true });
            await settle(prev, "the redo");
            await check(s, n.row, E, n.after, "⇧⌘Z");
          }
          await verified(s);
          await s.shot("edited");
        },
      );

      await h.step(
        "x-stored-values-5",
        "Không sửa gì; chọn hết trong ô rồi gõ số mới",
        "Mở G2 bằng F2 (12,345) rồi Enter: file không đổi. Mở lại, chọn hết và gõ 1.234: dấu chấm là hàng nghìn, file lưu 1234. ⌘Z: 12.345.",
        async (s) => {
          const before = await fileBytes(abs);
          let ed = await editor(1, G, "F2");
          s.check(ed.value === "12,345", `the editor shows ${ed.value}`);
          press("Enter", {}, ed);
          await waitFor(() => !byTestId("canvas-cell-editor"), "the editor to close", 5000);
          await sleep(500);
          s.check(sameBytes(await fileBytes(abs), before), "nothing was changed, and the file is the same");
          ed = await editor(1, G, "F2");
          ed.setSelectionRange(0, ed.value.length);
          insert(ed, "1.234");
          await enter(ed, "the number typed over all of it");
          await check(s, 1, G, 1234, "typed over");
          const prev = version();
          await gridKey("z", { meta: true });
          await settle(prev, "the undo");
          await check(s, 1, G, 12.345, "⌘Z");
        },
      );

      await h.step(
        "x-stored-values-6",
        "Thay thế một phần của số",
        "Ctrl+H, tìm 12,34 thay bằng 13,34, \"Thay tất cả\": E2 là 13.346, G2 là 13.345, E4 là 0.13346, G4 là 0.13345. Tìm 999,12 thay bằng 998,12: E3 là -998.126, G3 là -998.125.",
        async (s) => {
          await clickCell(0, 0);
          press("h", { ctrl: true }, grid().el);
          const find = (await waitFor(() => part("canvas-find"), "the find box", 5000)) as HTMLInputElement;
          const by = (await waitFor(() => part("canvas-replace-input"), "the replace box", 5000)) as HTMLInputElement;
          const replaceAll = async (query: string, replacement: string) => {
            typeInto(find, query);
            typeInto(by, replacement);
            await waitFor(() => /[1-9]/.test(part("canvas-replace-total")?.textContent ?? "") || null, "the match count", 8000);
            await sleep(300);
            const prev = version();
            click(part("canvas-replace-all")!);
            await settle(prev, `the replace of ${query}`);
          };
          await replaceAll("12,34", "13,34");
          await check(s, 1, E, 13.346, "replaced");
          await check(s, 1, G, 13.345, "replaced");
          await check(s, 3, E, 0.13346, "replaced");
          await check(s, 3, G, 0.13345, "replaced");
          await replaceAll("999,12", "998,12");
          await check(s, 2, E, -998.126, "replaced");
          await check(s, 2, G, -998.125, "replaced");
          await verified(s);
          await s.shot("replaced");
        },
      );

      await h.step(
        "x-stored-values-7",
        "Chọn số từ danh sách của ô",
        "Mở Danh sach.xlsx, gõ 12,345 vào H2 và 12,346 vào H3 (nguồn danh sách của C2). Ở C2 bấm Alt+↓ và chọn dòng đầu (12,345): file lưu 12.345. Mở C2 bằng F2, sửa thành 12,346: có trong danh sách nên được nhận, file lưu 12.346; mở lại danh sách thì 12,346 đang được đánh dấu.",
        async (s) => {
          const abs2 = p.abs(LIST);
          await openFromTree(LIST);
          await waitFor(() => grid().sheet?.() === "Nhập" && version(), "the sheet with the list", 20_000);
          await type(1, 7, "12,345");
          await type(2, 7, "12,346");
          await check(s, 1, 7, 12.345, "the first of the list", abs2);
          const openList = async () => {
            await clickCell(1, 2);
            await waitFor(() => part("canvas-validation-btn"), "the ▾ button of C2", 8000);
            press("ArrowDown", { alt: true }, grid().el);
            const list = (await waitFor(() => part("canvas-validation-list"), "the list", 5000)) as HTMLElement;
            await sleep(100);
            return list;
          };
          const first = await openList();
          s.check(/^\s*12,345/.test(first.textContent ?? ""), `the list starts with "${first.textContent?.trim().slice(0, 20)}"`);
          await gridKey("Home");
          const prev = version();
          await gridKey("Enter");
          await settle(prev, "the picked number");
          await check(s, 1, 2, 12.345, "picked", abs2);
          const ed = await editor(1, 2, "F2");
          s.check(ed.value === "12,345", `the editor shows ${ed.value}`);
          ed.setSelectionRange(5, ed.value.length);
          insert(ed, "6");
          await enter(ed, "the edited number, which is in the list");
          await check(s, 1, 2, 12.346, "edited", abs2);
          const again = await openList();
          const marked = again.querySelector(".active")?.textContent?.trim();
          s.check(marked === "12,346", `the list marks "${marked}"`);
          await gridKey("Escape");
          await verified(s, abs2);
          await s.shot("list");
        },
      );

      await h.step(
        "x-stored-values-8",
        "Đổi dấu số khi đang gõ",
        "Ở So le.xlsx gõ 1.234 vào E6, đổi sang tiếng Anh (dấu chấm là dấu thập phân) rồi mới Enter: file lưu 1234 như lúc gõ. ⌘Z rồi ⇧⌘Z: vẫn 1234. F2 hiện 1234; gõ 1.234 lúc này là 1.234.",
        async (s) => {
          await openFromTree(FILE);
          await waitFor(() => grid().sheet?.() === "Grid" && version(), "the first sheet", 20_000);
          const ed = await editor(5, E, "1");
          ed.setSelectionRange(0, ed.value.length);
          insert(ed, "1.234");
          host().setLanguage("en");
          await sleep(500);
          await enter((byTestId("canvas-cell-editor") as HTMLTextAreaElement | null) ?? ed, "the number typed before the change");
          await check(s, 5, E, 1234, "typed before the change");
          let prev = version();
          await gridKey("z", { meta: true });
          await settle(prev, "the undo");
          prev = version();
          await gridKey("z", { meta: true, shift: true });
          await settle(prev, "the redo");
          await check(s, 5, E, 1234, "⇧⌘Z after the change");
          await type(5, E, "1.234");
          await check(s, 5, E, 1.234, "typed after the change");
          await verified(s);
        },
      );

      await h.step(
        "x-stored-values-9",
        "Công thức gõ với dấu chấm phẩy; chép hai vùng",
        "Tiếng Việt, ở So le.xlsx: gõ =IF(G2>1;1,5;2) vào E8, file có IF(G2>1,1.5,2) và giá trị 1.5. ⌘-chọn G2 và G3, ⌘C rồi dán vào E10: file lưu đúng 13.345 và -998.125.",
        async (s) => {
          host().setLanguage("vi");
          await sleep(500);
          await type(7, E, "=IF(G2>1;1,5;2)");
          const xml = (await zipPart(abs, "xl/worksheets/sheet1.xml")) ?? "";
          s.check(xml.includes("<f>IF(G2&gt;1,1.5,2)</f>"), "the file has the formula with commas");
          await check(s, 7, E, 1.5, "its value");
          await clickCell(1, G);
          const p = cellPoint(2, G);
          clickAt(p.x, p.y, { meta: true }, grid().el);
          await gridKey("c", { meta: true });
          await sleep(300);
          const copied = `${await text(1, G)}\n${await text(2, G)}`;
          await clickCell(9, E);
          await paste(copied, "the paste of two ranges");
          await check(s, 9, E, 13.345, "the first range");
          await check(s, 10, E, -998.125, "the second");
          await verified(s);
        },
      );
    } finally {
      host().setLanguage(was);
    }
  },
};

export default scenario;
