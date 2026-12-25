/**
 * Text with half an emoji in a document (`word-comments-docx`): typed in a paragraph, and in a new
 * comment. A call with such a half is refused as a whole, so before, nothing was saved and trying
 * again did not help. The text is written without the half; the file is read to see it.
 */
import { byTestId, click, frames, waitFor } from "../dom";
import { officeVerify, openFromTree, projectWith, zipPart } from "../files";
import { HALF, hasHalf, putHalf } from "../halfChar";
import type { Harness, StepContext } from "../harness";
import type { Scenario } from "../scenario";
import { clickText, fileShows, paraIndex, paraText, wordIdle, wordKey, wordReady, wordView } from "../word";

const FILE = "desk/Nua chu.docx";
const P2 = "Điều 2. Hai bên giữ nhà sạch sẽ.";
const AT = Array.from("Điều 2.").length;

async function verify(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

const scenario: Scenario = {
  ref: "w-half-emoji",
  title: "Half an emoji in a document: a paragraph and a comment",
  async run(h: Harness) {
    const p = await projectWith(h, "Half emoji Word QA", [["word-comments-docx", FILE]]);
    const abs = p.abs(FILE);

    const opened = await h.step("wh-1", "A paragraph", "\" A½B😀\" with half an emoji arrives in one piece in Điều 2, then \"C\" is typed: the file has \" AB😀C\" there, and the rest of the paragraph.", async (s) => {
      await openFromTree(FILE);
      await wordReady();
      await clickText(paraIndex(P2), AT);
      const type = (data: string) => (byTestId("word-type-input", wordView().el) ?? wordView().el).dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data, bubbles: true, cancelable: true }));
      const sent = ` A${HALF}B😀`;
      s.must(hasHalf(new InputEvent("beforeinput", { data: sent }).data ?? ""), "the event has the half");
      type(sent);
      await frames(2);
      type("C");
      const want = "Điều 2. AB😀C Hai bên giữ nhà sạch sẽ.";
      const now = await fileShows(abs, (paras) => paras.some((x) => x.text === want), "the text in the file", 15_000).catch(() => null);
      s.check(!!now, now ? `the file has "${want}"` : "the file does not have the text");
      await wordIdle();
      s.check(paraText(paraIndex("Điều 2.")).normalize("NFC") === want, `the page: "${paraText(paraIndex("Điều 2."))}"`);
      s.check(!byTestId("word-held", wordView().el), "no bar of a text that is not saved");
      await verify(s, abs);
      await s.shot("half-paragraph");
    });
    if (!opened) return h.skip("wh-2", "A comment", "", "skipped: step wh-1 failed");

    await h.step("wh-2", "A comment", "A new comment \"Xem lại😀\" with half an emoji in it: comments.xml has it without the half.", async (s) => {
      const i = paraIndex("Điều 2.");
      await clickText(i, 0);
      await clickText(i, 6, true);
      await wordKey("m", { meta: true, alt: true });
      const input = await waitFor(() => wordView().el.querySelector<HTMLTextAreaElement>('[data-testid="word-comment-draft-input"]'), "the new comment's input", 5000);
      putHalf(input, `Xem${HALF} lại😀`);
      await frames(2);
      click(wordView().el.querySelector<HTMLElement>('[data-testid="word-comment-submit"]')!);
      const got = await waitFor(async () => {
        const xml = ((await zipPart(abs, "word/comments.xml")) ?? "").normalize("NFC");
        return xml.includes("Xem lại😀");
      }, "the comment in the file", 15_000).catch(() => false);
      s.check(got === true, "comments.xml has \"Xem lại😀\"");
      await verify(s, abs);
      await s.shot("half-comment");
    });
  },
};

export default scenario;
