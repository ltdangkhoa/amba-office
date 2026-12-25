/**
 * Footnotes and endnotes of a legacy Word 97–2003 `.doc` are edited in the page view and
 * saved back as `.doc`. The synthetic document of `amba_office::doc::test_writer::notes_doc`
 * (four paragraphs, a footnote on the second and an endnote on the third) opens from the tree;
 * the person inserts a footnote and types it, edits the existing footnote and types beside its
 * reference. After every write the file is still a compound file with a `WordDocument` stream
 * and the page view, reloaded from the file, shows the change; ⌘Z walks back to the original
 * bytes. A second file (`revisions_doc`: two paragraphs with a tracked insertion and deletion
 * each) has one change accepted and one rejected in the review pane, saved back as `.doc`, and
 * ⌘Z walks back to its original bytes. A third file (`comments_doc`: a ranged comment and a point
 * comment) gets a comment added and one deleted from the comment margin, saved back as `.doc`, ⌘Z
 * walks back to its original bytes, and typing in a field is refused with the notice. Editing a
 * comment's text has no page-view action; the writer's Rust tests cover it.
 */
import { byTestId, click, frames, typeInto, waitFor } from "../dom";
import { menuItem } from "../cellMenu";
import { fileBytes, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness } from "../harness";
import { clickText, noNotice, notice, paragraphs, paraIndex, paraText, placePoint, storyOf, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

const DOC = "desk/Chu thich cu.doc";
const REV = "desk/Sua doi cu.doc";
const COM = "desk/Binh luan cu.doc";
const CFB = [0xd0, 0xcf, 0x11, 0xe0];
/** "WordDocument" as UTF-16LE, the name of the main stream in the directory. */
const WORD_DOCUMENT = Array.from("WordDocument").flatMap((c) => [c.charCodeAt(0), 0]);
function stillDoc(b: Uint8Array): boolean {
  if (!CFB.every((v, i) => b[i] === v)) return false;
  outer: for (let i = 0; i + WORD_DOCUMENT.length <= b.length; i++) {
    for (let k = 0; k < WORD_DOCUMENT.length; k++) if (b[i + k] !== WORD_DOCUMENT[k]) continue outer;
    return true;
  }
  return false;
}

const NFC = (s: string) => s.normalize("NFC");

/** The notes of `kind` the page lays out: paragraph index, note id and text. */
function notesOf(kind: "footnote" | "endnote"): Array<{ i: number; text: string }> {
  if (!wordView().layout.value) return [];
  const out: Array<{ i: number; text: string }> = [];
  for (const [i, text] of paragraphs()) if (storyOf(i)?.kind === kind) out.push({ i, text: NFC(text) });
  return out;
}

/** A right click at character `offset` of `paragraph` and the menu item `id`. */
async function menuPick(paragraph: number, offset: number, id: string): Promise<void> {
  const p = await placePoint(paragraph, offset);
  const page = wordView().el.querySelector<HTMLElement>(`.wpv-page[data-page="${p.page}"]`)!;
  page.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: p.x, clientY: p.y, button: 2, buttons: 2 }));
  await waitFor(() => document.querySelector('[role="menu"]'), "the right-click menu", 5000);
  await frames(3);
  click(await menuItem(id));
  await frames(3);
}

const STEPS: Array<[string, string]> = [
  ["wdn-2", "Chèn chú thích và gõ"],
  ["wdn-3", "Sửa chú thích có sẵn"],
  ["wdn-4", "Gõ cạnh dấu chú thích"],
  ["wdn-5", "⌘Z về file gốc"],
  ["wdn-6", "Mở .doc có sửa đổi"],
  ["wdn-7", "Chấp nhận một sửa đổi"],
  ["wdn-8", "Từ chối một sửa đổi"],
  ["wdn-9", "⌘Z về file gốc (sửa đổi)"],
  ["wdn-10", "Mở .doc có bình luận"],
  ["wdn-11", "Thêm bình luận"],
  ["wdn-12", "Xoá bình luận"],
  ["wdn-13", "⌘Z về file gốc (bình luận)"],
  ["wdn-14", "Gõ trong trường bị từ chối"],
];

