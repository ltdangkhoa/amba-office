/**
 * Slides → PDF, on synthetic decks (`qa_fixture` "deck-pptx": six 16:9 slides
 * "Slide QA số 1–6", slide 4 hidden, notes on slide 1; "deck43-pptx": three 4:3 slides).
 *
 * The exports are driven from the slide view as a person does (toolbar "Export PDF", its
 * options menu with "Include speaker notes", and the slide's right-click menu); the written
 * `desk/<stem>.pdf` is read back with the app's pdf.js: page count, MediaBox size, text.
 */
import { click, sleep, testId, waitFor } from "../dom";
import { fileBytes, fileExists, openFromTree, projectWith, sameBytes, sizeIs, squash } from "../files";
import type { Harness } from "../harness";
import { hostCan, type QaPdf } from "../host";
import { stripShows, texts, viewTestId, viewer } from "../slides";
import type { Scenario } from "../scenario";

const DECK = "desk/Deck.pptx";
const DECK43 = "desk/Deck43.pptx";
const MENU = "desk/Menu.pptx";
const NOTES = "Ghi chú diễn giả của slide một";

/** Waits for the preview's export notice naming `rel`; its text. */
async function exportNotice(rel: string, timeout = 30_000): Promise<string> {
  const el = await waitFor(() => {
    const n = document.querySelector<HTMLElement>('[data-testid="preview-export-notice"]');
    return n && (n.textContent ?? "").includes(rel) ? n : null;
  }, `the export notice naming ${rel}`, timeout);
  return (el.textContent ?? "").trim();
}

async function openDeck(rel: string, slides: number) {
  await openFromTree(rel);
  await waitFor(() => viewer()?.querySelector('[data-testid="slides-indicator"]')?.textContent?.includes(`${slides}`), `${rel} open in the slide view`, 20_000);
  await stripShows(slides, 20_000);
}

