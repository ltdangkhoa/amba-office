/**
 * A delimited file in an old Vietnamese encoding is read as the person chooses, edited, and saved in UTF-8.
 * Every step compares the bytes of the file: a cell rewrites its own field and nothing else, a choice of how the
 * file is read writes nothing, and undo gives the same bytes back (`fixture csv-old`, four short lines).
 */
import { byTestId, click, frames, press, testId, waitFor } from "../dom";
import { closeFile, fileBytes, fileExists, openFromTree, projectWith, sameBytes } from "../files";
import { clickCell, displayed, grid, gridKey, settle, version, viewerRoot } from "../grid";
import { menuItem } from "../cellMenu";
import type { Harness } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";
import { onTop } from "../xls";

const CSV = "desk/BangMaCu.csv";

const painted = (row: number, col: number) => grid().cellAt?.(row, col)?.cell.text ?? null;
const chip = () => byTestId("text-format", viewerRoot())?.textContent?.trim() ?? "";
const latin = (b: Uint8Array) => Array.from(b, (x) => String.fromCharCode(x)).join("");
const shows = (row: number, col: number, want: string) => waitFor(() => painted(row, col) === want || null, `row ${row + 1}, column ${col + 1} to show ${want}`, 10_000);

async function choose(id: string) {
  click(await testId("text-format", viewerRoot(), 5000));
  click(await menuItem(id));
  await frames(3);
}
async function type(row: number, col: number, text: string) {
  await clickCell(row, col);
  press(text.charAt(0), {}, grid().el);
  const field = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
  field.value = text;
  field.dispatchEvent(new Event("input", { bubbles: true }));
  press("Enter", {}, field);
}

