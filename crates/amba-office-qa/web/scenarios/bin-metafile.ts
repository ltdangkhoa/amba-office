/**
 * Old charts and logos stored as WMF/EMF draw in `.ppt`, `.doc` and `.xls`: the synthetic
 * deck has an EMF chart preview (red, blue and green bars, a title) as its slide-2 picture, the
 * Word document an inline WMF logo (orange panel, blue disc), the workbook the same logo on
 * F2:G4. Each is painted from the real viewer's display list and sampled by hue inside its
 * frame: coloured pixels where the grey "EMF picture" / "WMF picture" box used to be. The files
 * stay byte for byte.
 */
import { sleep } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness } from "../harness";
import { host, hostCan, type QaDocument } from "../host";
import { huesIn, listOfBase64, textsOf, type Frame } from "../metafile";
import { decodeDisplayList, type DisplayList } from "amba-office-render";
import { wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const PPT = "desk/Bieu do cu.ppt";
const DOC = "desk/Logo cu.doc";
const XLS = "desk/Logo cu.xls";

interface Drawn {
  native: boolean;
  width: number;
  height: number;
  list: string;
}

const noBox = (texts: string[]) => !texts.some((t) => /(EMF|WMF)\s+picture/.test(t));

/** `slide`: the display list of a slide (0-based), as the app's slide view reads it. */
export const metafiles = (slide: (f: QaDocument, slide: number, fileVersion: string, locale: string) => Promise<ArrayBuffer>): Scenario => ({
  ref: "bin-metafile",
  title: "Old charts and logos stored as WMF/EMF draw in .ppt, .doc and .xls",
  async run(h: Harness) {
    const p = await projectWith(h, "Metafile QA", [
      ["bin-metafile-ppt", PPT],
      ["bin-metafile-doc", DOC],
      ["bin-metafile-xls", XLS],
    ]);
    const before = await Promise.all([PPT, DOC, XLS].map((f) => fileBytes(p.abs(f))));

    await h.step("m-ppt", "Slide .ppt vẽ biểu đồ EMF, không còn khung xám", "Mở \"Bieu do cu.ppt\": slide 2 có ảnh biểu đồ EMF; trong khung ảnh có nhiều điểm ảnh có màu (cột đỏ, xanh dương, chấm xanh lá) và không còn khung xám ghi \"EMF picture\".", async (s) => {
      await openFromTree(PPT);
      await sleep(800);
      const layout = await hostCan("slideLayout")({ projectId: p.project.id, path: PPT }, "en");
      const pic = layout.slides[1]?.shapes.find((x) => x.kind === "picture");
      s.check(!!pic, `a picture on slide 2: ${JSON.stringify(layout.slides[1]?.shapes.map((x) => [x.name, x.kind]))}`);
      const list: DisplayList = decodeDisplayList(await slide({ projectId: p.project.id, path: PPT }, 1, layout.fileVersion, "en"));
      const frame: Frame = pic!.rect as unknown as Frame;
      const hues = huesIn(list, frame);
      s.check(hues.coloured > hues.total * 0.1, `coloured pixels in the frame: ${hues.coloured} of ${hues.total}`);
      s.check(hues.red > 50 && hues.blue > 50 && hues.green > 20, `bars: ${JSON.stringify(hues)}`);
      s.check(noBox(textsOf(list)), `no grey box label: ${textsOf(list).join(" | ")}`);
      await s.shot("metafile-ppt");
    });

    await h.step("m-doc", "Trang .doc vẽ logo WMF chèn dòng", "Mở \"Logo cu.doc\": trang 1 có logo WMF chèn dòng 72 × 36 pt với nền cam và hình tròn xanh; có nhiều điểm ảnh cam và xanh dương, không còn chữ \"WMF picture\".", async (s) => {
      await openFromTree(DOC);
      await wordReady();
      await sleep(800);
      const list = wordView().lists.value.get(0) as DisplayList | undefined;
      s.check(!!list, "page 1 is drawn");
      const hues = huesIn(list!);
      s.check(hues.orange > 500, `orange pixels of the logo panel: ${hues.orange}`);
      s.check(hues.blue > 100, `blue pixels of the disc: ${hues.blue}`);
      s.check(noBox(textsOf(list!)), `no grey box label: ${textsOf(list!).join(" | ")}`);
      await s.shot("metafile-doc");
    });

    await h.step("m-xls", "Lưới .xls vẽ logo WMF tại ô F2", "Lớp vẽ của lưới \"Hình\" trong \"Logo cu.xls\" có 3 đối tượng (ảnh PNG, logo WMF, một hình vẽ); logo được vẽ thật, có nhiều điểm ảnh cam và xanh dương.", async (s) => {
      const r = (await host().charts({ projectId: p.project.id, path: XLS, sheet: "Hình" }, "en")) as unknown as { charts: Drawn[] };
      s.check(r.charts.length === 3, `objects on the grid: ${r.charts.length}`);
      const logo = r.charts[1];
      s.check(!!logo && logo.native, "the WMF is drawn, not a stand-in");
      const list = listOfBase64(logo!.list);
      const hues = huesIn(list);
      s.check(hues.orange > hues.total * 0.2, `orange panel: ${hues.orange} of ${hues.total}`);
      s.check(hues.blue > 50, `blue disc: ${hues.blue}`);
      s.check(noBox(textsOf(list)), "no grey box label");
    });

    await h.step("m-keep", "Ba file giữ nguyên", "Sau khi mở cả ba, các file .ppt, .doc, .xls trên đĩa giữ nguyên từng byte.", async (s) => {
      const after = await Promise.all([PPT, DOC, XLS].map((f) => fileBytes(p.abs(f))));
      s.check(after.every((b, i) => sameBytes(before[i], b)), "the three files are byte-identical");
    });
  },
});
