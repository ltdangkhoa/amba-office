/**
 * The number check against the real app on the synthetic `kiemso-xlsx` (sheet "BCĐKT": amounts in
 * C2:D6; cached values saved by hand: C7 = SUM(C2:C6) stored 2,900,000 (is 3,000,000), E3 =
 * C3-D3 stored 0 (is 50,000), F2 = B2&" ("&A2&")" stored "Tiền" (is "Tiền mặt (111)"), E4 =
 * C4/D4 within 0.005 of its value, F3 = GEOMEAN(...) which the app cannot compute). The steps use
 * the app's own way to start the check, the bar's buttons and ⌘Z on the grid; every check reads the file back from the host
 * (its cells, the sheet part) and the Office verifier.
 */
import { byTestId, click, testId, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import { displayed, grid, gridKey, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/BCTC.xlsx";
const SHEET = "BCĐKT";
const SHEET_XML = "xl/worksheets/sheet1.xml";

const root = () => viewerRoot() as HTMLElement;
const part = (id: string) => byTestId(id, root());
const marks = () => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="canvas-numcheck-mark"]'));
const count = () => part("canvas-numcheck")?.getAttribute("data-count");

async function barCount(n: number, what: string) {
  await waitFor(() => (!part("canvas-numcheck-text")?.textContent?.includes("…") && count() === String(n)) || null, `${what}: the bar counts ${n}`, 15_000);
}

/** C7, E3 and F2 as the file on disk stores them. */
async function stored(f: SheetFile) {
  const t = await displayed(f, 1, 2, 6, 4);
  const num = (a1: string) => (t.get(a1)?.value as { value?: number } | undefined)?.value;
  return { c7: num("C7"), e3: num("E3"), f2: t.get("F2")?.text ?? "", f3: t.get("F3")?.text ?? "" };
}

async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

const scenario: Scenario = {
  ref: "x-kiemso",
  title: "Kiểm số: giá trị đã lưu so với tính lại",
  async run(h: Harness) {
    const p = await projectWith(h, "Kiem so QA", [["kiemso-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };
    const steps = ["x-kiemso-2", "x-kiemso-3", "x-kiemso-4", "x-kiemso-5", "x-kiemso-6"];

    const opened = await h.step(
      "x-kiemso-1",
      "Kiểm số trong menu ⋯: 3 ô lệch, file không đổi",
      "Mở BCTC.xlsx, bấm ⋯ → \"Kiểm số\": thanh \"3 ô lệch so với tính lại\" hiện trên lưới, có dấu ở C7, E3, F2; [?] ghi 1 ô chưa kiểm được (hàm GEOMEAN); E4 lệch dưới 0,005 không bị đánh dấu; file trên đĩa không đổi.",
      async (s) => {
        await openFromTree(FILE);
        await testId("canvas-sheet-viewer", document, 20_000);
        await waitFor(() => version(), "the sheet layout", 20_000);
        const xml = await zipPart(abs, SHEET_XML);
        const v0 = version();
        await host().checkNumbers();
        await barCount(3, "after the check");
        s.check(/3 (ô lệch|cells differ)/.test(part("canvas-numcheck-text")?.textContent ?? ""), `the bar reads "${part("canvas-numcheck-text")?.textContent?.trim()}"`);
        const cells = marks().map((m) => m.dataset.cell).sort();
        s.check(cells.join(",") === "1:5,2:4,6:2", `marks sit on F2, E3 and C7 (${cells.join(", ")})`);
        s.check(part("canvas-numcheck-unchecked")?.textContent === "1", "one cell could not be checked");
        s.check(!!part("canvas-numcheck-help"), "the [?] tip is there");
        s.check(version() === v0 && (await zipPart(abs, SHEET_XML)) === xml, "the check wrote nothing");
        await s.shot("check");
      },
    );
    if (!opened) {
      for (const id of steps) h.skip(id, id, "", "skipped: step x-kiemso-1 failed");
      return;
    }

    await h.step(
      "x-kiemso-2",
      "Rê chuột vào dấu: giá trị đã lưu và tính lại",
      "Dấu ở C7 ghi \"Đã lưu: 2900000 → Tính lại: 3000000\" khi rê chuột; dấu ở F2 ghi \"Tiền\" và \"Tiền mặt (111)\".",
      async (s) => {
        const tip = (cell: string) => marks().find((m) => m.dataset.cell === cell)?.title ?? "";
        s.check(tip("6:2").includes("2900000") && tip("6:2").includes("3000000"), `C7: ${tip("6:2")}`);
        s.check(tip("1:5").includes("Tiền") && tip("1:5").includes("Tiền mặt (111)"), `F2: ${tip("1:5")}`);
      },
    );

    await h.step(
      "x-kiemso-3",
      "Nút ô sau / ô trước đi qua các ô lệch",
      "Bấm \"Ô lệch sau\": chọn F2 (1/3); bấm tiếp: E3 (2/3); bấm \"Ô lệch trước\": về F2.",
      async (s) => {
        click(part("canvas-numcheck-next")!);
        await waitFor(() => (grid().active.value.row === 1 && grid().active.value.col === 5) || null, "F2 selected", 5000);
        s.check(part("canvas-numcheck-index")?.textContent === "1/3", `index ${part("canvas-numcheck-index")?.textContent}`);
        click(part("canvas-numcheck-next")!);
        await waitFor(() => (grid().active.value.row === 2 && grid().active.value.col === 4) || null, "E3 selected", 5000);
        s.check(part("canvas-numcheck-index")?.textContent === "2/3", `index ${part("canvas-numcheck-index")?.textContent}`);
        click(part("canvas-numcheck-prev")!);
        await waitFor(() => (grid().active.value.row === 1 && grid().active.value.col === 5) || null, "back on F2", 5000);
        s.check(true, "prev goes back to F2");
      },
    );

    await h.step(
      "x-kiemso-4",
      "Nhận giá trị tính lại cho một ô",
      "Với F2 đang chọn, bấm \"Nhận giá trị tính lại\": file trên đĩa lưu F2 = \"Tiền mặt (111)\", C7 và E3 giữ giá trị cũ; thanh còn \"2 ô lệch\".",
      async (s) => {
        const prev = version();
        click(part("canvas-numcheck-accept")!);
        await settle(prev, "accepting F2");
        await barCount(2, "after accepting F2");
        const got = await stored(f);
        s.check(got.f2 === "Tiền mặt (111)", `F2 stores "${got.f2}"`);
        s.check(got.c7 === 2_900_000 && got.e3 === 0, `C7 and E3 keep their stored values (${got.c7}, ${got.e3})`);
        s.check(marks().length === 2, `${marks().length} marks left`);
        await verified(s, abs, "after accepting one cell");
      },
    );

    let before = "";
    await h.step(
      "x-kiemso-5",
      "Nhận tất cả",
      "Bấm \"Nhận tất cả\": C7 = 3.000.000 và E3 = 50.000 trên đĩa, thanh ghi \"Không có ô lệch\", không còn dấu; F3 (GEOMEAN) giữ nguyên \"Tiền gửi\".",
      async (s) => {
        before = (await zipPart(abs, SHEET_XML)) ?? "";
        const prev = version();
        click(part("canvas-numcheck-accept-all")!);
        await settle(prev, "accepting all");
        await barCount(0, "after accepting all");
        const got = await stored(f);
        s.check(got.c7 === 3_000_000 && got.e3 === 50_000, `C7 = ${got.c7}, E3 = ${got.e3}`);
        s.check(got.f3 === "Tiền gửi", `F3 is untouched (${got.f3})`);
        s.check(marks().length === 0, "no mark left");
        s.check(part("canvas-numcheck-unchecked")?.textContent === "1", "F3 is still counted as not checked");
        await verified(s, abs, "after accepting all");
        await s.shot("accepted");
      },
    );

    await h.step(
      "x-kiemso-6",
      "⌘Z hoàn tác \"Nhận tất cả\" trong một bước",
      "Bấm ⌘Z một lần trên lưới: phần sheet trong file trở lại đúng từng byte như trước \"Nhận tất cả\" (C7 2.900.000, E3 0), thanh lại \"2 ô lệch\".",
      async (s) => {
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, "the undo");
        await barCount(2, "after the undo");
        s.check((await zipPart(abs, SHEET_XML)) === before, "the sheet part is byte for byte what it was before accepting all");
        const got = await stored(f);
        s.check(got.c7 === 2_900_000 && got.e3 === 0 && got.f2 === "Tiền mặt (111)", `C7 = ${got.c7}, E3 = ${got.e3}, F2 = ${got.f2}`);
        await verified(s, abs, "after the undo");
      },
    );
  },
};

export default scenario;
