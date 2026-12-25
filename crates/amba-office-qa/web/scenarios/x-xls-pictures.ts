/**
 * Pictures in a legacy `.xls` (BIFF8): the synthetic book of
 * `amba_office::xls::test_writer::picture_book` has a PNG on B2:D5 (with alt text), a WMF on
 * F2:G4 and a text box. The sheet opens in the canvas grid; the grid's drawing layer holds
 * the PNG at its anchor and size, a labelled stand-in for the WMF and the text box,
 * and the .xls stays byte for byte.
 */
import { fileBytes, projectWith, sameBytes } from "../files";
import type { Harness } from "../harness";
import { openXls } from "../xls";
import { host } from "../host";
import type { Scenario } from "../scenario";

const XLS = "desk/Hinh anh.xls";

const scenario: Scenario = {
  ref: "x-xls-pictures",
  title: "Legacy .xls pictures show on the canvas grid at their cells",
  async run(h: Harness) {
    const p = await projectWith(h, "Xls Pictures QA", [["bin-xls-pictures", XLS]]);
    const abs = p.abs(XLS);
    const before = await fileBytes(abs);

    await h.step("x-pic-1", "Mở .xls có ảnh trên lưới", "Bấm \"Hinh anh.xls\" trong cây: bảng tính mở trong lưới canvas với sheet \"Hình\" và dải .xls.", async (s) => {
      await openXls(XLS, "Hình");
      await s.shot("xls-pictures");
    });

    await h.step("x-pic-2", "Ảnh PNG nằm đúng ô, WMF là khung có nhãn", "Lớp vẽ của lưới có 3 đối tượng: ảnh PNG (vẽ thật) bắt đầu ở ô B2, rộng 160 px; và khung xám cho ảnh WMF (không vẽ thật). Hộp văn bản (không chữ) là đối tượng thứ ba.", async (s) => {
      const r = await host().charts({ projectId: p.project.id, path: XLS, sheet: "Hình" }, "en");
      s.check(r.charts.length === 3, `objects on the grid: ${r.charts.length}`);
      const png = r.charts[0];
      s.check(!!png && png.native && png.from.col === 1 && png.from.row === 1, `PNG at B2: ${JSON.stringify(png && { ...png, list: "…" })}`);
      s.check(!!png && png.width === 160 && png.height > 20, `PNG size ${png?.width}×${png?.height}`);
      s.check(!!png && png.list.length > 100, "the PNG has a drawing");
      s.check(!r.charts[1]?.native, "the WMF is a stand-in");
    });

    await h.step("x-pic-3", "File .xls giữ nguyên", "Sau khi mở, file .xls trên đĩa giữ nguyên từng byte.", async (s) => {
      s.check(sameBytes(before, await fileBytes(abs)), "the .xls is byte-identical");
    });
  },
};

export default scenario;
