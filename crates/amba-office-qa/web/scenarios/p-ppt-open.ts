/**
 * A legacy PowerPoint 97–2003 `.ppt` opens as slides: the synthetic deck of
 * `amba_office::ppt::test_writer` (a title and a bulleted body with two levels, a filled
 * rectangle, a PNG picture, a text box with a hyperlink, a 2×2 table, notes on two slides)
 * opens from the tree in the slide canvas, with its short banner. Chèn and ⌘D are off and
 * the file stays byte for byte; the agent's read tool gets slide 2. A PowerPoint 95-shaped file
 * says why it does not open, on screen and to the agent.
 */
import { press, sleep, waitFor } from "../dom";
import { onTop } from "../xls";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness } from "../harness";
import { hostCan } from "../host";
import { inView, stripShows, texts, thumbs, viewTestId, viewer } from "../slides";
import type { Scenario } from "../scenario";

const PPT = "desk/Bao cao cu.ppt";
const PP95 = "desk/Ban 1996.ppt";

interface Layout {
  slideCount: number;
  slides: Array<{ title: string; notes: string; shapes: Array<{ name: string }> }>;
  texts: Array<{ slide: number; text: string }>;
}

/** `read`: the text the read tool of the app's agent gives for a part of a file, for an app that has one (`p-ppt-5` and the end of `p-ppt-6`). */
export const pptOpen = (read?: (abs: string, part: string) => Promise<{ content: string }>): Scenario => ({
  ref: "p-ppt-open",
  title: "Legacy .ppt opens as slides (text, shapes, pictures, table, notes)",
  async run(h: Harness) {
    const p = await projectWith(h, "Ppt Slides QA", [["bin-ppt-slides", PPT], ["bin-ppt-pp95", PP95]]);
    const abs = p.abs(PPT);
    const layout = () => hostCan("slideLayout")({ projectId: p.project.id, path: PPT }) as Promise<Layout>;

    await h.step("p-ppt-1", "Mở .ppt thành slide", "Bấm \"Bao cao cu.ppt\" trong cây file: file mở trong khung vẽ slide (không phải bản chữ thô), dải ảnh thu nhỏ có 3 slide, và dải \"PowerPoint 97–2003 (.ppt)\" có nút [?] và nút \"Nâng cấp lên .pptx\".", async (s) => {
      await openFromTree(PPT);
      await viewTestId("slides-thumbs", 20_000);
      await stripShows(3, 20_000);
      s.check(thumbs().length === 3, `thumbnails: ${thumbs().length}`);
      const banner = inView("slides-legacy-banner");
      s.check(!!banner && banner.textContent!.includes("PowerPoint 97–2003 (.ppt)"), `banner: ${banner?.textContent}`);
      s.check(!!inView("slides-legacy-help"), "the [?] tip is there");
      s.check(!!inView("slides-legacy-upgrade"), "the upgrade button is there");
      s.check(!document.querySelector(".presentation-viewer"), "the text-recovery preview is not used");
      await s.shot("ppt-slides");
    });

    await h.step("p-ppt-2", "Chữ, mức gạch đầu dòng và ghi chú đúng", "Slide 1 có tiêu đề \"Báo cáo quý\", các dòng \"Doanh thu tăng\", \"Chi phí giảm\" và dòng mức 2 \"Chi tiết\", ghi chú \"Ghi chú slide một\"; slide 2 có ghi chú \"Ghi chú slide hai\".", async (s) => {
      const l = await layout();
      s.check(l.slideCount === 3, `slide count ${l.slideCount}`);
      s.check(l.slides[0]?.title === "Báo cáo quý", `title: ${l.slides[0]?.title}`);
      const t1 = l.texts.filter((t) => t.slide === 0).map((t) => t.text.normalize("NFC"));
      for (const want of ["Doanh thu tăng", "Chi phí giảm", "Chi tiết"]) s.check(t1.includes(want), `slide 1 line ${want} (${t1.join(" | ")})`);
      s.check(l.slides[0]?.notes === "Ghi chú slide một", `notes 1: ${l.slides[0]?.notes}`);
      s.check(l.slides[1]?.notes === "Ghi chú slide hai", `notes 2: ${l.slides[1]?.notes}`);
    });

    await h.step("p-ppt-3", "Hình, ảnh và bảng hiện ra", "Slide 2 có hình chữ nhật tô màu với chữ \"Blue box!\", một ảnh PNG và hộp chữ \"Trang chủ ở đây\"; slide 3 có bảng 2×2 với các ô \"Tên\", \"Số\", \"Táo\", \"12\".", async (s) => {
      const l = await layout();
      const t2 = l.texts.filter((t) => t.slide === 1).map((t) => t.text.normalize("NFC"));
      s.check(t2.includes("Blue box!") && t2.includes("Trang chủ ở đây"), `slide 2: ${t2.join(" | ")}`);
      s.check((l.slides[1]?.shapes.length ?? 0) >= 3, `slide 2 shapes: ${l.slides[1]?.shapes.map((x) => x.name).join(", ")}`);
      const t3 = l.texts.filter((t) => t.slide === 2).map((t) => t.text.normalize("NFC"));
      for (const cell of ["Tên", "Số", "Táo", "12"]) s.check(t3.includes(cell), `table cell ${cell} (${t3.join(" | ")})`);
    });

    await h.step("p-ppt-4", "Chèn tắt, ⌘D báo, file giữ nguyên", "Nút Chèn bị tắt; nhấn ⌘D trong khung slide hiện thông báo nhắc lưu bản sao .pptx, dải .ppt vẫn còn và file .ppt trên đĩa giữ nguyên từng byte (sửa .ppt được kiểm trong p-ppt-edit-save).", async (s) => {
      const before = await fileBytes(abs);
      const root = viewer()!;
      root.focus();
      s.check(!!(inView("slides-insert") as HTMLButtonElement | null)?.disabled, "Chèn is disabled");
      press("d", { meta: true }, root);
      await sleep(400);
      const shown = inView("slides-edit-notice")?.textContent ?? "";
      s.check(shown.includes(".pptx"), `notice: ${shown}`);
      s.check(!!inView("slides-legacy-banner"), "banner still there");
      s.check(sameBytes(before, await fileBytes(abs)), "the .ppt is byte-identical");
      await s.shot("ppt-insert-off");
    });

    if (read) await h.step("p-ppt-5", "Agent đọc slide 2", "Công cụ read của agent với part \"s2\" trên file .ppt trả về chữ của slide 2 (\"Blue box!\", \"Trang chủ ở đây\") và không có tiêu đề slide 1.", async (s) => {
      const r = await read(abs, "s2");
      s.check(r.content.includes("Blue box!") && r.content.includes("Trang chủ ở đây"), `s2 → ${r.content.slice(0, 200)}`);
      s.check(!r.content.includes("Báo cáo quý"), "only slide 2");
    });

    await h.step("p-ppt-6", "File PowerPoint 95 nói lý do", "Bấm \"Ban 1996.ppt\" (dạng PowerPoint 95): khung xem hiện một dòng \"File PowerPoint 95 hoặc cũ hơn…\" có nút [?] giải thích, chữ khôi phục được hiện bên dưới; công cụ read của agent trả về cùng lý do (ppt_pp95).", async (s) => {
      await openFromTree(PP95);
      const line = await waitFor(() => onTop("[data-testid='preview-bin-refusal']")[0], "the PowerPoint 95 notice", 20_000);
      const want = texts("bin_open_old", { app: "PowerPoint", ext: ".pptx" });
      s.check(want.some((t) => line.textContent!.includes(t)), `notice: ${line.textContent}`);
      s.check(!!onTop("[data-testid='preview-bin-refusal-tip']")[0], "the [?] tip is there");
      s.check(!line.textContent!.includes("ppt_pp95"), "no raw code on screen");
      await s.shot("ppt-pp95-notice");
      if (!read) return;
      const r = await read(p.abs(PP95), "s1");
      s.check(r.content.includes("ppt_pp95") && r.content.includes("Bao cao nam 1996"), `read → ${r.content.slice(0, 200)}`);
    });
  },
});

export default pptOpen();
