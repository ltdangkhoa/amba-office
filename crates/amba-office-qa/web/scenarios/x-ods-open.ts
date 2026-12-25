/**
 * OpenDocument `.ods` through amba-office, against the real app on synthetic packages
 * made by the debug app (`ods-values`: sheets `Số liệu` and `Ghi chú`, a custom number format, a
 * date, a merge; `ods-formulas`: sheets `Tổng` and `Data`, B1:B3 = A1*2.. and the cross-sheet
 * C1 = Data!A2+1). Each opens from the tree in the canvas grid (read-only, with its banner), the host reads the same cells
 * and formula text, the banner's save-as button writes `<name>.xlsx` next to the file (the .ods stays as
 * it was) and the .xlsx reopens with the same cells. A password-protected package and a flat XML
 * `.fods` saved as `.ods` are refused in plain words.
 */
import { click, sleep, waitFor } from "../dom";
import { fileBytes, fileExists, openFromTree, projectWith, sameBytes } from "../files";
import { displayed, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const VALUES = "desk/Values.ods";
const FORMULAS = "desk/Formulas.ods";
const LOCKED = "desk/Locked.ods";
const FLAT = "desk/Flat.ods";

/** Open tabs keep their previews mounted, stacked: the ones on top are the file on screen. */
function onTop(sel: string, root: ParentNode = document): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(sel)).filter((e) => {
    const r = e.getBoundingClientRect();
    return r.width > 0 && r.height > 0 && e.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2));
  });
}
const canvasTabs = () => onTop("[data-testid='sheet-tab']").map((e) => e.textContent?.trim() ?? "");
const same = (a: readonly string[], b: readonly string[]) => JSON.stringify(a) === JSON.stringify(b);

/** Clicks the banner's save-as button of the file on screen. */
async function clickUpgrade(to: string) {
  await host().willSave(to);
  click(await waitFor(() => onTop("[data-testid='canvas-legacy-save-as']")[0], "the banner's save-as button", 10_000));
}

interface Shown {
  text: string | null;
  formula: string | null;
}

/** Opens `rel` from the tree and waits for the canvas grid (read-only, with its banner) to show the sheet `text`. */
async function openLegacy(rel: string, text: string) {
  await openFromTree(rel);
  await waitFor(() => (canvasTabs().includes(text) && onTop("[data-testid='canvas-legacy-banner']").length === 1) || null, `the canvas grid with the ${text} sheet and its banner`, 20_000);
  await sleep(200);
}

