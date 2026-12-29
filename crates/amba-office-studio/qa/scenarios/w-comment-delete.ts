/** A comment is deleted with the menu of its card, and one undo brings it back. */
import { click, sleep, waitFor } from "amba-office-qa/dom";
import { fileBytes, openFromTree, projectWith, sameBytes, zipPart } from "amba-office-qa/files";
import type { Scenario } from "amba-office-qa/scenario";
import { cards, FILE, verified } from "amba-office-qa/scenarios/w-comments";
import { documentXml, wordIdle, wordKey, wordReady } from "amba-office-qa/word";

const scenario: Scenario = {
  ref: "w-comment-delete",
  title: "A comment is deleted with the menu of its card",
  async run(h) {
    await h.step("w-comment-delete-1", "Delete a comment, then undo", "Open the menu of a comment's card and delete it: the comment and its marks are gone from the file, the other one stays. ⌘Z gives the file its first bytes.", async (s) => {
      const p = await projectWith(h, "Comment delete QA", [["word-comments-docx", FILE]]);
      const abs = p.abs(FILE);
      const before = await fileBytes(abs);
      const comments = async () => (await zipPart(abs, "word/comments.xml")) ?? "";
      await openFromTree(FILE);
      await wordReady();
      await waitFor(() => cards().length === 2, "two cards", 10_000);
      // The menu has these items once the file can be written; the card shows its button to resolve then.
      const card = await waitFor(() => cards().find((c) => c.dataset.comment === "2" && c.querySelector("[data-testid='word-comment-resolve']")), "a card that can be changed", 10_000);
      // Scrolling closes a menu, and the page may still move while it is laid out for the first time.
      await wordIdle();
      await sleep(300);
      click(card.querySelector("[data-testid='word-comment-menu']")!);
      const item = await waitFor(() => document.querySelector<HTMLElement>("[data-item-id='comment-delete']"), "the menu item that deletes", 5000);
      // A click that comes with the menu's first frames is lost on it.
      await sleep(100);
      click(item);
      await waitFor(async () => !(await comments()).includes('<w:comment w:id="2"'), "the comment gone from the file", 10_000);
      s.check((await comments()).includes('<w:comment w:id="0"'), "the other comment is still there");
      s.check(!/<w:comment\w+ w:id="2"/.test(await documentXml(abs)), "the text has no mark of the deleted one");
      await waitFor(() => cards().length === 1, "one card", 10_000);
      await verified(s, abs);
      await s.shot();
      await wordIdle();
      await wordKey("z", { meta: true });
      await waitFor(async () => sameBytes(await fileBytes(abs), before), "the first bytes back in the file", 10_000);
      await waitFor(() => cards().length === 2, "two cards again", 10_000);
    });
  },
};
export default scenario;