const scenario: Scenario = {
  ref: "slides-pdf",
  title: "Slides to PDF",
  async run(h: Harness) {
    const p = await projectWith(h, "Slides PDF QA", [
      ["deck-pptx", DECK],
      ["deck43-pptx", DECK43],
      ["deck-pptx", MENU],
    ]);
    const originals = new Map<string, Uint8Array>();
    for (const f of [DECK, DECK43, MENU]) originals.set(f, await fileBytes(p.abs(f)));
    let deckPdf: QaPdf | null = null;

    await h.step("slides-pdf-1", "6 slides with 1 hidden give 5 pages of 960×540", "Export PDF on a 16:9 deck of 6 slides with one hidden: the PDF has 5 pages of 960×540 pt.", async (s) => {
      await openDeck(DECK, 6);
      click(await viewTestId("slides-export-pdf"));
      const notice = await exportNotice("desk/Deck.pdf");
      s.check(texts("md_export_success", { path: "desk/Deck.pdf" }).includes(notice), `the notice names the PDF ("${notice}")`);
      deckPdf = await hostCan("pdfInfo")(await fileBytes(p.abs("desk/Deck.pdf")));
      s.check(deckPdf.pages === 5, `5 pages (got ${deckPdf.pages})`);
      s.check(deckPdf.sizes.every((z) => sizeIs(z, 960, 540)), `every page is 960×540 (${deckPdf.sizes.map((z) => z.map(Math.round).join("×")).join(", ")})`);
      const all = squash(deckPdf.text.join(" "));
      s.check(!all.includes(squash("Slide QA số 4")), "the hidden slide 4 is not in the PDF");
      s.check(all.includes(squash("Slide QA số 5")), "slide 5 is in the PDF");
      await s.shot();
    });

    await h.step("slides-pdf-2", "4:3 gives 720×540", "Export PDF on a 4:3 deck: the pages are 720×540 pt.", async (s) => {
      await openDeck(DECK43, 3);
      click(await viewTestId("slides-export-pdf"));
      await exportNotice("desk/Deck43.pdf");
      const info = await hostCan("pdfInfo")(await fileBytes(p.abs("desk/Deck43.pdf")));
      s.check(info.pages === 3, `3 pages (got ${info.pages})`);
      s.check(info.sizes.every((z) => sizeIs(z, 720, 540)), `every page is 720×540 (${info.sizes.map((z) => z.map(Math.round).join("×")).join(", ")})`);
      await s.shot();
    });

    await h.step("slides-pdf-3", "Page 1 text contains the slide title", "The PDF's page 1 has the first slide's title as text.", async (s) => {
      const info = deckPdf as QaPdf | null;
      s.must(!!info, "the PDF of slides-pdf-1 exists");
      const page1 = info!.text[0] ?? "";
      s.check(squash(page1).includes(squash("Slide QA số 1")), `page 1 text contains "Slide QA số 1" ("${page1.slice(0, 120)}")`);
      s.check(!squash(page1).includes(squash("Slide QA số 2")), "page 1 holds slide 1 only");
    });

    await h.step("slides-pdf-5", "Notes pages are A4 portrait with slide 1's notes", "Turn on \"Include speaker notes\" and export: the pages are A4 portrait (595×842 pt) and page 1 contains slide 1's notes.", async (s) => {
      await openDeck(DECK, 6);
      click(await viewTestId("slides-export-pdf-options"));
      const box = (await testId("slides-export-notes", document, 3000)) as HTMLInputElement;
      if (!box.checked) click(box);
      await waitFor(() => box.checked, "the notes option on", 2000);
      click(await testId("slides-export-pdf-go"));
      const notice = await exportNotice("desk/Deck-notes.pdf");
      s.check(notice.includes("desk/Deck-notes.pdf"), `the notice names the notes PDF ("${notice}")`);
      const info = await hostCan("pdfInfo")(await fileBytes(p.abs("desk/Deck-notes.pdf")));
      s.check(info.pages >= 5, `one page or more per visible slide (got ${info.pages})`);
      s.check(info.sizes.every((z) => sizeIs(z, 595, 842)), `every page is A4 portrait (${info.sizes.map((z) => z.map(Math.round).join("×")).join(", ")})`);
      s.check(squash(info.text[0] ?? "").includes(squash(NOTES)), `page 1 contains slide 1's notes ("${(info.text[0] ?? "").slice(0, 160)}")`);
      await s.shot();
      // Back to slide pages for the next export (the choice is kept per viewer).
      click(await viewTestId("slides-export-pdf-options"));
      const again = (await testId("slides-export-notes", document, 3000)) as HTMLInputElement;
      if (again.checked) click(again);
      click(await viewTestId("slides-export-pdf-options"));
    });

    await h.step("slides-pdf-6", "Context menu \"Xuất PDF\" exports and names desk/<stem>.pdf", "Right-click the slide, choose \"Xuất PDF\": the export runs and the notice names desk/<stem>.pdf.", async (s) => {
      await openDeck(MENU, 6);
      s.must(!(await fileExists(p.abs("desk/Menu.pdf"))), "desk/Menu.pdf does not exist yet");
      const slide = await viewTestId("slides-main");
      const r = slide.getBoundingClientRect();
      slide.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: r.left + r.width / 2, clientY: r.top + r.height / 2, button: 2, buttons: 2 }));
      const item = await waitFor(() => document.querySelector<HTMLElement>('[data-item-id="export-pdf"]'), "the menu's PDF item", 5000);
      const label = (item.textContent ?? "").trim();
      s.check(texts("slides_export_pdf").includes(label), `the menu item reads "${label}" (vi "Xuất PDF", en "Export PDF")`);
      if (label !== "Xuất PDF") s.note(`the app runs in ${label === "Export PDF" ? "English" : "another language"}: the item is the same slides_export_pdf string`);
      await s.shot("menu");
      click(item);
      const notice = await exportNotice("desk/Menu.pdf");
      s.check(texts("md_export_success", { path: "desk/Menu.pdf" }).includes(notice), `the notice names desk/Menu.pdf ("${notice}")`);
      s.check(await fileExists(p.abs("desk/Menu.pdf")), "desk/Menu.pdf was written");
      const info = await hostCan("pdfInfo")(await fileBytes(p.abs("desk/Menu.pdf")));
      s.check(info.pages === 5, `the menu export has the 5 visible slides (got ${info.pages})`);
      await s.shot();
    });

    await h.step("slides-pdf-8", "The pptx is unchanged", "After all the exports, every exported deck is byte-identical to before.", async (s) => {
      await sleep(300);
      for (const [f, before] of originals) s.check(sameBytes(await fileBytes(p.abs(f)), before), `${f} is unchanged`);
    });
  },
};

export default scenario;
