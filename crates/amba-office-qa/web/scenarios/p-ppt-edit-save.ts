/**
 * A legacy PowerPoint 97–2003 `.ppt` is edited and saved back as `.ppt`. The synthetic deck
 * of `amba_office::ppt::test_writer` (3 slides, notes on two) opens from the tree; a person types
 * a new title and makes it bold, nudges a shape, adds, reorders and deletes a slide and edits the
 * notes. After every write the file is still a compound file (CFB magic) and our reader (the
 * converted twin) shows the change; ⌘Z walks back, each step to the exact bytes before it, down to
 * the original. Chèn and ⌘D are off with a tip, the host refuses a picture with a stable code and an
 * edit the .ppt cannot hold (deleting a shape) shows the notice with "Lưu bản sao .pptx". A deck
 * with a damaged record opens and its first save writes a clean file with "Đã sửa file khi lưu".
 */
import { click, frames, press, sleep, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { onTop } from "../xls";
import type { Harness } from "../harness";
import { hostCan, type QaDocument } from "../host";
import { fileSlides, inView, pickThumb, stripKey, stripShows, texts as uiTexts, viewer, viewTestId, written } from "../slides";
import type { Scenario } from "../scenario";

const PPT = "desk/Bao cao cu.ppt";
/** The same deck saved without any notes (no notes pages, no notes master). */
const PPT_NO_NOTES = "desk/Khong ghi chu.ppt";
/** The same deck with a record longer than its container. */
const PPT_DAMAGED = "desk/Hong.ppt";
const CFB = [0xd0, 0xcf, 0x11, 0xe0];
const NEW_TITLE = "Báo cáo năm";
const NEW_NOTES = "Ghi chú đã sửa";
const FIRST_NOTE = "Ghi chú đầu tiên";

interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}
interface Layout {
  width: number;
  slides: Array<{ title: string; notes: string; shapes: Array<{ id: string; rect: Rect }> }>;
  texts: Array<{ slide: number; shape: string; paragraph: number; text: string; rect: Rect }>;
}

const isCfb = (b: Uint8Array) => CFB.every((v, i) => b[i] === v);