const scenario: Scenario = {
  ref: "x-csv-edit",
  title: "CSV: read as chosen, edited in place, saved in UTF-8, undone",
  async run(h: Harness) {
    const p = await projectWith(h, "Csv edit QA", [["csv-old", CSV]]);
    const bytes = () => fileBytes(p.abs(CSV));
    const before = await bytes();

    await h.step("csv-edit-1", "Chọn bảng mã Windows-1258", "Mở BangMaCu.csv: nút ở góc dưới có tên dấu phân cách và bảng mã. Chọn Windows-1258: ô B2 là \"Hà Nội\"; file không đổi một byte.", async (s) => {
      await openFromTree(CSV);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      await waitFor(() => chip() || null, "the button of the file's format", 5000);
      s.check(chip().startsWith("CSV · ; · "), `the button says "${chip()}"`);
      await choose("text-read-windows-1258");
      await shows(1, 1, "Hà Nội");
      s.check(chip() === "CSV · ; · Windows-1258", `then "${chip()}"`);
      s.check(painted(2, 1) === "Đà Nẵng; Q1" && painted(1, 0) === "007", `B3 = ${painted(2, 1)}, A2 = ${painted(1, 0)}`);
      s.check(sameBytes(before, await bytes()), "the file is unchanged");
      await s.shot();
    });

    await h.step("csv-edit-2", "Sửa một ô rồi hoàn tác", "Gõ 9,25 vào C2 rồi Enter: chỉ chữ của ô đó trong file đổi. Ctrl+Z: từng byte như cũ.", async (s) => {
      let prev = version();
      await type(1, 2, "9,25");
      await settle(prev, "the typed number");
      await shows(1, 2, "9,25");
      const now = latin(await bytes());
      s.check(now === latin(before).replace(";1,5\r\n", ";9,25\r\n"), "only the field of C2 is written");
      prev = version();
      await gridKey("z", { meta: true });
      await settle(prev, "the undo");
      await shows(1, 2, "1,5");
      s.check(sameBytes(before, await bytes()), "undo gives the same bytes");
    });

    await h.step("csv-edit-3", "Đổi dấu phân cách", "Chọn dấu phẩy: cột đổi theo, file không đổi. Chọn Tự động: như cũ.", async (s) => {
      await choose("text-split-comma");
      await shows(1, 1, "5");
      s.check(chip().startsWith("CSV · , · "), `the button says "${chip()}"`);
      s.check(sameBytes(before, await bytes()), "the file is unchanged");
      await s.shot();
      click(await testId("text-format", viewerRoot(), 5000));
      // Both groups have such an entry: the second is the delimiter's.
      click(await menuItem("text-delimiter"));
      await frames(3);
      const auto = Array.from(document.querySelectorAll<HTMLElement>('[data-item-id="text-auto"]')).at(-1);
      if (!auto) throw new Error("no automatic delimiter in the menu");
      click(auto);
      await shows(1, 1, "Hà Nội");
    });

    await h.step("csv-edit-4", "Lưu bằng UTF-8", "Gõ 日本 vào B4: bảng mã cũ không có chữ này nên file không đổi. Chọn Lưu bằng UTF-8 rồi Về ô đó, Enter: ghi được. Ctrl+Z hai lần: từng byte như cũ.", async (s) => {
      await type(3, 1, "日本");
      const said = await waitFor(() => ["canvas-notice", "studio-notice"].map((id) => byTestId(id)?.textContent?.trim() ?? "").find((x) => x.includes("UTF-8")) ?? null, "a reason that names UTF-8", 10_000);
      s.note(said);
      s.check(sameBytes(before, await bytes()), "a character the encoding lacks is not written");
      await testId("canvas-kept-back", viewerRoot(), 5000);
      await s.shot("refused");
      let prev = version();
      await choose("text-save-utf-8");
      await settle(prev, "the file in UTF-8");
      await waitFor(() => chip() === "CSV · ; · UTF-8" || null, "the button to say UTF-8", 5000);
      s.check(painted(1, 1) === "Hà Nội", `B2 is still ${painted(1, 1)}`);
      prev = version();
      click(await testId("canvas-kept-back", viewerRoot(), 5000));
      const field = await testId("canvas-cell-editor", document, 5000);
      s.check((field as HTMLTextAreaElement).value === "日本", "the typed text is back in its cell");
      press("Enter", {}, field);
      await settle(prev, "the typed text");
      await s.shot("saved");
      const text = new TextDecoder("utf-8", { fatal: true }).decode(await bytes());
      s.check(text.includes("009;日本;3,5\r\n") && text.includes('008;"Đà Nẵng; Q1";2,5\r\n'), "the file is UTF-8 with the new text");
      for (const what of ["the text", "the encoding"]) {
        prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, `the undo of ${what}`);
      }
      s.check(sameBytes(before, await bytes()), "both are undone to the same bytes");
    });

    await h.step("csv-edit-5", "Lưu bản sao .ods", "Chọn Lưu bản sao .ods: file BangMaCu.ods mở ra với cùng các ô, 007 vẫn là chữ; file CSV không đổi một byte.", async (s) => {
      const copy = CSV.replace(/csv$/, "ods");
      await host().willSave(copy);
      await choose("text-copy-ods");
      await waitFor(async () => (await fileExists(p.abs(copy))) || null, "the .ods file", 20_000);
      await waitFor(() => onTop("[data-testid='canvas-legacy-banner']").length === 1 || null, "the copy to open", 20_000);
      const cells = await displayed({ projectId: p.project.id, path: copy, sheet: "Sheet 1" }, 0, 0, 4, 3);
      s.check(cells.get("A2")?.text === "007" && cells.get("B2")?.text === "Hà Nội", `A2 = ${cells.get("A2")?.text}, B2 = ${cells.get("B2")?.text}`);
      s.check(/^1[.,]5$/.test(cells.get("C2")?.text ?? ""), `C2 = ${cells.get("C2")?.text}`);
      s.check(sameBytes(before, await bytes()), "the .csv is unchanged");
      await s.shot("ods");
      await closeFile(copy);
      await closeFile(CSV);
    });
  },
};

export default scenario;