const scenario: Scenario = {
  ref: "x-ods-open",
  title: ".ods: opens through amba-office, formulas kept, upgrade writes an .xlsx next to it",
  async run(h: Harness) {
    const p = await projectWith(h, "Ods QA", [
      ["ods-values", VALUES],
      ["ods-formulas", FORMULAS],
      ["ods-locked", LOCKED],
      ["ods-flat", FLAT],
    ]);
    const values: SheetFile = { projectId: p.project.id, path: VALUES, sheet: "Số liệu" };
    const formulas: SheetFile = { projectId: p.project.id, path: FORMULAS, sheet: "Tổng" };

    const cellsOf = (f: SheetFile, rows: number, cols: number): Promise<Map<string, Shown>> => displayed(f, 0, 0, rows, cols);

    await h.step("x-ods-1", "Mở Values.ods: 2 sheet, chữ, số, ngày, ô gộp", "Bấm Values.ods trong cây file: bảng canvas hiện (chỉ xem, có dải \"Lưu thành .xlsx để sửa\"), có 2 tab sheet \"Số liệu\" và \"Ghi chú\"; Host đọc các ô qua tile:  B2 là 2.500 (định dạng số riêng), A3 là ngày, A4 là \"Gộp\".", async (s) => {
      await openLegacy(VALUES, "Số liệu");
      s.check(same(canvasTabs(), ["Số liệu", "Ghi chú"]), `sheet tabs: ${canvasTabs().join(" | ")}`);
      const t = await cellsOf(values, 4, 3);
      s.check(t.get("B2")?.text === "2.500", `B2 reads ${t.get("B2")?.text}`);
      s.check(/2024/.test(t.get("A3")?.text ?? ""), `A3 reads ${t.get("A3")?.text}`);
      s.check(t.get("A4")?.text === "Gộp", `A4 reads ${t.get("A4")?.text}`);
      await s.shot("values-ods");
    });

    await h.step("x-ods-2", "Mở Formulas.ods: công thức chéo sheet và công thức cùng sheet", "Bấm Formulas.ods: tab \"Tổng\" và \"Data\". Host đọc C1 = Data!A2+1 (giá trị 21), B1:B3 = A1*2, A2*2, A3*2 (giá trị 2, 4, 6).", async (s) => {
      await openLegacy(FORMULAS, "Tổng");
      s.check(same(canvasTabs(), ["Tổng", "Data"]), `sheet tabs: ${canvasTabs().join(" | ")}`);
      const t = await cellsOf(formulas, 3, 3);
      s.check(t.get("C1")?.formula === "Data!A2+1" && t.get("C1")?.text === "21", `C1 = ${t.get("C1")?.formula} → ${t.get("C1")?.text}`);
      for (const [i, want] of ["2", "4", "6"].entries()) s.check(t.get(`B${i + 1}`)?.formula === `A${i + 1}*2` && t.get(`B${i + 1}`)?.text === want, `B${i + 1} = ${t.get(`B${i + 1}`)?.formula} → ${t.get(`B${i + 1}`)?.text}`);
      await s.shot("formulas-ods");
    });

    for (const [n, rel, file, sheets, probe] of [
      ["x-ods-3", VALUES, values, ["Số liệu", "Ghi chú"], async (s: StepContext, f: SheetFile) => {
        const t = await cellsOf(f, 4, 3);
        s.check(t.get("B2")?.text === "2.500", `B2 reads ${t.get("B2")?.text}`);
        s.check(/2024/.test(t.get("A3")?.text ?? ""), `A3 reads ${t.get("A3")?.text}`);
        s.check(t.get("A4")?.text === "Gộp", `A4 reads ${t.get("A4")?.text}`);
      }],
      ["x-ods-4", FORMULAS, formulas, ["Tổng", "Data"], async (s: StepContext, f: SheetFile) => {
        const t = await cellsOf(f, 3, 3);
        s.check(t.get("C1")?.formula === "Data!A2+1" && t.get("C1")?.text === "21", `C1 = ${t.get("C1")?.formula} → ${t.get("C1")?.text}`);
        for (let r = 1; r <= 3; r++) s.check(t.get(`B${r}`)?.formula === `A${r}*2`, `B${r} = ${t.get(`B${r}`)?.formula}`);
      }],
    ] as const) {
      const base = rel.replace(/\.ods$/, "");
      await h.step(n, `Nâng ${rel.split("/")[1]} lên .xlsx rồi mở lại`, `Mở ${rel.split("/")[1]}, bấm \"Lưu thành .xlsx để sửa\": file ${base.split("/")[1]}.xlsx xuất hiện cạnh file .ods (.ods không đổi byte), mở ra bảng canvas với đúng các tab và các ô/công thức như trước.`, async (s) => {
        const before = await fileBytes(p.abs(rel));
        await openLegacy(rel, rel === VALUES ? "Số liệu" : "Tổng");
        await clickUpgrade(`${base}.xlsx`);
        await waitFor(() => same(canvasTabs(), sheets) || null, "the canvas grid of the .xlsx", 20_000);
        await sleep(300);
        s.check(await fileExists(p.abs(`${base}.xlsx`)), `${base}.xlsx was written`);
        s.check(sameBytes(before, await fileBytes(p.abs(rel))), "the .ods is unchanged");
        s.check(same(canvasTabs(), sheets), `canvas tabs: ${canvasTabs().join(" | ")}`);
        await probe(s, { ...file, path: `${base}.xlsx` });
        await s.shot("upgraded");
      });
    }

    await h.step("x-ods-5", "File có mật khẩu: lời từ chối rõ ràng", "Mở Locked.ods (có mã hóa): khung xem báo rõ file có mật khẩu và cách xử lý, không hiện mã lỗi thô (ods_encrypted).", async (s) => {
      await openFromTree(LOCKED);
      const msg = await waitFor(() => host().openError(), "the refusal", 20_000);
      s.check(/mật khẩu|password/i.test(msg.textContent ?? ""), `the message reads: ${msg.textContent?.trim()}`);
      s.check(!/ods_encrypted/.test(msg.textContent ?? ""), "no raw error code is shown");
      await s.shot("locked");
    });

    await h.step("x-ods-6", "File .fods (XML phẳng): lời từ chối rõ ràng", "Mở Flat.ods (thực chất là XML phẳng .fods): khung xem báo rõ định dạng này chưa mở được và nên lưu lại thành .ods hoặc .xlsx, không hiện mã lỗi thô (ods_flat_xml).", async (s) => {
      await openFromTree(FLAT);
      // The earlier refusal's tab stays mounted: pick the message of the file on top.
      const msg = await waitFor(() => [host().openError()].find((e) => /fods|XML/i.test(e?.textContent ?? "")), "the flat XML refusal", 20_000);
      s.check(/fods|XML/i.test(msg.textContent ?? ""), `the message reads: ${msg.textContent?.trim()}`);
      s.check(!/ods_flat_xml/.test(msg.textContent ?? ""), "no raw error code is shown");
      await s.shot("flat");
    });
  },
};

export default scenario;
