/**
 * The comment margin of the Word page view on `word-comments-docx` (two
 * threads, the first with a reply), through the real entry paths: a card click selects
 * its range, a caret in a range focuses its card, ⌥⌘M on a selection opens a new comment, the
 * card's reply box, resolve button and menu (Delete) write the file. Each write is checked in
 * the XML, passes the Office verifier and is undone by one ⌘Z to the same parts. A resolve then
 * a reopen leaves `commentsExtended.xml` as Word writes it. An app hands in its own steps
 * about references to a comment and the name a comment is signed with (`comments`).
 */
import { click, frames, typeInto, waitFor } from "../dom";
import { menuItem } from "../cellMenu";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import type { Harness, StepContext } from "../harness";
import type { QaPlace } from "../host";
import { clickText, documentXml, paraIndex, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { Scenario } from "../scenario";

export const FILE = "desk/Hop dong binh luan.docx";
export const P2 = "Điều 2. Hai bên giữ nhà sạch sẽ.";
const P3 = "Điều 3. Hạn trả là ngày 5";
const NEW_TEXT = "Thêm điều khoản phạt";
const REPLY = "Đồng ý đổi.";

export const cards = () => Array.from(wordView().el.querySelectorAll<HTMLElement>('[data-testid="word-comment-card"]'));
const card = (id: string) => wordView().el.querySelector<HTMLElement>(`[data-testid="word-comment-card"][data-comment="${id}"]`);
const selected = () => (wordView() as unknown as { selection: { text: { value: string } } }).selection.text.value;
const activeCard = () => (wordView() as unknown as { comments: { active: { value: string | null } } }).comments.active.value;

async function parts(abs: string): Promise<Record<string, string | null>> {
  return {
    document: await documentXml(abs),
    comments: await zipPart(abs, "word/comments.xml"),
    extended: await zipPart(abs, "word/commentsExtended.xml"),
  };
}

export async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

/** ⌘Z, then the comment parts are back to `before`. */
async function undone(s: StepContext, abs: string, before: Record<string, string | null>, what: string) {
  await wordIdle();
  await wordKey("z", { meta: true });
  const back = await waitFor(async () => (JSON.stringify(await parts(abs)) === JSON.stringify(before) ? true : null), `${what} undone`, 15_000).catch(() => false);
  s.check(back === true, `one ⌘Z restores document.xml, comments.xml and commentsExtended.xml after ${what}`);
  await wordIdle();
}

/** Waits until the file's comments part satisfies `ok`. */
export const written = (abs: string, ok: (p: Record<string, string | null>) => boolean, what: string) =>
  waitFor(async () => {
    const p = await parts(abs);
    return ok(p) ? p : null;
  }, what, 15_000).catch(() => null);

/** `appSteps`: `wcm-6` and `wcm-7`, for an app with references to places and a name to sign with. */
export const comments = <P extends QaPlace = QaPlace>(appSteps?: (h: Harness, at: { abs: string; place: P }) => Promise<unknown>): Scenario => ({
  ref: "w-comments",
  title: "Word: the comment margin, add, reply, resolve, reopen and delete",
  async run(h: Harness) {
    h.stepDeadlineMs = 180_000;
    let abs = "";
    let place: P | null = null;
    let original: Record<string, string | null> = {};
    const opened = await h.step("wcm-0", "Open a file with comments", "word-comments-docx opens with the comment margin beside the pages: two cards, the first with its reply.", async (s) => {
      const p = await projectWith<P>(h, "Word Comments QA", [["word-comments-docx", FILE]]);
      abs = p.abs(FILE);
      place = p;
      await openFromTree(FILE);
      await wordReady();
      original = await parts(abs);
      await waitFor(() => (cards().length === 2 ? true : null), "two comment cards", 10_000).catch(() => {});
      s.must(cards().length === 2, `the margin shows 2 cards (${cards().length})`);
      const first = card("0");
      s.check(!!first?.textContent?.includes("Lan Anh") && !!first.textContent.includes("Ghi rõ số tiền."), "card 0 shows its author and text");
      const replies = first?.querySelectorAll('[data-testid="word-comment-reply"]') ?? [];
      s.check(replies.length === 1 && !!replies[0].textContent?.includes("Đã thêm ở phụ lục."), "card 0 shows the reply of the thread");
      s.check(!!wordView().el.querySelector('[data-testid="word-comments-toggle"]'), "the bar shows the comments toggle");
      await s.shot();
    });
    if (!opened) return;

    await h.step("wcm-1", "A card click selects its range; a caret in a range focuses its card", "Clicking card 0 selects \"tiền thuê\"; a click inside \"ngày 5\" focuses card 2.", async (s) => {
      click(card("0")!);
      await waitFor(() => (selected() === "tiền thuê" ? true : null), "the range selected", 5000).catch(() => {});
      s.check(selected() === "tiền thuê", `the selection reads "tiền thuê" (${selected()})`);
      await clickText(paraIndex(P3), Array.from("Điều 3. Hạn trả là ng").length);
      await waitFor(() => (activeCard() === "2" ? true : null), "card 2 focused", 5000).catch(() => {});
      s.check(activeCard() === "2", `card 2 is focused (${activeCard()})`);
    });

    await h.step("wcm-2", "⌥⌘M adds a comment on the selection; ⌘Z takes it back", "Selecting \"Hai bên\", ⌥⌘M, typing and Bình luận write comment 3 (range markers, reference run, comment and commentEx); one ⌘Z restores the parts.", async (s) => {
      const i = paraIndex(P2);
      await clickText(i, Array.from("Điều 2. ").length);
      await clickText(i, Array.from("Điều 2. Hai bên").length, true);
      s.must(selected() === "Hai bên", `"Hai bên" is selected (${selected()})`);
      await wordKey("m", { meta: true, alt: true });
      const input = await waitFor(() => wordView().el.querySelector<HTMLTextAreaElement>('[data-testid="word-comment-draft-input"]'), "the new comment's input", 5000);
      typeInto(input as unknown as HTMLInputElement, NEW_TEXT);
      await frames(2);
      click(wordView().el.querySelector<HTMLElement>('[data-testid="word-comment-submit"]')!);
      const p = await written(abs, (x) => !!x.comments?.includes(NEW_TEXT), "comment 3 written");
      s.must(!!p, "comments.xml holds the new comment");
      s.check(/<w:commentRangeStart w:id="3"\/>(<w:r>(?:(?!<\/w:r>).)*<\/w:r>)*?<w:commentRangeEnd w:id="3"\/><w:r>(<w:rPr>.*?<\/w:rPr>)?<w:commentReference w:id="3"\/><\/w:r>/.test(p!.document ?? ""), "document.xml has the range and the reference run of comment 3");
      s.check(/<w:comment w:id="3" w:author="[^"]+" w:date="[^"]+" w:initials="[^"]*">/.test(p!.comments ?? ""), "the comment has author, date and initials");
      s.check((p!.extended?.match(/<w15:commentEx /g) ?? []).length === 4, "commentsExtended.xml has its entry");
      await waitFor(() => (cards().length === 3 ? true : null), "three cards", 10_000).catch(() => {});
      s.check(cards().length === 3, `the margin shows 3 cards (${cards().length})`);
      await verified(s, abs);
      await s.shot();
      await undone(s, abs, original, "the new comment");
    });

    await h.step("wcm-3", "Reply on a card; ⌘Z takes it back", "Card 2's reply box writes a reply whose commentEx names the thread (paraIdParent); one ⌘Z restores the parts.", async (s) => {
      await waitFor(() => card("2"), "card 2", 10_000);
      click(card("2")!);
      const input = await waitFor(() => card("2")?.querySelector<HTMLTextAreaElement>('[data-testid="word-comment-reply-input"]') ?? null, "the reply box", 5000);
      typeInto(input as unknown as HTMLInputElement, REPLY);
      await frames(2);
      click(card("2")!.querySelector<HTMLElement>('[data-testid="word-comment-reply-send"]')!);
      const p = await written(abs, (x) => !!x.comments?.includes(REPLY), "the reply written");
      s.must(!!p, "comments.xml holds the reply");
      s.check(/w15:paraIdParent="1C2B3A03"/.test(p!.extended ?? ""), "the reply's commentEx names thread 2");
      s.check(/<w:commentRangeEnd w:id="2"\/><w:commentRangeEnd w:id="3"\/>|<w:commentReference w:id="2"\/><\/w:r><w:r>(<w:rPr>.*?<\/w:rPr>)?<w:commentReference w:id="3"\/>/.test(p!.document ?? ""), "the reply's markers sit next to its thread's");
      await verified(s, abs);
      await undone(s, abs, original, "the reply");
    });

    await h.step("wcm-4", "Resolve and reopen; ⌘Z after each", "The resolve button marks thread 0 done (w15:done=\"1\"); ⌘Z restores it; resolve then reopen leaves commentsExtended.xml exactly as Word wrote it.", async (s) => {
      const resolveBtn = () => card("0")!.querySelector<HTMLElement>('[data-testid="word-comment-resolve"]')!;
      click(resolveBtn());
      const done = await written(abs, (x) => /w15:paraId="1C2B3A01" w15:done="1"/.test(x.extended ?? ""), "thread 0 resolved");
      s.must(!!done, "commentsExtended.xml marks thread 0 done");
      await waitFor(() => (card("0")?.querySelector('[data-testid="word-comment-done"]') ? true : null), "the card shows resolved", 10_000).catch(() => {});
      s.check(!!card("0")?.querySelector('[data-testid="word-comment-done"]'), "card 0 shows Đã giải quyết");
      await verified(s, abs);
      await undone(s, abs, original, "the resolve");
      click(resolveBtn());
      // The state that ⌘Z has to bring back below: read from the file, never put together here.
      const resolved = await written(abs, (x) => /w15:done="1"/.test(x.extended ?? ""), "resolved again");
      s.must(!!resolved, "thread 0 is resolved again");
      await wordIdle();
      await waitFor(() => (card("0")?.querySelector('[data-testid="word-comment-done"]') ? true : null), "resolved card", 10_000).catch(() => {});
      click(resolveBtn());
      const reopened = await written(abs, (x) => !!x.extended && !/w15:done="1"/.test(x.extended), "thread 0 reopened");
      s.must(!!reopened, "the reopen is written");
      s.check(reopened!.extended === original.extended, "after the reopen commentsExtended.xml is byte for byte Word's");
      s.check(reopened!.document === original.document && reopened!.comments === original.comments, "document.xml and comments.xml are unchanged");
      await verified(s, abs);
      await undone(s, abs, resolved!, "the reopen");
      await undone(s, abs, original, "the second resolve");
    });

    await h.step("wcm-5", "Delete a comment from the card's menu; ⌘Z takes it back", "The card menu (⋯) of thread 2 offers the agent's place actions and Xoá bình luận; deleting removes the comment, its commentEx and its markers; one ⌘Z restores the parts.", async (s) => {
      click(card("2")!.querySelector<HTMLElement>('[data-testid="word-comment-menu"]')!);
      await waitFor(() => document.querySelector('[role="menu"]'), "the card menu", 5000);
      await frames(3);
      const menuText = document.querySelector('[role="menu"]')?.textContent ?? "";
      s.check(menuText.includes("comment=2"), `the menu names the place #comment=2 (${menuText.slice(0, 80)})`);
      click(await menuItem("comment-delete"));
      // Comment 0 stays: a part that is gone or cannot be read is no deleted comment.
      const p = await written(abs, (x) => !!x.comments?.includes('<w:comment w:id="0"') && !x.comments.includes('<w:comment w:id="2"'), "comment 2 deleted");
      s.must(!!p, "comments.xml no longer holds comment 2, and still comment 0");
      s.check(!!p!.document?.includes('<w:commentRangeStart w:id="0"/>') && !!p!.extended?.includes("1C2B3A01"), "document.xml and commentsExtended.xml still have thread 0");
      s.check(!/w:id="2"/.test(p!.document ?? ""), "document.xml has no marker of comment 2");
      s.check(!/1C2B3A03/.test(p!.extended ?? ""), "commentsExtended.xml drops its entry");
      await waitFor(() => (cards().length === 1 ? true : null), "one card", 10_000).catch(() => {});
      s.check(cards().length === 1, `the margin shows 1 card (${cards().length})`);
      await verified(s, abs);
      await undone(s, abs, original, "the delete");
    });

    await appSteps?.(h, { abs, place: place! });
  },
});

export default comments();