/** `insertPicture`: the app's command that puts the picture `image` on a slide (1-based), for the refusal in `pe-9`. */
export const pptEditSave = (insertPicture: (f: QaDocument, slide: number, image: string, baseVersion: string) => Promise<unknown>): Scenario => ({
  ref: "p-ppt-edit-save",
  title: "Legacy .ppt is edited and saved back as .ppt, one undo per step",
  async run(h: Harness) {
    const p = await projectWith(h, "Ppt Edit QA", [["bin-ppt-slides", PPT], ["bin-ppt-nonotes", PPT_NO_NOTES], ["bin-ppt-damaged", PPT_DAMAGED]]);
    const abs = p.abs(PPT);
    const pid = p.project.id;
    const layout = () => hostCan("slideLayout")({ projectId: pid, path: PPT }) as Promise<Layout>;
    const main = () => viewer()!.querySelector<HTMLElement>('[data-testid="slides-main"]')!;
    const texts = async () => (await fileSlides(abs)).map((s) => s.text.normalize("NFC"));

    let current: Uint8Array = new Uint8Array();
    /** The file after each write: bytes and slide count (for the ⌘Z walk back). */
    const states: Array<{ bytes: Uint8Array; n: number; what: string }> = [];
    const keep = async (n: number, what: string) => {
      current = await written(abs, current, n, what);
      states.push({ bytes: current, n, what });
      return current;
    };
    const focusRoot = () => {
      (document.activeElement as HTMLElement | null)?.blur();
      const root = viewer()!;
      root.focus({ preventScroll: true });
      return root;
    };
    function pointer(type: string, x: number, y: number, target: EventTarget) {
      const init = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons: type.endsWith("down") ? 1 : 0, pointerId: 1, pointerType: "mouse", isPrimary: true };
      target.dispatchEvent(new (type.startsWith("pointer") ? PointerEvent : MouseEvent)(type, init));
    }
    /** The client point inside a slide-point rect of the main slide. */
    async function at(rect: Rect) {
      const l = await layout();
      const r = main().getBoundingClientRect();
      const k = r.width / l.width;
      return { x: r.left + (rect.x + Math.min(rect.w / 4, 40)) * k, y: r.top + (rect.y + rect.h / 2) * k };
    }
    async function clickShape(rect: Rect) {
      const pt = await at(rect);
      pointer("pointerdown", pt.x, pt.y, main());
      pointer("pointerup", pt.x, pt.y, window);
      await frames(3);
    }
    /** Double-clicks the title paragraph and returns the typing textarea. */
    async function beginTitle(): Promise<HTMLTextAreaElement> {
      const l = await layout();
      const t = l.texts.find((x) => x.slide === 0 && x.paragraph === 0)!;
      const pt = await at(t.rect);
      await sleep(600);
      for (let i = 0; i < 2; i++) {
        pointer("pointerdown", pt.x, pt.y, main());
        pointer("mousedown", pt.x, pt.y, main());
        pointer("pointerup", pt.x, pt.y, window);
        pointer("mouseup", pt.x, pt.y, main());
        pointer("click", pt.x, pt.y, main());
        await sleep(40);
      }
      pointer("dblclick", pt.x, pt.y, main());
      return (await waitFor(() => inView("slide-typing-input"), "the typing textarea", 5000)) as HTMLTextAreaElement;
    }
    const selectAll = (ta: HTMLTextAreaElement) => {
      ta.focus({ preventScroll: true });
      ta.setSelectionRange(0, ta.value.length);
      ta.dispatchEvent(new Event("select", { bubbles: true }));
      ta.dispatchEvent(new KeyboardEvent("keyup", { key: "ArrowRight", bubbles: true }));
    };
    const noRefusal = () => !!viewer() && !inView("slides-ppt-refused");

    const ok = await h.step("pe-1", "Mở .ppt, sửa được", "Bấm \"Bao cao cu.ppt\" trong cây file: file mở thành slide với dải ngắn \"PowerPoint 97–2003 (.ppt)\" (không còn chữ \"chỉ xem\") cùng nút [?], nút \"+\" thêm slide bấm được, và nút Chèn bị tắt.", async (s) => {
      await openFromTree(PPT);
      await viewTestId("slides-thumbs", 20_000);
      await stripShows(3, 20_000);
      current = await fileBytes(abs);
      states.push({ bytes: current, n: 3, what: "original" });
      const banner = inView("slides-legacy-banner");
      s.check(!!banner && banner.textContent!.includes("PowerPoint 97–2003 (.ppt)") && !/chỉ xem|read-only/i.test(banner.textContent!), `banner: ${banner?.textContent}`);
      s.check(!!inView("slides-legacy-help"), "the [?] tip is there");
      s.check((inView("slides-add") as HTMLButtonElement | null)?.disabled === false, "the add-slide button is enabled");
      s.check(!!(inView("slides-insert") as HTMLButtonElement | null)?.disabled, "Chèn is disabled");
      s.check(isCfb(current), "the file is a compound file");
      await s.shot("ppt-edit-open");
    });
    if (!ok) {
      for (const [id, short] of [["pe-2", "Sửa chữ tiêu đề"], ["pe-3", "In đậm tiêu đề"], ["pe-4", "Dời hình"], ["pe-5", "Thêm slide"], ["pe-6", "Đổi thứ tự slide"], ["pe-7", "Xoá slide"], ["pe-8", "Sửa ghi chú"], ["pe-9", "Chèn ảnh bị từ chối"], ["pe-10", "Thao tác .ppt không giữ được"], ["pe-11", "⌘Z về từng bước"]]) h.skip(id, short, "", "skipped: step pe-1 failed");
      return;
    }

    await h.step("pe-2", "Sửa chữ tiêu đề", "Bấm đúp tiêu đề slide 1, chọn hết, gõ \"Báo cáo năm\", Esc: file vẫn là .ppt (không phải zip), đọc lại thấy tiêu đề mới và các chữ khác giữ nguyên.", async (s) => {
      const before = await texts();
      const ta = await beginTitle();
      selectAll(ta);
      ta.setRangeText(NEW_TITLE, 0, ta.value.length, "end");
      ta.dispatchEvent(new InputEvent("input", { inputType: "insertText", data: NEW_TITLE, bubbles: true }));
      await sleep(200);
      press("Escape", {}, ta);
      await keep(3, "the new title");
      const now = await texts();
      s.check(isCfb(current), "still a compound file");
      s.check(now[0].includes(NEW_TITLE) && !now[0].includes("Báo cáo quý"), `slide 1: ${now[0]}`);
      s.check(now[1] === before[1] && now[2] === before[2], "slides 2 and 3 are unchanged");
      s.check((await layout()).slides[0].title.normalize("NFC") === NEW_TITLE, "the viewer reads the new title from the file");
      s.check(noRefusal(), "no refusal notice");
    });

    await h.step("pe-3", "In đậm tiêu đề", "Bấm đúp tiêu đề (đang đậm), chọn hết, ⌘B, Esc: tiêu đề đổi trạng thái đậm trong .ppt, các đoạn chữ khác giữ nguyên đậm/thường, file vẫn là .ppt.", async (s) => {
      const part = (await fileSlides(abs))[0].part;
      // Every run's bold flag, in order. The fixture title is already bold, so ⌘B turns it off;
      // the point is that only the title's runs change and every other run keeps its state.
      const bolds = async () => (((await zipPart(abs, part)) ?? "").match(/<a:rPr\b[^>]*>/g) ?? []).map((t) => /\bb="1"/.test(t));
      const was = await bolds();
      const ta = await beginTitle();
      selectAll(ta);
      press("b", { meta: true }, ta);
      await sleep(300);
      press("Escape", {}, ta);
      await keep(3, "the bold title");
      s.check(isCfb(current), "still a compound file");
      const now = await bolds();
      s.check(now.length === was.length && now[0] !== was[0], `title bold: ${was[0]} -> ${now[0]}`);
      s.check(now.slice(1).every((b, i) => b === was[i + 1]), `other runs keep their bold state: ${was.slice(1)} -> ${now.slice(1)}`);
      s.check((await texts())[0].includes(NEW_TITLE), "the title text is kept");
    });

    await h.step("pe-4", "Dời hình", "Chọn hình chữ nhật \"Blue box!\" ở slide 2, Shift+→: hình dời sang phải 10 điểm, file vẫn là .ppt và chữ trong hình không đổi.", async (s) => {
      await pickThumb(1);
      await sleep(400);
      const l0 = await layout();
      const t = l0.texts.find((x) => x.slide === 1 && x.text.includes("Blue box!"))!;
      const shape = l0.slides[1].shapes.find((x) => x.id === t.shape)!;
      await clickShape(shape.rect);
      const root = focusRoot();
      press("ArrowRight", { shift: true }, root);
      await keep(3, "the moved shape");
      const l1 = await layout();
      const moved = l1.slides[1].shapes.find((x) => x.id === t.shape)!;
      s.check(isCfb(current), "still a compound file");
      s.check(Math.abs(moved.rect.x - (shape.rect.x + 10)) < 1.5 && Math.abs(moved.rect.y - shape.rect.y) < 1.5, `x ${shape.rect.x.toFixed(1)} -> ${moved.rect.x.toFixed(1)}, y ${shape.rect.y.toFixed(1)} -> ${moved.rect.y.toFixed(1)}`);
      s.check(Math.abs(moved.rect.w - shape.rect.w) < 1.5 && Math.abs(moved.rect.h - shape.rect.h) < 1.5, "the size is unchanged");
      s.check(l1.texts.some((x) => x.slide === 1 && x.text.includes("Blue box!")), "the shape's text is kept");
    });

    await h.step("pe-5", "Thêm slide", "Chọn slide 1 và bấm \"+\": có 4 slide, slide mới nằm ngay sau slide 1, file vẫn là .ppt.", async (s) => {
      await pickThumb(0);
      click((await viewTestId("slides-add")) as HTMLElement);
      await keep(4, "the added slide");
      const t = await texts();
      s.check(isCfb(current), "still a compound file");
      s.check(t.length === 4, `${t.length} slides`);
      s.check(t[0].includes(NEW_TITLE) && t[2].includes("Blue box!"), `order: ${t.map((x) => x.slice(0, 18)).join(" | ")}`);
      s.check(!t[1].includes("Blue box!") && !t[1].includes(NEW_TITLE), "slide 2 is the new one");
    });

    await h.step("pe-6", "Đổi thứ tự slide", "Chọn slide 3 (có \"Blue box!\") và bấm ⌥↑: nó lên vị trí 2, slide trống xuống vị trí 3.", async (s) => {
      await pickThumb(2);
      await stripKey("ArrowUp", { alt: true });
      await keep(4, "the moved slide");
      const t = await texts();
      s.check(isCfb(current), "still a compound file");
      s.check(t[1].includes("Blue box!") && !t[2].includes("Blue box!"), `order: ${t.map((x) => x.slice(0, 18)).join(" | ")}`);
    });

    await h.step("pe-7", "Xoá slide", "Chọn slide trống ở vị trí 3 và bấm Delete trên dải slide: còn 3 slide, thứ tự là slide 1, slide có \"Blue box!\", slide bảng.", async (s) => {
      await pickThumb(2);
      await stripKey("Delete");
      await keep(3, "the deleted slide");
      const t = await texts();
      s.check(isCfb(current), "still a compound file");
      s.check(t.length === 3, `${t.length} slides`);
      s.check(t[0].includes(NEW_TITLE) && t[1].includes("Blue box!") && t[2].includes("Tên"), `order: ${t.map((x) => x.slice(0, 18)).join(" | ")}`);
    });

    await h.step("pe-8", "Sửa ghi chú", "Chọn slide 1, gõ \"Ghi chú đã sửa\" vào ô ghi chú: ghi chú mới nằm trong file .ppt (đọc lại thấy), file vẫn là .ppt.", async (s) => {
      await pickThumb(0);
      await sleep(400);
      const box = (await viewTestId("slides-notes-input")) as HTMLTextAreaElement;
      box.focus();
      box.value = NEW_NOTES;
      box.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: "x" }));
      await keep(3, "the notes");
      s.check(isCfb(current), "still a compound file");
      s.check((await layout()).slides[0].notes.normalize("NFC") === NEW_NOTES, "the layout read from the file has the notes");
      s.check((await layout()).slides[1].notes === "Ghi chú slide hai", "slide 2 keeps its notes");
    });

    await h.step("pe-9", "Chèn ảnh và ⌘D bị từ chối", "Nút Chèn bị tắt; ⌘D hiện thông báo \"…Lưu bản sao .pptx…\"; gọi thẳng lệnh chèn ảnh của host (pptx_insert_picture) trả mã ppt_shape_unsupported. File không đổi một byte.", async (s) => {
      const before = await fileBytes(abs);
      s.check(!!(inView("slides-insert") as HTMLButtonElement | null)?.disabled, "Chèn is disabled");
      press("d", { meta: true }, focusRoot());
      await sleep(500);
      s.check((inView("slides-edit-notice")?.textContent ?? "").includes(".pptx"), `notice: ${inView("slides-edit-notice")?.textContent}`);
      const baseVersion = await (hostCan("slideLayout")({ projectId: pid, path: PPT }) as Promise<{ fileVersion: string }>).then((l) => l.fileVersion);
      const err = await insertPicture({ projectId: pid, path: PPT }, 1, "desk/none.png", baseVersion).then(() => null, (e) => e as { message?: string });
      s.check(!!err && String(err.message ?? "").startsWith("ppt_shape_unsupported"), `host refusal: ${JSON.stringify(err)}`);
      s.check(sameBytes(before, await fileBytes(abs)), "the file is byte-identical");
    });

    await h.step("pe-10", "Xoá hình: báo \"Lưu bản sao .pptx\"", "Chọn một hình ở slide 2 và nhấn Delete: .ppt chưa giữ được thao tác này nên hiện thông báo kèm nút \"Lưu bản sao .pptx\"; file không đổi byte nào.", async (s) => {
      await pickThumb(1);
      await sleep(400);
      const before = await fileBytes(abs);
      const l = await layout();
      const t = l.texts.find((x) => x.slide === 1 && x.text.includes("Blue box!"))!;
      await clickShape(l.slides[1].shapes.find((x) => x.id === t.shape)!.rect);
      await waitFor(noRefusal, "an earlier refusal to go", 15_000);
      press("Delete", {}, focusRoot());
      const notice = await waitFor(() => inView("slides-ppt-refused"), "the refusal notice", 8000);
      s.check(notice.textContent!.includes("Lưu bản sao .pptx"), `notice: ${notice.textContent}`);
      s.check(!!inView("slides-ppt-save-copy"), "the save-a-copy button is there");
      s.check(sameBytes(before, await fileBytes(abs)), "the file is byte-identical");
      await s.shot("ppt-refused");
    });

    await h.step("pe-11", "⌘Z về từng bước, về đúng file gốc", "Nhấn ⌘Z cho tới khi file trở lại từng bước trước, cuối cùng giống file gốc từng byte.", async (s) => {
      s.must(states.length > 1, `${states.length - 1} writes to undo`);
      for (let i = states.length - 1; i >= 1; i--) {
        const want = states[i - 1];
        let presses = 0;
        while (!sameBytes(current, want.bytes) && presses < 4) {
          const root = focusRoot();
          press("z", { meta: true }, root);
          presses++;
          await sleep(900);
          current = await fileBytes(abs);
        }
        s.check(sameBytes(current, want.bytes), `after undoing ${states[i].what} the file is as ${want.what} (${presses} press${presses === 1 ? "" : "es"})`);
      }
      s.check(sameBytes(current, states[0].bytes), "the file is byte-identical to the original");
      s.check(isCfb(current), "and still a compound file");
      s.check((await texts())[0].includes("Báo cáo quý"), "the original title is back");
      await s.shot("ppt-undone");
    });

    await h.step("pe-12", "Ghi chú đầu tiên cho .ppt chưa có ghi chú", "Mở \"Khong ghi chu.ppt\" (không có trang ghi chú nào), chọn slide 2, gõ \"Ghi chú đầu tiên\" vào ô ghi chú: file vẫn là .ppt, mở lại thấy ghi chú ở slide 2, các slide khác vẫn không có ghi chú.", async (s) => {
      const abs2 = p.abs(PPT_NO_NOTES);
      const layout2 = () => hostCan("slideLayout")({ projectId: pid, path: PPT_NO_NOTES }) as Promise<Layout>;
      const before = await fileBytes(abs2);
      s.check((await layout2()).slides.every((x) => !x.notes), "the deck starts without notes");
      await openFromTree(PPT_NO_NOTES);
      await viewTestId("slides-thumbs", 20_000);
      await stripShows(3, 20_000);
      await pickThumb(1);
      await sleep(400);
      const box = (await viewTestId("slides-notes-input")) as HTMLTextAreaElement;
      box.focus();
      box.value = FIRST_NOTE;
      box.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: "x" }));
      const after = await written(abs2, before, 3, "the first note");
      s.check(isCfb(after), "still a compound file");
      s.check(noRefusal(), "no refusal notice");
      const notes = (await layout2()).slides.map((x) => x.notes.normalize("NFC"));
      s.check(notes[1] === FIRST_NOTE && !notes[0] && !notes[2], `notes read back: ${JSON.stringify(notes)}`);
      await s.shot("ppt-first-note");
    });

    await h.step("pe-13", "File .ppt hỏng nhẹ: mở được, lưu xong báo đã sửa", "Mở \"Hong.ppt\" (một bản ghi dài quá khung chứa): file mở thành 3 slide như \"Bao cao cu.ppt\". Gõ \"Ghi chú đã sửa\" vào ô ghi chú slide 1: file vẫn là .ppt, mở lại thấy ghi chú mới, và hiện dòng \"Đã sửa file khi lưu.\" có nút [?].", async (s) => {
      const abs3 = p.abs(PPT_DAMAGED);
      const before = await fileBytes(abs3);
      await openFromTree(PPT_DAMAGED);
      await viewTestId("slides-thumbs", 20_000);
      await stripShows(3, 20_000);
      s.check(onTop("[data-testid='preview-bin-repaired']").length === 0, "no notice before the save");
      await pickThumb(0);
      await sleep(400);
      const box = (await viewTestId("slides-notes-input")) as HTMLTextAreaElement;
      box.focus();
      box.value = NEW_NOTES;
      box.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: "x" }));
      const after = await written(abs3, before, 3, "the notes of the damaged deck");
      s.check(isCfb(after), "still a compound file");
      const notes = (await (hostCan("slideLayout")({ projectId: pid, path: PPT_DAMAGED }) as Promise<Layout>)).slides.map((x) => x.notes.normalize("NFC"));
      s.check(notes[0] === NEW_NOTES, `notes read back: ${JSON.stringify(notes)}`);
      const line = await waitFor(() => onTop("[data-testid='preview-bin-repaired']")[0], "the repaired notice", 15_000);
      s.check(uiTexts("bin_save_repaired").some((t) => line.textContent!.includes(t)), `notice: ${line.textContent}`);
      s.check(!!onTop("[data-testid='preview-bin-repaired-tip']")[0], "the [?] tip is there");
      await s.shot("ppt-repaired");
    });
  },
});
