/**
 * Slide structure editing from the thumbnail strip, on the synthetic deck
 * (`qa_fixture` "deck-pptx": six 16:9 slides "Slide QA số 1–6", slide 4 hidden).
 *
 * Every step drives the strip as a person does ("+", thumbnail clicks with ⇧, ⌘D, Delete,
 * ⌥↓, ⌘Z) and checks the file on disk: the slide order read from `ppt/presentation.xml` and
 * each slide's text, and the Office verifier (`qa_office_check`) after every write.
 * Native drag and drop is not driven (WKWebView's HTML drag needs OS input); ⌥↓ is the
 * keyboard path to the same move.
 */
import { byTestId, click, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import type { Harness, StepContext } from "../harness";
import { fileSlides, order, pickThumb, selectedThumbs, stripKey, stripShows, texts, thumb, written } from "../slides";
import type { Scenario } from "../scenario";

const FILE = "desk/Deck.pptx";

const scenario: Scenario = {
  ref: "slide-structure",
  title: "Slide structure editing",
  async run(h: Harness) {
    let abs = "";
    let original: Uint8Array | null = null;
    let current: Uint8Array = new Uint8Array();
    /** Owner writes that ⌘Z must take back, in order. */
    let writes = 0;
    const verdicts: string[] = [];
    let verified = 0;

    async function verify(s: StepContext, after: string) {
      const v = await officeVerify(abs);
      verified++;
      if (v.problems.length) verdicts.push(`${after}: ${v.problems.join("; ")}`);
      s.check(!v.problems.length, `qa_office_check passes after ${after}${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }

    const ok = await h.step("slides-1", "\"+\" adds after the selection", "Select slide 2 and press \"+\": a new slide is added right after it (slide 3) and selected.", async (s) => {
      const p = await projectWith(h, "Slides QA", [["deck-pptx", FILE]]);
      abs = p.abs(FILE);
      await openFromTree(FILE);
      await testId("slide-deck-viewer", document, 20_000);
      await stripShows(6, 20_000);
      original = await fileBytes(abs);
      current = original;
      s.must(order(await fileSlides(abs)) === "1,2,3,4,5,6", "the fixture has slides 1–6 in order");
      await pickThumb(1);
      s.check(selectedThumbs().join() === "1", `slide 2 is selected (${selectedThumbs().join()})`);
      click(await testId("slides-add"));
      current = await written(abs, current, 7, "the new slide");
      writes++;
      const got = order(await fileSlides(abs));
      s.check(got === "1,2,new,3,4,5,6", `the file has the new slide after slide 2 (${got})`);
      await waitFor(() => thumb(2)?.getAttribute("aria-current") === "true", "the new slide is the current one", 5000).catch(() => null);
      s.check(thumb(2)?.getAttribute("aria-current") === "true", "the new slide 3 is current in the strip");
      await verify(s, "+");
      await s.shot();
    });
    if (!ok || !original) {
      for (const [id, short] of [["slides-2", "⌘D duplicates"], ["slides-3", "Delete on a multi-select; deleting all is refused"], ["slides-4", "⌥↓ moves the slide"], ["slides-5", "⌘Z restores the original bytes"], ["slides-6", "qa_office_check after each step"]]) h.skip(id, short, "", "skipped: step slides-1 failed");
      return;
    }
    const first = original as Uint8Array;

    await h.step("slides-2", "⌘D duplicates", "Select slide 1 and press ⌘D: a copy of slide 1 is added right after it.", async (s) => {
      await pickThumb(0);
      await stripKey("d", { meta: true });
      current = await written(abs, current, 8, "the duplicate");
      writes++;
      const slides = await fileSlides(abs);
      s.check(order(slides) === "1,1,2,new,3,4,5,6", `slide 1 is duplicated after itself (${order(slides)})`);
      s.check(slides[0].part !== slides[1].part && slides[0].text === slides[1].text, "the copy is its own slide part with the same text");
      await verify(s, "⌘D");
      await s.shot();
    });

    await h.step("slides-3", "Delete on a multi-select removes both; deleting all is refused", "Select two slides (click, ⇧-click) and press Delete: both are removed in one step. Select every slide and press Delete: refused, the file is unchanged.", async (s) => {
      await pickThumb(0);
      await pickThumb(1, { shift: true });
      s.must(selectedThumbs().join() === "0,1", `slides 1 and 2 are selected (${selectedThumbs().join()})`);
      await stripKey("Delete");
      current = await written(abs, current, 6, "the delete");
      writes++;
      const got = order(await fileSlides(abs));
      s.check(got === "2,new,3,4,5,6", `both selected slides are gone (${got})`);
      await verify(s, "Delete");
      await s.shot("deleted");

      await pickThumb(0);
      await pickThumb(5, { shift: true });
      s.must(selectedThumbs().length === 6, `every slide is selected (${selectedThumbs().join()})`);
      await stripKey("Delete");
      const notice = await testId("slides-edit-notice", document, 4000).catch(() => null);
      const shown = notice?.textContent?.trim() ?? "";
      s.check(texts("slides_delete_last").includes(shown), `the refusal is shown ("${shown}")`);
      await sleep(1000);
      s.check(sameBytes(await fileBytes(abs), current), "the file is unchanged");
      s.check(document.querySelectorAll('[data-testid="slides-thumbs"] .sdv-thumb').length === 6, "the strip still shows 6 slides");
      await s.shot("refused");
    });

    await h.step("slides-4", "⌥↓ moves the slide", "Select slide 1 and press ⌥↓: it moves one place down.", async (s) => {
      await pickThumb(0);
      s.must(selectedThumbs().join() === "0", `only slide 1 is selected (${selectedThumbs().join()})`);
      const before = order(await fileSlides(abs));
      await stripKey("ArrowDown", { alt: true });
      current = await written(abs, current, 6, "the move");
      writes++;
      const got = order(await fileSlides(abs));
      const [a, b, ...rest] = before.split(",");
      s.check(got === [b, a, ...rest].join(","), `the first slide moved one down (${before} → ${got})`);
      s.check(thumb(1)?.getAttribute("aria-current") === "true", "the moved slide stays selected at its new place");
      await verify(s, "⌥↓");
      await s.shot();
    });

    await h.step("slides-5", "⌘Z restores the original bytes", "⌘Z once per edit takes every edit back, one step each; the file is byte-identical to the original.", async (s) => {
      const counts = [6, 8, 7, 6];
      for (let i = 0; i < writes; i++) {
        await stripKey("z", { meta: true });
        current = await written(abs, current, counts[i] ?? 6, `⌘Z ${i + 1}`);
        await verify(s, `⌘Z ${i + 1}`);
      }
      s.check(order(await fileSlides(abs)) === "1,2,3,4,5,6", "the slides are 1–6 again");
      s.check(sameBytes(current, first), `after ${writes} × ⌘Z the file is byte-identical to the original (${current.length} vs ${first.length} bytes)`);
      s.check((await fileSlides(abs))[3].hidden, "slide 4 is still hidden");
      await s.shot();
    });

    await h.step("slides-6", "qa_office_check passes after each step", "After every write above (+, ⌘D, Delete, ⌥↓, each ⌘Z) the Office verifier passes on the file on disk.", async (s) => {
      s.must(verified > 0, `the verifier ran ${verified} times`);
      s.check(!verdicts.length, verdicts.length ? `verifier problems: ${verdicts.join(" | ")}` : `the verifier passed after all ${writes * 2} writes`);
      const v = await officeVerify(abs);
      s.check(!v.problems.length, "the final file passes the verifier");
      s.check(!!byTestId("slide-deck-viewer"), "the slide view is still open");
    });
  },
};

export default scenario;
