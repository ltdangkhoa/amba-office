/**
 * Pictures in the Word page view, on the synthetic `edit-docx` and a 240×120 px PNG
 * (`pic-png-wide`, 180×90 pt at 96 dpi): the "Chèn ảnh" button opens the project's image picker
 * and the picked PNG goes in at the caret; a click selects the picture and a drag of its corner
 * resizes it with the ratio kept; Delete removes it; ⌘Z takes every step back. Checked in the
 * saved package (media part, image relationship, content type, `wp:extent`), the Office verifier
 * after each write, the picture's size on the painted page, and the file reopened from the tree.
 */
import { byTestId, sleep, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipNames, zipPart } from "../files";
import { pressControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { hostCan } from "../host";
import { clickText, documentXml, fileShows, paraIndex, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Anh.docx";
const PNG = "desk/wide.png";
const P1 = "Đoạn một của bài kiểm tra";
/** EMU per point. */
const EMU_PT = 12_700;

interface Pic {
  page: number;
  paragraph: number;
  index: number;
  rect: { x: number; y: number; w: number; h: number };
}
interface ImageHook {
  picturesOf: (page: number) => Pic[];
  selected: { value: { paragraph: number; index: number } | null };
}
const image = () => (wordView() as unknown as { image: ImageHook }).image;
const pics = () => image().picturesOf(0);
const scale = () => wordView().scale.value;
const pageEl = () => wordView().el.querySelector<HTMLElement>('.wpv-page[data-page="0"]')!;

/** `{ cx, cy }` of the first `wp:extent` of the document (EMU), null without a picture. */
function extent(xml: string): { cx: number; cy: number } | null {
  const m = /<wp:extent cx="(\d+)" cy="(\d+)"/.exec(xml);
  return m ? { cx: Number(m[1]), cy: Number(m[2]) } : null;
}

const ptr = (type: string, x: number, y: number, buttons = 1) => new PointerEvent(type, { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0, buttons, pointerId: 1, pointerType: "mouse", isPrimary: true });

/** A press on the picture, as a person's pointer. */
async function clickPicture() {
  await sleep(550);
  const p = pics()[0];
  const r = pageEl().getBoundingClientRect();
  const x = r.left + (p.rect.x + p.rect.w / 2) * scale();
  const y = r.top + (p.rect.y + p.rect.h / 2) * scale();
  pageEl().dispatchEvent(ptr("pointerdown", x, y));
  window.dispatchEvent(ptr("pointerup", x, y, 0));
  await waitFor(() => !!byTestId("word-image-frame", wordView().el), "the frame of the selected picture", 5000);
}

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

const undo = async () => (await wordKey("z", { meta: true }), wordIdle());
const redo = async () => (await wordKey("z", { meta: true, shift: true }), wordIdle());

const scenario: Scenario = {
  ref: "w3-image",
  title: "Word pictures: insert, select, resize, delete, undo",
  async run(h: Harness) {
    let abs = "";
    let original: Uint8Array = new Uint8Array();
    const opened = await h.step("w3i-1", "Chèn ảnh puts the picture in", "Click in the first paragraph, press \"Chèn ảnh\" and pick the PNG in the dialog: the file gets the media part, its relationship and a 180×90 pt inline picture, and the page shows it.", async (s) => {
      const p = await projectWith(h, "Word Image QA", [["edit-docx", FILE], ["pic-png-wide", PNG]]);
      abs = p.abs(FILE);
      original = await fileBytes(abs);
      await openFromTree(FILE);
      await wordReady();
      await clickText(paraIndex(P1), Array.from(P1).length);
      await hostCan("pickPicture")(PNG, () => pressControl("insertImage"), () => s.shot("picker"));
      const { xml } = await fileShows(abs, (_, x) => x.includes("<w:drawing"), "the picture written", 12_000);
      await wordIdle();
      const e = extent(xml);
      s.check(!!e && e.cx === 240 * 9525 && e.cy === 120 * 9525, `the picture is 240×120 px at 96 dpi (${e ? `${e.cx}×${e.cy} EMU` : "none"})`);
      s.check((await zipNames(abs)).includes("word/media/image1.png"), "word/media/image1.png is in the package");
      s.check(/Target="media\/image1\.png"/.test((await zipPart(abs, "word/_rels/document.xml.rels")) ?? ""), "the main part relates to the media part");
      s.check(/Extension="png"/.test((await zipPart(abs, "[Content_Types].xml")) ?? ""), "[Content_Types].xml has the png default");
      const shown = await waitFor(() => pics()[0], "the picture painted on the page", 10_000);
      s.check(Math.abs(shown.rect.w - 180) < 1 && Math.abs(shown.rect.h - 90) < 1, `the page draws it ${Math.round(shown.rect.w)}×${Math.round(shown.rect.h)} pt`);
      s.check(wordView().editor.undoStack.value.slice(-1)[0]?.kind === "image", "the insert is one undo step");
      await verified(s, abs);
      await s.shot();
    });
    if (!opened) {
      for (const [id, short] of [["w3i-2", "Click selects, a corner drag resizes"], ["w3i-3", "Delete removes the picture"], ["w3i-4", "Undo takes the steps back"], ["w3i-5", "Redo and reopen"], ["w3i-6", "Typing goes on after the picture"]]) h.skip(id, short, "", "skipped: step w3i-1 failed");
      return;
    }

    await h.step("w3i-2", "Click selects, a corner drag resizes", "A click on the picture shows its frame with corner handles; dragging the bottom-right corner to half the width writes a 90×45 pt picture with the ratio kept.", async (s) => {
      await clickPicture();
      s.check(!!byTestId("word-image-handle-se", wordView().el) && !!byTestId("word-image-handle-nw", wordView().el), "the frame has corner handles");
      await s.shot("selected");
      const p = pics()[0];
      const r = pageEl().getBoundingClientRect();
      const k = scale();
      const handle = byTestId("word-image-handle-se", wordView().el)!;
      const hr = handle.getBoundingClientRect();
      handle.dispatchEvent(ptr("pointerdown", hr.left + hr.width / 2, hr.top + hr.height / 2));
      const tx = r.left + (p.rect.x + 90) * k;
      const ty = r.top + (p.rect.y + 45) * k;
      for (const f of [0.3, 0.6, 1]) window.dispatchEvent(ptr("pointermove", hr.left + (tx - hr.left) * f, hr.top + (ty - hr.top) * f));
      await waitFor(() => byTestId("word-image-frame", wordView().el)?.dataset.dragging === "true", "the frame following the pointer", 3000);
      window.dispatchEvent(ptr("pointerup", tx, ty, 0));
      const { xml } = await fileShows(abs, (_, x) => extent(x)?.cx === 90 * EMU_PT, "the resized picture written", 12_000);
      await wordIdle();
      const e = extent(xml)!;
      s.check(e.cx === 90 * EMU_PT && e.cy === 45 * EMU_PT, `the saved extent is 90×45 pt (${e.cx}×${e.cy} EMU)`);
      s.check(/<a:ext cx="1143000" cy="571500"\/>/.test(xml), "the picture's own a:ext follows");
      const shown = await waitFor(() => { const q = pics()[0]; return q && Math.abs(q.rect.w - 90) < 1 ? q : null; }, "the page drawing the smaller picture", 10_000);
      s.check(Math.abs(shown.rect.h - 45) < 1, `the page draws it ${Math.round(shown.rect.w)}×${Math.round(shown.rect.h)} pt`);
      s.check(wordView().editor.undoStack.value.slice(-1)[0]?.kind === "image", "the resize is one undo step");
      await verified(s, abs);
      await s.shot();
    });

    await h.step("w3i-3", "Delete removes the picture", "With the picture selected, Delete takes it out of the paragraph; the text stays. ⌘Z puts it back at the same size.", async (s) => {
      if (!byTestId("word-image-frame", wordView().el)) await clickPicture();
      await wordKey("Delete");
      const { xml } = await fileShows(abs, (_, x) => !x.includes("<w:drawing"), "the picture removed", 12_000);
      await wordIdle();
      s.check(xml.includes("Đoạn một của bài kiểm tra"), "the paragraph's text is kept");
      await waitFor(() => pics().length === 0 && !byTestId("word-image-frame", wordView().el), "the page without the picture and its frame", 10_000);
      await verified(s, abs);
      await undo();
      const back = await fileShows(abs, (_, x) => extent(x)?.cx === 90 * EMU_PT, "the picture back", 12_000);
      s.check(!!extent(back.xml), "⌘Z puts the 90×45 pt picture back");
      await waitFor(() => pics().length === 1, "the page drawing it again", 10_000);
      await s.shot();
    });

    await h.step("w3i-4", "Undo takes the steps back", "⌘Z undoes the resize (180×90 pt again) and then the insert: the file is byte for byte the original, without the media part.", async (s) => {
      await undo();
      const first = await fileShows(abs, (_, x) => extent(x)?.cx === 240 * 9525, "the resize undone", 12_000);
      s.check(extent(first.xml)?.cx === 240 * 9525, "the picture is 180×90 pt again");
      await undo();
      await waitFor(async () => sameBytes(await fileBytes(abs), original), "the original bytes back", 12_000);
      s.check(sameBytes(await fileBytes(abs), original), "the file is byte for byte the original");
      s.check(!(await zipNames(abs)).includes("word/media/image1.png"), "the media part is gone with the insert");
      await waitFor(() => pics().length === 0, "the page without the picture", 10_000);
      await verified(s, abs);
    });

    await h.step("w3i-5", "Redo, and the saved file reopened", "⌘⇧Z twice brings the picture back at 90×45 pt; the file closed and reopened from the tree still has the media part, the relationship and the extent, and the page shows the picture.", async (s) => {
      await redo();
      await redo();
      const { xml } = await fileShows(abs, (_, x) => extent(x)?.cx === 90 * EMU_PT, "the redone picture", 12_000);
      s.check(extent(xml)?.cy === 45 * EMU_PT, "redo wrote the 90×45 pt picture");
      // Away to the image and back: the viewer lays the saved file out again.
      await openFromTree(PNG);
      await sleep(600);
      await openFromTree(FILE);
      await wordReady();
      const shown = await waitFor(() => { const q = pics()[0]; return q && Math.abs(q.rect.w - 90) < 1 ? q : null; }, "the reopened page drawing the picture", 15_000);
      s.check(Math.abs(shown.rect.h - 45) < 1, `the reopened file draws it ${Math.round(shown.rect.w)}×${Math.round(shown.rect.h)} pt`);
      const saved = await documentXml(abs);
      s.check(extent(saved)?.cx === 90 * EMU_PT, "the extent is saved");
      s.check((await zipNames(abs)).includes("word/media/image1.png"), "the media part is saved");
      s.check(/Target="media\/image1\.png"/.test((await zipPart(abs, "word/_rels/document.xml.rels")) ?? ""), "the relationship is saved");
      await verified(s, abs);
      await s.shot();
    });

    await h.step("w3i-6", "Typing goes on after the picture", "The picture has its own paragraph: a click at the start of the next paragraph and typed text land in that paragraph, and the picture stays as it was.", async (s) => {
      const NEXT = "Đoạn hai nối vào đây";
      await clickText(paraIndex(NEXT), 0);
      await typeText("Xin chào ");
      await wordIdle();
      const { xml, paras } = await fileShows(abs, (ps) => ps.some((p) => p.text.startsWith("Xin chào Đoạn hai")), "the typed text written", 12_000);
      s.check(extent(xml)?.cx === 90 * EMU_PT, "the picture is unchanged");
      s.check(paras.filter((p) => p.xml.includes("<w:drawing")).every((p) => p.text === ""), "the picture's paragraph holds no text");
      await verified(s, abs);
    });
  },
};

export default scenario;
