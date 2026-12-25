/**
 * Pictures, old merged tables and fields of a legacy Word 97–2003 `.doc` edited in the
 * page view and saved back as `.doc`. The synthetic document of
 * `amba_office::doc::test_draw::pictures_fields_doc` has two inline PNGs (72 × 36 and
 * 108 × 54 pt), the sample's table whose last row ("Tổng") merges two cells the old way, a
 * paragraph with a DATE field and a footer. The person deletes the first picture, resizes the
 * second, types in the merged row and beside the field: after every write the file is still a
 * compound file and the page view, reloaded from it, shows the edit; ⌘Z walks back to the
 * original bytes. Typing before the floating picture keeps it in place beside its paragraph
 *. Inserting a page number into the footer is refused (a new field) with the
 * notice and "Lưu bản sao .docx", the file unchanged. Bold over the line with the DATE field
 * and over the line that anchors the floating pictures saves as `.doc` too. The body's
 * floating picture and text box are painted (drawings under label 0 were dropped).
 */
import { byTestId, sleep, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import { pickControl } from "../grid";
import type { DisplayList, GlyphRunItem } from "amba-office-render";
import type { Harness } from "../harness";
import { clickText, noNotice, notice, paragraphs, paraIndex, paraText, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const DOC = "desk/Anh va truong.doc";
const isCfb = (b: Uint8Array) => [0xd0, 0xcf, 0x11, 0xe0].every((v, i) => b[i] === v);

interface Pic {
  rect: { x: number; y: number; w: number; h: number };
}
const pics = (): Pic[] => (wordView() as unknown as { image: { picturesOf: (page: number) => Pic[] } }).image.picturesOf(0);
const sized = (w: number, h: number) => pics().find((p) => Math.abs(p.rect.w - w) < 1 && Math.abs(p.rect.h - h) < 1);
/** The paragraph that has `word` (the anchor paragraph's text may start with its drawings). */
function paraWith(word: string): number {
  const texts = [...paragraphs()];
  const hit = texts.find(([, text]) => text.normalize("NFC").includes(word.normalize("NFC")));
  if (!hit) throw new Error(`no paragraph with "${word}" among ${JSON.stringify(texts.map(([, text]) => text))}`);
  return hit[0];
}

/** The floating 144 × 72 pt JPEG on page 1, from the painted page, relative to the top of the paragraph that anchors it. */
function floating(start: string): { x: number; dy: number } | null {
  const list = wordView().lists.value.get(0) as DisplayList | undefined;
  const img = list?.items.find((i) => i.kind === "image" && Math.abs(i.dest.w - 144) < 1 && Math.abs(i.dest.h - 72) < 1);
  const frag = wordView().fragmentsOf(0).find((f) => f.paragraph === paraWith(start));
  if (!img || img.kind !== "image" || !frag) return null;
  return { x: img.dest.x, dy: img.dest.y - frag.rect.y };
}
/** Whether a painted glyph run on page 1 with `word` is bold. */
function bold(word: string): boolean {
  const list = wordView().lists.value.get(0) as DisplayList | undefined;
  return !!list?.items.some((i) => i.kind === "glyphs" && (i as GlyphRunItem).text.normalize("NFC").includes(word) && (list.fonts[(i as GlyphRunItem).font]?.weight ?? 400) >= 600);
}
const pageEl = () => wordView().el.querySelector<HTMLElement>('.wpv-page[data-page="0"]')!;
const ptr = (type: string, x: number, y: number, buttons = 1) => new PointerEvent(type, { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons, pointerId: 1, pointerType: "mouse", isPrimary: true });

/** A press on the picture `p`, as a person's pointer; waits for its frame. */
async function select(p: Pic): Promise<void> {
  await sleep(550);
  const r = pageEl().getBoundingClientRect();
  const k = wordView().scale.value;
  const x = r.left + (p.rect.x + p.rect.w / 2) * k;
  const y = r.top + (p.rect.y + p.rect.h / 2) * k;
  pageEl().dispatchEvent(ptr("pointerdown", x, y));
  window.dispatchEvent(ptr("pointerup", x, y, 0));
  await waitFor(() => !!byTestId("word-image-frame", wordView().el), "the frame of the selected picture", 5000);
}

const STEPS: Array<[string, string]> = [
  ["wpf-11", "Ảnh nổi và hộp văn bản hiện trên trang"],
  ["wpf-2", "Xoá một ảnh chèn dòng"],
  ["wpf-3", "Đổi cỡ ảnh còn lại"],
  ["wpf-4", "Gõ trong hàng gộp ô kiểu cũ"],
  ["wpf-5", "Gõ cạnh trường DATE"],
  ["wpf-6", "Gõ trước ảnh nổi"],
  ["wpf-9", "In đậm dòng có trường DATE"],
  ["wpf-10", "In đậm dòng neo ảnh nổi"],
  ["wpf-7", "⌘Z về file gốc"],
  ["wpf-8", "Chèn số trang vào chân trang bị từ chối"],
];

const scenario: Scenario = {
  ref: "w-doc-pictures-fields",
  title: "Legacy .doc pictures, old merged tables and fields are edited and saved back as .doc",
  async run(h: Harness) {
    const p = await projectWith(h, "Doc Pictures Fields QA", [["bin-doc-pictures-fields", DOC]]);
    const abs = p.abs(DOC);
    const states: Array<{ bytes: Uint8Array; what: string }> = [];
    /** Waits for the write of one step, records it and reloads the page view. */
    async function written(what: string): Promise<Uint8Array | null> {
      await wordIdle();
      const before = states[states.length - 1].bytes;
      const now = await waitFor(async () => {
        const b = await fileBytes(abs);
        return sameBytes(b, before) ? null : b;
      }, `the file to change (${what})`, 15_000).catch(() => null);
      if (now) states.push({ bytes: now, what });
      await wordReady();
      await sleep(600);
      return now;
    }

    const ok = await h.step("wpf-1", "Mở .doc có ảnh, bảng gộp ô và trường", "Bấm \"Anh va truong.doc\" trong cây file: trang 1 có hai ảnh chèn dòng 72 × 36 pt và 108 × 54 pt, hàng \"Tổng\" của bảng và dòng \"Ngày lập 30/11/2026\".", async (s) => {
      await openFromTree(DOC);
      await wordReady();
      await sleep(600);
      states.push({ bytes: await fileBytes(abs), what: "original" });
      s.check(!!sized(72, 36) && !!sized(108, 54), `two inline pictures among ${JSON.stringify(pics().map((q) => q.rect))}`);
      s.check(paraIndex("Tổng") >= 0, "the merged row");
      s.check(paraIndex("Ngày lập") >= 0 && paraText(paraIndex("Ngày lập")).includes("30/11/2026"), `the field paragraph: ${paraText(paraIndex("Ngày lập"))}`);
      await s.shot("doc-pictures-fields");
    });
    if (!ok) {
      for (const [id, short] of STEPS) h.skip(id, short, "", "skipped: step wpf-1 failed");
      return;
    }

    await h.step("wpf-11", "Ảnh nổi và hộp văn bản hiện trên trang", "Nhìn trang 1: ảnh JPEG nổi 144 × 72 pt cạnh dòng \"Chữ quanh ảnh\" và hộp văn bản \"Hộp văn bản / dòng hai\" của thân văn bản đều được vẽ.", async (s) => {
      const list = wordView().lists.value.get(0) as DisplayList | undefined;
      s.check(!!floating("Chữ quanh ảnh"), "the floating 144 × 72 pt JPEG is painted");
      const box = list?.items.some((i) => i.kind === "glyphs" && (i as GlyphRunItem).text.normalize("NFC").includes("Hộp văn bản".normalize("NFC")));
      s.check(!!box, "the text box text is painted");
    });

    await h.step("wpf-2", "Xoá một ảnh chèn dòng", "Bấm ảnh 72 × 36 pt rồi bấm Delete: không có thông báo lỗi, file vẫn là .doc, đọc lại chỉ còn ảnh 108 × 54 pt.", async (s) => {
      await select(sized(72, 36)!);
      await wordKey("Delete");
      const b = await written("picture deleted");
      s.check(!!b && isCfb(b), `the .doc was saved (notice: ${notice()})`);
      await waitFor(() => (!sized(72, 36) && sized(108, 54) ? true : null), "the page with one picture", 10_000).catch(() => null);
      s.check(!sized(72, 36) && !!sized(108, 54), `pictures: ${JSON.stringify(pics().map((q) => q.rect))}`);
    });

    await h.step("wpf-3", "Đổi cỡ ảnh còn lại", "Bấm ảnh 108 × 54 pt và kéo góc dưới phải về nửa chiều rộng: file vẫn là .doc, đọc lại ảnh cỡ 54 × 27 pt.", async (s) => {
      await noNotice().catch(() => {});
      const pic = sized(108, 54)!;
      await select(pic);
      const r = pageEl().getBoundingClientRect();
      const k = wordView().scale.value;
      const handle = byTestId("word-image-handle-se", wordView().el)!;
      const hr = handle.getBoundingClientRect();
      handle.dispatchEvent(ptr("pointerdown", hr.left + hr.width / 2, hr.top + hr.height / 2));
      const tx = r.left + (pic.rect.x + 54) * k;
      const ty = r.top + (pic.rect.y + 27) * k;
      for (const f of [0.3, 0.6, 1]) window.dispatchEvent(ptr("pointermove", hr.left + (tx - hr.left) * f, hr.top + (ty - hr.top) * f));
      await waitFor(() => byTestId("word-image-frame", wordView().el)?.dataset.dragging === "true", "the frame following the pointer", 3000).catch(() => null);
      window.dispatchEvent(ptr("pointerup", tx, ty, 0));
      const b = await written("picture resized");
      s.check(!!b && isCfb(b), `the .doc was saved (notice: ${notice()})`);
      const shown = await waitFor(() => sized(54, 27) ?? null, "the page drawing the smaller picture", 10_000).catch(() => null);
      s.check(!!shown, `pictures: ${JSON.stringify(pics().map((q) => q.rect))}`);
      await wordKey("Escape");
    });

    await h.step("wpf-4", "Gõ trong hàng gộp ô kiểu cũ", "Bấm sau chữ \"Tổng\" (hàng gộp hai ô kiểu Word cũ) và gõ \"1\": file vẫn là .doc, đọc lại ô ghi \"Tổng1\".", async (s) => {
      await clickText(paraIndex("Tổng"), "Tổng".length);
      await typeText("1");
      const b = await written("merged row");
      s.check(!!b && isCfb(b), `the .doc was saved (notice: ${notice()})`);
      s.check(paraText(paraIndex("Tổng1")).normalize("NFC").startsWith("Tổng1"), `cell: ${paraText(paraIndex("Tổng"))}`);
    });

    await h.step("wpf-5", "Gõ cạnh trường DATE", "Bấm sau chữ \"Ngày lập\" và gõ \"X\": file vẫn là .doc, đọc lại dòng \"Ngày lậpX 30/11/2026\" (trường ngày giữ nguyên).", async (s) => {
      await clickText(paraIndex("Ngày lập"), "Ngày lập".length);
      await typeText("X");
      const b = await written("beside the field");
      s.check(!!b && isCfb(b), `the .doc was saved (notice: ${notice()})`);
      const t = paraText(paraIndex("Ngày lậpX")).normalize("NFC");
      s.check(t.startsWith("Ngày lậpX") && t.includes("30/11/2026"), `line: ${t}`);
      await s.shot("doc-field-typed");
    });

    await h.step("wpf-6", "Gõ trước ảnh nổi", "Bấm đầu dòng \"Chữ quanh ảnh\" (dòng neo ảnh JPEG nổi 144 × 72 pt) và gõ \"A\": file vẫn là .doc, đọc lại dòng \"AChữ quanh ảnh\" và ảnh nổi vẫn ở đúng chỗ so với đoạn của nó.", async (s) => {
      await noNotice().catch(() => {});
      const was = floating("Chữ quanh ảnh");
      s.check(!!was, "the floating picture beside its paragraph");
      const at = paraWith("Chữ quanh ảnh");
      await clickText(at, paraText(at).normalize("NFC").indexOf("Chữ quanh ảnh"));
      await typeText("A");
      const b = await written("before the floating picture");
      s.check(!!b && isCfb(b), `the .doc was saved (notice: ${notice()})`);
      s.check(paraText(paraWith("AChữ quanh ảnh")).normalize("NFC").includes("AChữ quanh ảnh"), `line: ${paraText(paraWith("Chữ quanh ảnh"))}`);
      const now = await waitFor(() => floating("AChữ quanh ảnh"), "the floating picture read back", 10_000).catch(() => null);
      s.check(!!was && !!now && Math.abs(now.x - was.x) < 1 && Math.abs(now.dy - was.dy) < 1, `picture before ${JSON.stringify(was)}, after ${JSON.stringify(now)}`);
      await s.shot("doc-floating-typed");
    });

    /** Selects the whole paragraph that has `word` and presses ⌘B. */
    async function boldLine(word: string): Promise<void> {
      await noNotice().catch(() => {});
      const at = paraWith(word);
      await clickText(at, 0);
      await clickText(at, paraText(at).length, true);
      await wordKey("b", { meta: true });
    }

    await h.step("wpf-9", "In đậm dòng có trường DATE", "Chọn cả dòng \"Ngày lậpX 30/11/2026\" và bấm ⌘B: không có thông báo lỗi, file vẫn là .doc, đọc lại chữ \"Ngày lậpX\" in đậm và trường ngày vẫn hiện \"30/11/2026\".", async (s) => {
      await boldLine("Ngày lậpX");
      const b = await written("bold beside the field");
      s.check(!!b && isCfb(b), `the .doc was saved (notice: ${notice()})`);
      s.check(await waitFor(() => bold("Ngày") || null, "a bold run with Ngày", 10_000).then(() => true, () => false), "Ngày lậpX is bold");
      s.check(paraText(paraWith("Ngày lậpX")).includes("30/11/2026"), `line: ${paraText(paraWith("Ngày lậpX"))}`);
    });

    await h.step("wpf-10", "In đậm dòng neo ảnh nổi", "Chọn cả dòng \"AChữ quanh ảnh\" (dòng neo ảnh nổi) và bấm ⌘B: không có thông báo lỗi, file vẫn là .doc, đọc lại chữ in đậm và ảnh nổi vẫn ở đúng chỗ so với đoạn của nó.", async (s) => {
      const was = floating("AChữ quanh ảnh");
      await boldLine("AChữ quanh ảnh");
      const b = await written("bold over the anchors");
      s.check(!!b && isCfb(b), `the .doc was saved (notice: ${notice()})`);
      s.check(await waitFor(() => bold("quanh") || null, "a bold run with quanh", 10_000).then(() => true, () => false), "the line is bold");
      const now = await waitFor(() => floating("AChữ quanh ảnh"), "the floating picture read back", 10_000).catch(() => null);
      s.check(!!was && !!now && Math.abs(now.x - was.x) < 1 && Math.abs(now.dy - was.dy) < 1, `picture before ${JSON.stringify(was)}, after ${JSON.stringify(now)}`);
    });

    await h.step("wpf-7", "⌘Z về file gốc", "Bấm ⌘Z một lần cho mỗi bước: sau mỗi lần file trở lại đúng từng byte của bước trước, cuối cùng đúng file gốc.", async (s) => {
      for (let k = states.length - 1; k >= 1; k--) {
        await noNotice().catch(() => {});
        await wordKey("z", { meta: true });
        await wordIdle();
        const want = states[k - 1];
        const back = await waitFor(async () => (sameBytes(await fileBytes(abs), want.bytes) ? true : null), `the bytes before ${states[k].what}`, 15_000).then(() => true, () => false);
        s.check(back, `⌘Z restores the bytes before ${states[k].what}`);
        await wordReady();
      }
    });

    await h.step("wpf-8", "Chèn số trang vào chân trang bị từ chối", "Nhấp đúp vào chân trang trang 1, bấm cuối \"Chân trang\" và chọn Số trang trên thanh công cụ: hiện thông báo chưa lưu được vào .doc kèm nút \"Lưu bản sao .docx\", file giữ nguyên từng byte.", async (s) => {
      await sleep(600);
      const before = await fileBytes(abs);
      const v = wordView();
      const r = pageEl().getBoundingClientRect();
      const k = v.scale.value;
      pageEl().dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, composed: true, button: 0, clientX: r.left + 150 * k, clientY: r.bottom - 40 * k }));
      await wordIdle();
      const i = await waitFor(() => (paraIndex("Chân trang") >= 0 ? paraIndex("Chân trang") : null), "the footer paragraph", 10_000);
      await clickText(i, "Chân trang".length);
      await pickControl("pageNumber", "page");
      await wordIdle();
      await waitFor(() => notice().includes(".doc") || null, "the .doc notice", 10_000).catch(() => null);
      s.check(notice().includes(".docx"), `notice: ${notice()}`);
      s.check(!!byTestId("word-doc-save-copy", wordView().el), "the save-copy button is there");
      s.check(sameBytes(before, await fileBytes(abs)), "the .doc is byte-identical");
      await s.shot("doc-page-number-refused");
    });
  },
};

export default scenario;
