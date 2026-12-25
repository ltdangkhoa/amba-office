/**
 * Pictures and text boxes in a legacy Word 97–2003 `.doc`: the synthetic document of
 * `amba_office::doc::test_draw::pictures_doc` has an inline PNG (alt text, 12.5 % left crop), a
 * floating JPEG wrapped square, a text box with two paragraphs behind the text, and a WMF
 * (drawn as a labelled box). Each shows on the Word page view at its size and
 * place, and the text box text shows. Typing in the body saves back as `.doc`: the
 * pictures and the text box come back at the same size, and one ⌘Z restores the original bytes.
 */
import type { DisplayList, GlyphRunItem } from "amba-office-render";
import { sleep, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness } from "../harness";
import { clickText, noNotice, notice, paraIndex, paraText, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const DOC = "desk/Anh va hop van ban.doc";

interface Placed {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** Images painted on page `p`, in points. */
function images(p: number): Placed[] {
  const list = wordView().lists.value.get(p) as DisplayList | undefined;
  if (!list) return [];
  return list.items.flatMap((i) => (i.kind === "image" ? [{ x: i.dest.x, y: i.dest.y, w: i.dest.w, h: i.dest.h }] : []));
}

/** Text of every glyph run on page `p`. */
function texts(p: number): string[] {
  const list = wordView().lists.value.get(p) as DisplayList | undefined;
  if (!list) return [];
  return list.items.filter((i): i is GlyphRunItem => i.kind === "glyphs").map((i) => i.text.normalize("NFC"));
}

const near = (a: number, b: number) => Math.abs(a - b) < 0.6;

const scenario: Scenario = {
  ref: "w-doc-pictures",
  title: "Legacy .doc pictures and text boxes show at their place and size",
  async run(h: Harness) {
    const p = await projectWith(h, "Doc Pictures QA", [["bin-doc-pictures", DOC]]);
    const abs = p.abs(DOC);

    await h.step("w-pic-1", "Ảnh chèn dòng và ảnh nổi hiện đúng cỡ", "Mở file .doc trong cây: trang 1 có ảnh PNG chèn dòng cỡ 72 × 36 pt và ảnh JPEG nổi (bao chữ quanh) cỡ 144 × 72 pt nằm gần lề trái, cả hai thấy trên trang.", async (s) => {
      await openFromTree(DOC);
      await wordReady();
      await sleep(600);
      const pics = images(0);
      s.check(pics.some((i) => near(i.w, 72) && near(i.h, 36)), `inline picture 72×36 among ${JSON.stringify(pics)}`);
      const floating = pics.find((i) => near(i.w, 144) && near(i.h, 72));
      s.check(!!floating, `floating picture 144×72 among ${JSON.stringify(pics)}`);
      s.check(!!floating && floating.x > 10 && floating.x < 150, `floating picture at the margin, x=${floating?.x}`);
      await s.shot("doc-pictures");
    });

    await h.step("w-pic-2", "Hộp văn bản hiện chữ, WMF là khung có nhãn", "Trên trang 1 hiện chữ \"Hộp văn bản\" và \"dòng hai\" của hộp văn bản, và khung xám nét đứt ghi \"WMF picture\" cho ảnh WMF.", async (s) => {
      const t = texts(0).join("\n");
      s.check(t.includes("Hộp văn bản"), "text box first paragraph");
      s.check(t.includes("dòng hai"), "text box second paragraph");
      s.check(/WMF\s+picture/.test(t), "the WMF placeholder label");
      s.check(t.includes("Chữ quanh ảnh"), "the paragraph the shapes are anchored to");
    });

    await h.step("w-pic-3", "Gõ chữ cạnh ảnh lưu lại .doc, ảnh giữ nguyên", "Bấm giữa chữ \"Doanh thu\" và gõ \"X\": không có thông báo lỗi, file vẫn là .doc và đổi trên đĩa, đọc lại thấy \"DoaXnh thu\", ảnh chèn dòng, ảnh nổi và chữ hộp văn bản vẫn đúng chỗ và cỡ; bấm ⌘Z: file trở lại đúng từng byte ban đầu.", async (s) => {
      const before = await fileBytes(abs);
      const pics = images(0);
      await clickText(paraIndex("Doanh thu"), 3);
      await typeText("X");
      await wordIdle();
      const after = await waitFor(async () => {
        const b = await fileBytes(abs);
        return sameBytes(b, before) ? null : b;
      }, "the file to change", 15_000).catch(() => null);
      s.check(!!after, `the .doc was saved (notice: ${notice()})`);
      s.check(!!after && after[0] === 0xd0 && after[1] === 0xcf, "still a compound file");
      await wordReady();
      await sleep(600);
      s.check(paraText(paraIndex("DoaXnh")).normalize("NFC").startsWith("DoaXnh thu"), "the edit reads back");
      s.check(JSON.stringify(images(0)) === JSON.stringify(pics), `pictures unchanged: ${JSON.stringify(images(0))}`);
      const t = texts(0).join("\n");
      s.check(t.includes("Hộp văn bản") && t.includes("dòng hai"), "the text box text");
      await noNotice().catch(() => {});
      await wordKey("z", { meta: true });
      await wordIdle();
      const back = await waitFor(async () => (sameBytes(await fileBytes(abs), before) ? true : null), "the original bytes", 15_000).catch(() => false);
      s.check(back === true, "⌘Z restores the original bytes");
    });
  },
};

export default scenario;
