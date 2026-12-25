/**
 * Tracked changes in the Word page view, on the synthetic `review-docx` (w:ins 101 by
 * An, w:del 102 by Bình, rPrChange 103 by An, w:ins 104 by Bình): the All markup view with the
 * review pane button, the pane's list, accept one, reject all, ⌘Z, and typing inside an
 * insertion (it joins it). Checked in `word/document.xml` on disk and by the Office verifier.
 */
import { click, sleep, testId, waitFor } from "../dom";
import { count, fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness, StepContext } from "../harness";
import { clickText, documentXml, noNotice, notice, paraIndex, typeText, wordIdle, wordKey, wordReady } from "../word";
import type { Scenario } from "../scenario";

const FILE = "desk/Review.docx";
/** The fixture's changes: insertions, deletions and run format changes. */
const CHANGES = 4;
const INS = /<w:ins\b/;
const DEL = /<w:del\b/;

async function verified(s: StepContext, abs: string) {
  const v = await officeVerify(abs);
  s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
}

const items = () => Array.from(document.querySelectorAll<HTMLElement>('[data-testid="word-review-item"]'));

const scenario: Scenario = {
  ref: "word-review",
  title: "Word tracked changes",
  async run(h: Harness) {
    let abs = "";
    const opened = await h.step("word-review-1", "All markup shows the review pane button", "All markup shows the review pane button.", async (s) => {
      const p = await projectWith(h, "Word Review QA", [["review-docx", FILE]]);
      abs = p.abs(FILE);
      await openFromTree(FILE);
      await wordReady();
      const all = await testId("word-review-markup-all", document, 10_000);
      s.check(all.getAttribute("aria-pressed") === "true", "All markup is the view shown");
      s.check(!!document.querySelector('[data-testid="word-review-toggle"]'), "the review pane button is in the toolbar");
      await s.shot();
    });
    if (!opened) {
      for (const [id, short] of [["word-review-2", "Pane lists the changes"], ["word-review-3", "Accept one"], ["word-review-4", "Reject all"], ["word-review-5", "⌘Z restores the bytes"], ["word-review-6", "Typing inside an insertion joins it"]]) h.skip(id, short, "", "skipped: step word-review-1 failed");
      return;
    }

    await h.step("word-review-2", "The pane lists N changes", "The pane lists N changes.", async (s) => {
      click(await testId("word-review-toggle"));
      await testId("word-review-pane", document, 5000);
      const list = await waitFor(() => (items().length ? items() : null), "the review items", 8000);
      s.check(list.length === CHANGES, `the pane lists ${list.length} changes (the file has ${CHANGES})`);
      const text = list.map((e) => e.textContent ?? "").join(" | ");
      s.check(/An/.test(text) && /Bình/.test(text), `both authors are listed (${text.slice(0, 200)})`);
      await s.shot();
    });

    await h.step("word-review-3", "Accepting one removes that w:ins wrapper", "Accepting one removes that w:ins wrapper in the XML.", async (s) => {
      const item = await waitFor(() => items().find((e) => /chèn của An/.test(e.textContent ?? "")) ?? null, "the review item of An's insertion", 5000);
      click(await waitFor(() => item.querySelector<HTMLElement>('[data-testid="word-review-item-accept"]'), "its Accept button", 3000));
      const xml = await waitFor(async () => {
        const x = await documentXml(abs);
        return x.includes('w:id="101"') ? null : x;
      }, "the w:ins of id 101 gone from the file", 10_000);
      s.check(!xml.includes('w:id="101"'), "w:ins 101 is gone");
      s.check(xml.normalize("NFC").includes("phần chèn của An"), "its text stays in the document");
      s.check(['w:id="102"', 'w:id="103"', 'w:id="104"'].every((id) => xml.includes(id)), "the other changes are untouched");
      await wordIdle();
      s.check(items().length === CHANGES - 1, `the pane lists ${items().length} changes now`);
      await verified(s, abs);
      await s.shot();
    });

    let beforeReject: Uint8Array | null = null;
    await h.step("word-review-4", "Reject all leaves no w:ins/w:del", "Reject all leaves no w:ins/w:del.", async (s) => {
      await wordIdle();
      beforeReject = await fileBytes(abs);
      click(await testId("word-review-reject-all"));
      const xml = await waitFor(async () => {
        const x = await documentXml(abs);
        return INS.test(x) || DEL.test(x) ? null : x;
      }, "no w:ins / w:del left in the file", 10_000);
      s.check(!INS.test(xml) && !DEL.test(xml), "no w:ins and no w:del in document.xml");
      s.check(!xml.includes("rPrChange"), "the format change is rejected too");
      const n = xml.normalize("NFC");
      s.check(!n.includes("Bình thêm câu này") && n.includes("phần xoá của Bình"), "the insertion is gone, the deleted text is back");
      await wordIdle();
      s.check(!!(await waitFor(() => document.querySelector('[data-testid="word-review-empty"]'), "the pane's empty state", 6000).catch(() => null)), "the pane says there are no changes");
      await verified(s, abs);
      await s.shot();
    });

    await h.step("word-review-5", "⌘Z restores the bytes", "⌘Z restores the bytes.", async (s) => {
      s.must(!!beforeReject, "the bytes before Reject all were read");
      await wordKey("z", { meta: true });
      await waitFor(async () => sameBytes(await fileBytes(abs), beforeReject!), "⌘Z to restore the bytes", 10_000).catch(() => null);
      s.check(sameBytes(await fileBytes(abs), beforeReject!), "the file is byte for byte as before Reject all");
      const xml = await documentXml(abs);
      s.check(count(xml, /<w:ins\b/) === 1 && count(xml, /<w:del\b/) === 1, "the changes are back in the XML");
      await wordIdle();
      await s.shot();
    });

    // Typing around a change goes to the file, and text typed inside
    // someone's insertion joins it, as Word does with track changes off.
    await h.step("word-review-6", "Typing inside Bình's insertion joins it", "Typing inside Bình's insertion joins it.", async (s) => {
      await wordIdle();
      // "Cuối cùng Bì|nh thêm câu này.": inside w:ins 104.
      await clickText(paraIndex("Cuối cùng"), 12);
      await noNotice();
      await typeText("X");
      // The text of w:ins 104 (the typed letter may be a run of its own).
      const insText = async () => (/<w:ins w:id="104"[^>]*>(.*?)<\/w:ins>/s.exec((await documentXml(abs)).normalize("NFC"))?.[1] ?? "").replace(/<[^>]+>/g, "");
      const text = await waitFor(async () => ((await insText()) === "BìXnh thêm câu này." ? "ok" : null), "the typed letter in w:ins 104", 10_000).catch(async () => await insText());
      s.check(!notice(), `no refusal notice${notice() ? `: "${notice()}"` : ""}`);
      s.check(text === "ok", `the letter is inside Bình's w:ins 104${text === "ok" ? "" : `: "${text}"`}`);
      await sleep(300);
      await wordIdle();
      await verified(s, abs);
      await s.shot();
    });
  },
};

export default scenario;