const scenario: Scenario = {
  ref: "w-doc-notes-comments",
  title: "Legacy .doc footnotes and endnotes are edited in the page view and saved back as .doc",
  async run(h: Harness) {
    h.stepDeadlineMs = 180_000;
    const p = await projectWith(h, "Doc Notes QA", [["bin-doc-notes", DOC], ["bin-doc-revisions", REV], ["bin-doc-comments", COM]]);
    let abs = p.abs(DOC);
    let original = new Uint8Array();
    let last = new Uint8Array();
    const seen: Uint8Array[] = [];
    /** Waits until the file changed and settled, and checks it is still a .doc. */
    async function written(what: string): Promise<Uint8Array> {
      await wordIdle();
      const now = await waitFor(async () => {
        const b = await fileBytes(abs);
        return sameBytes(b, last) ? null : b;
      }, `the file to change (${what})`, 15_000);
      await wordIdle();
      last = await fileBytes(abs);
      seen.push(last);
      await wordReady();
      return now;
    }

    const ok = await h.step("wdn-1", "Mở .doc có chú thích", "Bấm \"Chu thich cu.doc\" trong cây file: file mở thành trang Word có một chú thích cuối trang \"Nguồn cũ.\" và một chú thích cuối bài; file là compound file có luồng WordDocument.", async (s) => {
      await openFromTree(DOC);
      await wordReady();
      original = await fileBytes(abs);
      last = original;
      s.check(stillDoc(original), "a compound file with a WordDocument stream");
      const f = notesOf("footnote");
      s.check(f.length === 1 && f[0].text.includes("Nguồn cũ."), `footnotes: ${JSON.stringify(f)}`);
      s.check(notesOf("endnote").length === 1, "one endnote");
    });
    if (!ok) {
      for (const [id, short] of STEPS) h.skip(id, short, "", "skipped: step wdn-1 failed");
      return;
    }

    await h.step("wdn-2", "Chèn chú thích và gõ", "Bấm cuối đoạn \"Kết luận\", bấm chuột phải, chọn Chèn chú thích cuối trang và gõ \"Nguồn mới\": file vẫn là .doc, đọc lại có hai chú thích cuối trang, cái thứ hai ghi \"Nguồn mới\".", async (s) => {
      const i = paraIndex("Kết luận");
      await clickText(i, "Kết luận".length);
      await menuPick(i, "Kết luận".length, "insert-footnote");
      await written("insert a footnote");
      await typeText("Nguồn mới");
      const b = await written("type the footnote");
      s.check(stillDoc(b), "still a .doc");
      const f = await waitFor(() => {
        const n = notesOf("footnote");
        return n.length === 2 && n[1].text.includes("Nguồn mới") ? n : null;
      }, "two footnotes, the second typed", 15_000).catch(() => notesOf("footnote"));
      s.check(f.length === 2 && f[1].text.includes("Nguồn mới"), `footnotes: ${JSON.stringify(f)}`);
      s.check(f[0]?.text.includes("Nguồn cũ."), "the first footnote is kept");
    });

    await h.step("wdn-3", "Sửa chú thích có sẵn", "Bấm cuối chú thích \"Nguồn cũ.\" và gõ \" 2026\": file vẫn là .doc, đọc lại chú thích ghi \"Nguồn cũ. 2026\".", async (s) => {
      const n = notesOf("footnote").find((x) => x.text.includes("Nguồn cũ."));
      s.check(!!n, "the old footnote is on the page");
      if (!n) return;
      await clickText(n.i, Array.from(paraText(n.i)).length);
      await typeText(" 2026");
      const b = await written("edit the footnote");
      s.check(stillDoc(b), "still a .doc");
      const ok2 = await waitFor(() => (notesOf("footnote").some((x) => x.text.includes("Nguồn cũ. 2026")) ? true : null), "the edited footnote", 15_000).catch(() => false);
      s.check(ok2 === true, `footnotes: ${JSON.stringify(notesOf("footnote"))}`);
    });

    await h.step("wdn-4", "Gõ cạnh dấu chú thích", "Bấm sau chữ \"Xem\" của đoạn có dấu chú thích và gõ \" kỹ\": file vẫn là .doc, đọc lại đoạn ghi \"Xem kỹ chú thích\" và vẫn có hai chú thích cuối trang.", async (s) => {
      await wordKey("Escape");
      await wordIdle();
      const i = paraIndex("Xem chú thích");
      await clickText(i, 3);
      await typeText(" kỹ");
      const b = await written("type beside the reference");
      s.check(stillDoc(b), "still a .doc");
      const i2 = await waitFor(() => { try { return paraIndex("Xem kỹ chú thích"); } catch { return null; } }, "the typed paragraph", 15_000).catch(() => -1);
      s.check(i2 >= 0, "the paragraph reads Xem kỹ chú thích");
      s.check(notesOf("footnote").length === 2, `footnotes: ${notesOf("footnote").length}`);
    });

    await h.step("wdn-5", "⌘Z về file gốc", "Bấm ⌘Z nhiều lần: mỗi file trung gian vẫn là .doc và cuối cùng file trở lại đúng từng byte của file gốc.", async (s) => {
      s.check(seen.every(stillDoc), "every write kept the .doc format");
      let back = false;
      for (let k = 0; k < 12 && !back; k++) {
        await noNotice().catch(() => {});
        await wordKey("z", { meta: true });
        await wordIdle();
        back = await waitFor(async () => (sameBytes(await fileBytes(abs), original) ? true : null), "the original bytes", 4_000).then(() => true, () => false);
        s.check(stillDoc(await fileBytes(abs)), `still a .doc after ⌘Z ${k + 1}`);
        await wordReady();
      }
      s.check(back, "⌘Z restores the original bytes");
      s.check(!byTestId("word-doc-save-copy", wordView().el), "no refusal notice");
    });

    const items = () => Array.from(document.querySelectorAll<HTMLElement>('[data-testid="word-review-item"]'));
    const bodyText = () => Array.from(paragraphs().values(), NFC).join(" | ");
    /** Clicks `button` on the review item whose text matches `re`. */
    async function reviewItem(re: RegExp, button: string): Promise<void> {
      const item = await waitFor(() => items().find((e) => re.test(NFC(e.textContent ?? ""))) ?? null, `the review item ${re}`, 8000);
      click(await waitFor(() => item.querySelector<HTMLElement>(`[data-testid="${button}"]`), button, 3000));
    }

    const ok6 = await h.step("wdn-6", "Mở .doc có sửa đổi", "Bấm \"Sua doi cu.doc\" trong cây file và mở khung Sửa đổi: khung liệt kê bốn sửa đổi của Minh; file là compound file có luồng WordDocument.", async (s) => {
      abs = p.abs(REV);
      await openFromTree(REV);
      await wordReady();
      original = await fileBytes(abs);
      last = original;
      seen.length = 0;
      s.check(stillDoc(original), "a compound file with a WordDocument stream");
      click(await waitFor(() => document.querySelector<HTMLElement>('[data-testid="word-review-toggle"]'), "the review pane button", 8000));
      const list = await waitFor(() => (items().length >= 4 ? items() : null), "four review items", 8000).catch(() => items());
      s.check(list.length === 4, `the pane lists ${list.length} changes`);
    });
    if (!ok6) {
      for (const [id, short] of STEPS.slice(5)) h.skip(id, short, "", "skipped: step wdn-6 failed");
      return;
    }

    await h.step("wdn-7", "Chấp nhận một sửa đổi", "Bấm Chấp nhận ở sửa đổi chèn \"thêm\": file vẫn là .doc, đọc lại đoạn ghi \"Một thêm\" và khung còn ba sửa đổi.", async (s) => {
      await reviewItem(/thêm/, "word-review-item-accept");
      const b = await written("accept an insertion");
      s.check(stillDoc(b), "still a .doc");
      const left = await waitFor(() => (items().length === 3 ? 3 : null), "three review items", 10_000).catch(() => items().length);
      s.check(left === 3, `the pane lists ${left} changes`);
      s.check(bodyText().includes("Một thêm"), `body: ${bodyText()}`);
      s.check(!byTestId("word-doc-save-copy", wordView().el), "no refusal notice");
    });

    await h.step("wdn-8", "Từ chối một sửa đổi", "Bấm Từ chối ở sửa đổi xoá \" cũ\": file vẫn là .doc, đọc lại đoạn ghi \"Hai mới cũ\" và khung còn hai sửa đổi.", async (s) => {
      await reviewItem(/cũ/, "word-review-item-reject");
      const b = await written("reject a deletion");
      s.check(stillDoc(b), "still a .doc");
      const left = await waitFor(() => (items().length === 2 ? 2 : null), "two review items", 10_000).catch(() => items().length);
      s.check(left === 2, `the pane lists ${left} changes`);
      s.check(bodyText().includes("Hai mới cũ"), `body: ${bodyText()}`);
    });

    await h.step("wdn-9", "⌘Z về file gốc (sửa đổi)", "Bấm ⌘Z hai lần: mỗi file trung gian vẫn là .doc và file trở lại đúng từng byte của file gốc, khung lại có bốn sửa đổi.", async (s) => {
      s.check(seen.every(stillDoc), "every write kept the .doc format");
      let back = false;
      for (let k = 0; k < 6 && !back; k++) {
        await wordKey("z", { meta: true });
        await wordIdle();
        back = await waitFor(async () => (sameBytes(await fileBytes(abs), original) ? true : null), "the original bytes", 4_000).then(() => true, () => false);
        await wordReady();
      }
      s.check(back, "⌘Z restores the original bytes");
      const n = await waitFor(() => (items().length === 4 ? 4 : null), "four review items", 8000).catch(() => items().length);
      s.check(n === 4, `the pane lists ${n} changes`);
    });

    const cards = () => Array.from(wordView().el.querySelectorAll<HTMLElement>('[data-testid="word-comment-card"]'));
    const cardTexts = () => cards().map((c) => NFC(c.textContent ?? ""));
    const ok10 = await h.step("wdn-10", "Mở .doc có bình luận", "Bấm \"Binh luan cu.doc\" trong cây file: lề bình luận có hai thẻ (của Lan và của Minh); file là compound file có luồng WordDocument.", async (s) => {
      abs = p.abs(COM);
      await openFromTree(COM);
      await wordReady();
      original = await fileBytes(abs);
      last = original;
      seen.length = 0;
      s.check(stillDoc(original), "a compound file with a WordDocument stream");
      const n = await waitFor(() => (cards().length === 2 ? 2 : null), "two comment cards", 8000).catch(() => cards().length);
      s.check(n === 2, `the margin shows ${n} cards`);
    });
    if (!ok10) {
      for (const [id, short] of STEPS.slice(10)) h.skip(id, short, "", "skipped: step wdn-10 failed");
      return;
    }

    await h.step("wdn-11", "Thêm bình luận", "Chọn chữ \"đầu\" của đoạn \"Mở đầu\", bấm ⌥⌘M, gõ \"Nguồn ở đâu?\" và Bình luận: file vẫn là .doc, đọc lại lề có ba thẻ, thẻ mới ghi \"Nguồn ở đâu?\".", async (s) => {
      const i = paraIndex("Mở đầu");
      await clickText(i, 3);
      await clickText(i, 6, true);
      await wordKey("m", { meta: true, alt: true });
      const input = await waitFor(() => wordView().el.querySelector<HTMLTextAreaElement>('[data-testid="word-comment-draft-input"]'), "the new comment's input", 5000);
      typeInto(input as unknown as HTMLInputElement, "Nguồn ở đâu?");
      await frames(2);
      click(wordView().el.querySelector<HTMLElement>('[data-testid="word-comment-submit"]')!);
      const b = await written("add a comment");
      s.check(stillDoc(b), "still a .doc");
      const n = await waitFor(() => (cards().length === 3 ? 3 : null), "three comment cards", 10_000).catch(() => cards().length);
      s.check(n === 3, `the margin shows ${n} cards`);
      s.check(cardTexts().some((t) => t.includes("Nguồn ở đâu?")), `cards: ${JSON.stringify(cardTexts())}`);
      s.check(!byTestId("word-doc-save-copy", wordView().el), "no refusal notice");
    });

    await h.step("wdn-12", "Xoá bình luận", "Mở menu ⋯ của thẻ \"Ai viết đoạn này?\" và chọn Xoá bình luận: file vẫn là .doc, đọc lại lề còn hai thẻ, không còn thẻ đó.", async (s) => {
      const c = await waitFor(() => cards().find((e) => NFC(e.textContent ?? "").includes("Ai viết")) ?? null, "Minh's card", 8000);
      click(c.querySelector<HTMLElement>('[data-testid="word-comment-menu"]')!);
      await waitFor(() => document.querySelector('[role="menu"]'), "the card menu", 5000);
      await frames(3);
      click(await menuItem("comment-delete"));
      const b = await written("delete a comment");
      s.check(stillDoc(b), "still a .doc");
      const n = await waitFor(() => (cards().length === 2 ? 2 : null), "two comment cards", 10_000).catch(() => cards().length);
      s.check(n === 2, `the margin shows ${n} cards`);
      s.check(!cardTexts().some((t) => t.includes("Ai viết")), `cards: ${JSON.stringify(cardTexts())}`);
    });

    await h.step("wdn-13", "⌘Z về file gốc (bình luận)", "Bấm ⌘Z hai lần: mỗi file trung gian vẫn là .doc và file trở lại đúng từng byte của file gốc, lề lại có hai thẻ của Lan và Minh.", async (s) => {
      s.check(seen.every(stillDoc), "every write kept the .doc format");
      let back = false;
      for (let k = 0; k < 6 && !back; k++) {
        await wordKey("z", { meta: true });
        await wordIdle();
        back = await waitFor(async () => (sameBytes(await fileBytes(abs), original) ? true : null), "the original bytes", 4_000).then(() => true, () => false);
        await wordReady();
      }
      s.check(back, "⌘Z restores the original bytes");
      await waitFor(() => (cardTexts().some((t) => t.includes("Ai viết")) ? true : null), "Minh's card back", 8000).catch(() => null);
      s.check(cards().length === 2 && cardTexts().some((t) => t.includes("Ai viết")), `cards: ${JSON.stringify(cardTexts())}`);
    });

    await h.step("wdn-14", "Gõ trong trường bị từ chối", "Chọn từ chữ \"g\" của \"Trang\" đến hết số trang (kết quả của trường PAGE) và gõ \"x\": hiện thông báo không gõ được vào bên trong trường, file giữ nguyên từng byte.", async (s) => {
      const before = await fileBytes(abs);
      const i = paraIndex("Trang");
      await clickText(i, 4);
      await clickText(i, Array.from(paraText(i)).length, true);
      await typeText("x");
      const seenNotice = await waitFor(() => (/trường|field/i.test(notice()) ? notice() : null), "the field notice", 10_000).catch(() => notice());
      s.check(/trường|field/i.test(seenNotice), `notice: ${seenNotice}`);
      await wordIdle();
      s.check(sameBytes(before, await fileBytes(abs)), "the .doc is byte-identical");
    });
  },
};

export default scenario;
