/**
 * Find and replace in the canvas grid, against the real app on the synthetic
 * `replace-xlsx` (sheet "Bảng": Tên B2:B6 = Tiền mặt, Tiền gửi, Phải thu, Tiền vay, Hàng tồn;
 * Số dư C2:C6 = 100..500; D2 = SUM(C2:C6), E2 = C2*2). The steps use the real controls: Ctrl+H,
 * the find box, the replace box and its buttons, ⌘Z in the grid. Every check reads the file
 * back from the host and the Office verifier.
 */
import { byTestId, click, press, sleep, testId, typeInto, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import { clickCell, displayed, grid, gridKey, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/Replace.xlsx";
const SHEET = "Bảng";
const SHEET_XML = "xl/worksheets/sheet1.xml";

const root = () => viewerRoot() as HTMLElement;
const part = (id: string) => byTestId(id, root());
const field = (id: string) => part(id) as HTMLInputElement | null;

/** The Tên column (B2:B6) as the file on disk shows it. */
async function names(f: SheetFile): Promise<string[]> {
  const t = await displayed(f, 1, 1, 5, 1);
  return [2, 3, 4, 5, 6].map((r) => t.get(`B${r}`)?.text ?? "");
}

const ORIGINAL = ["Tiền mặt", "Tiền gửi", "Phải thu", "Tiền vay", "Hàng tồn"];

async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

/** Types the query into the find box and the replacement into the replace box. */
async function fill(query: string, replacement: string) {
  const find = await waitFor(() => field("canvas-find"), "the find box", 5000);
  typeInto(find, query);
  const rep = await waitFor(() => field("canvas-replace-input"), "the replace box", 5000);
  typeInto(rep, replacement);
  await waitFor(() => /\d/.test(part("canvas-replace-total")?.textContent ?? "") || null, "the match count", 8000);
  await sleep(150);
}

const scenario: Scenario = {
  ref: "x-replace",
  title: "Tìm và thay thế trong bảng tính",
  async run(h: Harness) {
    const p = await projectWith(h, "Replace QA", [["replace-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };

    const opened = await h.step(
      "x-replace-1",
      "Ctrl+H mở dòng thay thế",
      "Mở Replace.xlsx, chọn ô A1 và bấm Ctrl+H: dòng \"Thay thế\" hiện ra trên nền đặc, có ô nhập \"Thay bằng\", hai nút \"Thay thế\" và \"Thay tất cả\", mặc định tìm trong công thức; ô tìm được chọn sẵn.",
      async (s) => {
        await openFromTree(FILE);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => version(), "the sheet layout", 20_000);
        s.check((await names(f)).join(",") === ORIGINAL.join(","), "the file starts with its original names");
        await clickCell(0, 0);
        press("h", { ctrl: true }, grid().el);
        await waitFor(() => part("canvas-replace"), "the replace row", 5000);
        s.check(!!part("canvas-replace-input") && !!part("canvas-replace-one") && !!part("canvas-replace-all"), "the replace box and both buttons are there");
        const bg = getComputedStyle(part("canvas-findbar")!).backgroundColor;
        s.check(!/rgba\(.*,\s*0\)$/.test(bg) && bg !== "transparent", `the row has a solid background (${bg})`);
        s.check((part("canvas-replace-lookin") as HTMLSelectElement).value === "formulas", "it looks in formulas by default");
        s.check(document.activeElement === part("canvas-find"), "the find box has the focus");
        await s.shot("replace-open");
      },
    );
    if (!opened) {
      for (const id of ["x-replace-2", "x-replace-3", "x-replace-4", "x-replace-5"]) h.skip(id, id, "", "skipped: step x-replace-1 failed");
      return;
    }

    await h.step(
      "x-replace-2",
      "Thay thế một ô: chỉ một ô đổi trên đĩa",
      "Gõ \"Tiền\" vào ô tìm và \"Quỹ\" vào ô thay, bấm Enter trong ô tìm để tới kết quả đầu (B2), bấm \"Thay thế\": file trên đĩa chỉ đổi B2 thành \"Quỹ mặt\", các ô còn lại giữ nguyên, ô chọn nhảy sang kết quả kế (B3).",
      async (s) => {
        await fill("Tiền", "Quỹ");
        press("Enter", {}, field("canvas-find")!);
        await waitFor(() => grid().active.value.row === 1 && grid().active.value.col === 1, "the first match (B2)", 5000);
        const prev = version();
        click(part("canvas-replace-one")!);
        await settle(prev, "the replace of one cell");
        const got = await names(f);
        s.check(got[0] === "Quỹ mặt", `B2 reads ${got[0]}`);
        s.check(got.slice(1).join(",") === ORIGINAL.slice(1).join(","), `the other names are untouched (${got.slice(1).join(", ")})`);
        const t = await displayed(f, 0, 0, 2, 5);
        s.check(t.get("C2")?.text === "100" && t.get("D2")?.text === "1,500", "the numbers and the formula result are untouched");
        await waitFor(() => grid().active.value.row === 2 && grid().active.value.col === 1, "the next match (B3) selected", 5000);
        await verified(s, abs, "after replacing one cell");
        await s.shot("one-cell");
      },
    );

    await h.step(
      "x-replace-3",
      "Thay tất cả: hiện số ô đã thay",
      "Bấm \"Thay tất cả\": dòng trạng thái hiện \"Đã thay 2 ô\" (B3 và B5), file trên đĩa đổi \"Tiền gửi\" thành \"Quỹ gửi\" và \"Tiền vay\" thành \"Quỹ vay\", \"Phải thu\" và \"Hàng tồn\" giữ nguyên.",
      async (s) => {
        const prev = version();
        click(part("canvas-replace-all")!);
        await settle(prev, "the replace of all");
        const status = await waitFor(() => /(Đã thay|Replaced) \d/.test(part("canvas-replace-status")?.textContent ?? "") && part("canvas-replace-status")?.textContent, "the count", 5000);
        s.check(/(Đã thay|Replaced) 2\b/.test(String(status)), `the status reads "${status}"`);
        const got = await names(f);
        s.check(got.join(",") === "Quỹ mặt,Quỹ gửi,Phải thu,Quỹ vay,Hàng tồn", `names read ${got.join(", ")}`);
        await verified(s, abs, "after replacing all");
        await s.shot("all");
      },
    );

    await h.step(
      "x-replace-4",
      "⌘Z hoàn tác tất cả cùng lúc",
      "Bấm ⌘Z một lần trên lưới: B3 và B5 cùng trở lại \"Tiền gửi\" và \"Tiền vay\" (B2 vẫn \"Quỹ mặt\" vì đó là bước thay riêng trước đó).",
      async (s) => {
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, "the undo");
        const got = await names(f);
        s.check(got.join(",") === "Quỹ mặt,Tiền gửi,Phải thu,Tiền vay,Hàng tồn", `after ⌘Z names read ${got.join(", ")}`);
        await verified(s, abs, "after the undo");
      },
    );

    await h.step(
      "x-replace-5",
      "Thay trong công thức và tính lại",
      "Gõ \"C2\" vào ô tìm và \"C3\" vào ô thay (mặc định tìm trong công thức), bấm \"Thay tất cả\": \"Đã thay 2 ô\"; D2 thành =SUM(C3:C6) và E2 thành =C3*2 trong file, kết quả được tính lại trên đĩa (D2 = 1.400, E2 = 400).",
      async (s) => {
        await fill("C2", "C3");
        const prev = version();
        click(part("canvas-replace-all")!);
        await settle(prev, "the formula replace");
        const status = await waitFor(() => /(Đã thay|Replaced) \d/.test(part("canvas-replace-status")?.textContent ?? "") && part("canvas-replace-status")?.textContent, "the count", 5000);
        s.check(/(Đã thay|Replaced) 2\b/.test(String(status)), `the status reads "${status}"`);
        const xml = (await zipPart(abs, SHEET_XML)) ?? "";
        s.check(/<c r="D2"[^>]*><f>SUM\(C3:C6\)<\/f>/.test(xml), "D2's formula reads SUM(C3:C6)");
        s.check(/<c r="E2"[^>]*><f>C3\*2<\/f>/.test(xml), "E2's formula reads C3*2");
        const t = await displayed(f, 1, 3, 1, 2);
        const num = (a1: string) => (t.get(a1)?.value as { value?: number } | undefined)?.value;
        s.check(num("D2") === 1400, `D2 is recalculated on disk: ${num("D2")}`);
        s.check(num("E2") === 400, `E2 is recalculated on disk: ${num("E2")}`);
        s.check((await names(f)).join(",") === "Quỹ mặt,Tiền gửi,Phải thu,Tiền vay,Hàng tồn", "the text cells are untouched by the formula replace");
        await verified(s, abs, "after the formula replace");
        await s.shot("formulas");
      },
    );
  },
};

export default scenario;
