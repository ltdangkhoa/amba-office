/**
 * Workbook → PDF: the "PDF" button of the canvas grid, the page setup dialog with its
 * live preview, and the written `desk/<name>.pdf`, read back with the app's PDF reader (page count,
 * MediaBox, text). Fixtures (synthetic): `rows-xlsx` (sheet `Rows`: title in A1 + 300 rows, one column),
 * `grid-xlsx` (sheet `Grid`: 20 rows × A–C, each cell `R<row><col>`), `bctc-print-xlsx` (sheet
 * `BCTC`: landscape A4, footer `Trang &P/&N`, -1234567 in the accounting format, 90 rows).
 * Step x-pdf-1 is for an app with a file header; without it x-pdf-2 opens the file.
 */
import { byTestId as anyTestId, click, frames, sleep, testId as anyTestIdWait, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, sizeIs, squash, zipPart } from "../files";
import { clickCell, gridKey, sameRect, selection, settle, version, viewerRoot } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host, hostCan, type QaPdf } from "../host";
import type { Scenario } from "../scenario";

/** Test ids inside the front viewer: a file opened earlier keeps its hidden viewer in the page. */
const byTestId = (id: string) => anyTestId(id, viewerRoot());
const testId = (id: string, _root?: ParentNode, timeout = 10_000) => anyTestIdWait(id, viewerRoot(), timeout);

const mountedGrids = () => ((window as unknown as { __ambaCanvasGrids?: unknown[] }).__ambaCanvasGrids ?? []).length;

async function openSheet(rel: string) {
  const before = mountedGrids();
  await openFromTree(rel);
  await waitFor(() => mountedGrids() > before, `a grid for ${rel}`, 20_000);
  await waitFor(() => anyTestId("canvas-sheet-viewer"), "the sheet viewer", 20_000);
  await waitFor(() => version(), "the sheet layout", 20_000);
  await sleep(200);
}

const dialog = () => byTestId("sheet-pdf-dialog");

/** Opens the dialog from the grid's PDF button and waits for its first preview. */
async function openDialog(): Promise<HTMLElement> {
  if (dialog()) await closeDialog();
  await host().startPdfExport();
  const d = await testId("sheet-pdf-dialog", document, 10_000);
  await previewTotal();
  return d;
}

async function closeDialog() {
  const backdrop = viewerRoot().querySelector<HTMLElement>(".sheet-pdf-backdrop");
  if (backdrop) {
    const r = backdrop.getBoundingClientRect();
    const ev = (type: string) => backdrop.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true, clientX: r.left + 2, clientY: r.top + 2, pointerId: 1, isPrimary: true }));
    ev("pointerdown");
  }
  await waitFor(() => !dialog(), "the PDF dialog to close", 5000);
}

/** The preview's "N pages" once it has settled (two equal reads past the 250 ms debounce). */
async function previewTotal(): Promise<number> {
  let last = "";
  return waitFor(async () => {
    const text = byTestId("sheet-pdf-total")?.textContent?.trim() ?? "";
    const loading = !!dialog()?.querySelector(".sheet-pdf-muted:not([data-testid])");
    if (!text || loading || text !== last) {
      last = text;
      await sleep(350);
      return null;
    }
    const n = Number(/\d+/.exec(text)?.[0]);
    return Number.isFinite(n) && n > 0 ? n : null;
  }, "the preview's page total", 20_000);
}

/** Dark pixels on the preview's canvas once it shows page `n` (from 1) with something printed on it; 0 after 5 s without. */
async function previewInk(n: number): Promise<number> {
  const count = () => {
    const page = byTestId("sheet-pdf-page");
    const c = page?.querySelector("canvas");
    if (!page || !c?.width || !c.height || page.dataset.slide !== String(n - 1) || page.dataset.painted !== "true") return 0;
    const d = c.getContext("2d")!.getImageData(0, 0, c.width, c.height).data;
    let dark = 0;
    for (let i = 0; i < d.length; i += 4) if (d[i + 3] > 200 && d[i] + d[i + 1] + d[i + 2] < 450) dark++;
    return dark;
  };
  return waitFor(() => count() || null, `text painted on page ${n} of the preview`, 5000).catch(() => 0);
}

function choose(id: string, value: string) {
  const sel = byTestId(id) as HTMLSelectElement | null;
  if (!sel) throw new Error(`no select ${id}`);
  sel.value = value;
  sel.dispatchEvent(new Event("change", { bubbles: true }));
}

/** Clicks Export for the file `rel`; the dialog closes once the PDF is written (an error keeps it open). */
async function exportAndRead({ rel, abs }: { rel: string; abs: string }): Promise<QaPdf> {
  await host().willSave(rel);
  click(await testId("sheet-pdf-export"));
  await waitFor(() => {
    const err = byTestId("sheet-pdf-error")?.textContent?.trim();
    if (err) throw new Error(`export refused: ${err}`);
    return !dialog();
  }, "the dialog to close after the export", 30_000);
  return hostCan("pdfInfo")(await fileBytes(abs));
}

const fmtSizes = (i: QaPdf) => [...new Set(i.sizes.map(([w, h]) => `${Math.round(w)}×${Math.round(h)}`))].join(", ");

function pageText(s: StepContext, info: QaPdf, page: number): string {
  const t = info.text[page - 1] ?? "";
  s.note(`page ${page} text: ${t.slice(0, 160)}`);
  return t;
}

const scenario: Scenario = {
  ref: "x-pdf-export",
  title: "Excel to PDF: engine and page setup dialog",
  async run(h: Harness) {
    const p = await projectWith(h, "PDF QA", [
      ["rows-xlsx", "desk/Rows.xlsx"],
      ["grid-xlsx", "desk/Grid.xlsx"],
      ["bctc-print-xlsx", "desk/BCTCIn.xlsx"],
    ]);
    const rows = p.abs("desk/Rows.xlsx");
    const pdfAt = (rel: string) => ({ rel, abs: p.abs(rel) });
    const rowsPdf = pdfAt("desk/Rows.pdf");
    const original = await fileBytes(rows);

    const opened = await h.step("x-pdf-1", "The PDF button opens the dialog", "Open the header ⋯ menu and pick [data-testid=preview-export-pdf]: [data-testid=sheet-pdf-dialog] is visible.", async (s) => {
      await openSheet("desk/Rows.xlsx");
      const d = await openDialog();
      const r = d.getBoundingClientRect();
      s.check(r.width > 100 && r.height > 100 && getComputedStyle(d).visibility !== "hidden", `the dialog is visible (${Math.round(r.width)}×${Math.round(r.height)})`);
      s.check(!!byTestId("sheet-pdf-page"), "the preview paints a page");
      const ink = await previewInk(1);
      s.check(ink > 20, `page 1 of the preview has text on it (${ink} dark pixels)`);
      await s.shot();
    });
    if (!opened) {
      for (const id of ["x-pdf-2", "x-pdf-3", "x-pdf-5", "x-pdf-7", "x-pdf-10", "x-pdf-11", "x-pdf-12", "x-pdf-13", "x-pdf-8", "x-pdf-text-4", "x-pdf-text-5", "x-pdf-text-8"]) h.skip(id, "", "", "skipped: x-pdf-1 failed");
      return;
    }

    await h.step("x-pdf-2", "The page count matches the PDF", "On a 1-column, 301-row sheet, [data-testid=sheet-pdf-total] equals the exported PDF's page count.", async (s) => {
      if (!mountedGrids()) await openSheet("desk/Rows.xlsx");
      if (!dialog()) await openDialog();
      const total = await previewTotal();
      s.check(total > 1, `the preview shows ${total} pages`);
      const info = await exportAndRead(rowsPdf);
      s.check(info.pages === total, `the PDF has ${info.pages} pages, the dialog said ${total}`);
      await s.shot();
    });

    await h.step("x-pdf-3", "Landscape A4: every page about 842×595", "Choose Landscape and A4: every page's MediaBox is about 842×595 pt.", async (s) => {
      await openDialog();
      click(await testId("sheet-pdf-landscape"));
      choose("sheet-pdf-paper", "a4");
      await previewTotal();
      const info = await exportAndRead(rowsPdf);
      s.check(info.pages > 0 && info.sizes.every((x) => sizeIs(x, 842, 595)), `every page is 842×595 (${info.pages} pages: ${fmtSizes(info)})`);
      await s.shot();
    });

    await h.step("x-pdf-5", "Fit to one page", "Fit sheet on one page: the 300-row sheet gives 1 page in the preview and in the PDF.", async (s) => {
      await openDialog();
      choose("sheet-pdf-fit", "page");
      const total = await previewTotal();
      s.check(total === 1, `the preview shows ${total} page(s)`);
      await s.shot("preview");
      const info = await exportAndRead(rowsPdf);
      s.check(info.pages === 1, `the PDF has ${info.pages} page(s)`);
      s.check(squash(info.text[0] ?? "").includes("Dòngsố300"), "the one page holds the last row (Dòng số 300)");
    });

    await h.step("x-pdf-7", "Title rows repeat", "Select row 1, then [data-testid=sheet-pdf-titles-from-selection]: page 2's text contains the row-1 title.", async (s) => {
      await closeDialog().catch(() => {});
      await clickCell(0, 0);
      s.must(sameRect(selection(), { firstRow: 0, firstCol: 0, lastRow: 0, lastCol: 0 }), "row 1 (A1) is selected");
      await openDialog();
      click(await testId("sheet-pdf-titles-from-selection"));
      await waitFor(() => byTestId("sheet-pdf-titles")?.textContent?.trim() === "1:1", "title rows 1:1", 5000);
      await previewTotal();
      const info = await exportAndRead(rowsPdf);
      s.must(info.pages >= 2, `the PDF has ${info.pages} pages`);
      const t = squash(pageText(s, info, 2));
      s.check(t.includes("TiêuđềQAlặplại"), "page 2 repeats the title of row 1");
      s.check(!squash(info.text[0] ?? "").includes("Dòngsố001") || squash(info.text[0] ?? "").includes("TiêuđềQA"), "page 1 starts with the title");
      await s.shot();
    });

    await h.step("x-pdf-10", "Preview navigation", "[data-testid=sheet-pdf-next] shows page 2 of N.", async (s) => {
      await openDialog();
      const total = await previewTotal();
      s.must(total >= 2, `the job has ${total} pages`);
      click(await testId("sheet-pdf-next"));
      const shown = await waitFor(() => {
        const t = byTestId("sheet-pdf-count")?.textContent?.trim() ?? "";
        return /\b2\b/.test(t) ? t : null;
      }, "page 2 in the counter", 5000);
      const nums = (shown.match(/\d+/g) ?? []).map(Number);
      s.check(nums[0] === 2 && nums[1] === total, `the counter reads "${shown}" (2 of ${total})`);
      await frames(4);
      s.check(!!byTestId("sheet-pdf-page"), "page 2 is painted");
      const ink = await previewInk(2);
      s.check(ink > 20, `page 2 of the preview has text on it (${ink} dark pixels)`);
      s.check(!(byTestId("sheet-pdf-prev") as HTMLButtonElement).disabled, "Previous is enabled on page 2");
      await s.shot();
    });

    await h.step("x-pdf-11", "The file is untouched", "Exporting with \"save to file\" unchecked leaves the workbook's bytes unchanged.", async (s) => {
      await openDialog();
      click(await testId("sheet-pdf-landscape"));
      const save = byTestId("sheet-pdf-save") as HTMLInputElement | null;
      s.check(!!save && !save.checked, "\"save to file\" is offered and unchecked");
      await previewTotal();
      await exportAndRead(rowsPdf);
      s.check(sameBytes(original, await fileBytes(rows)), "Rows.xlsx is byte-identical after all exports so far");
      await s.shot();
    });

    let saved = false;
    await h.step("x-pdf-12", "Save to file writes the setup", "Landscape with \"save to file\" checked: the sheet's pageSetup has orientation=\"landscape\".", async (s) => {
      await openDialog();
      click(await testId("sheet-pdf-landscape"));
      const save = (await testId("sheet-pdf-save")) as HTMLInputElement;
      save.click();
      await frames(2);
      s.must(save.checked, "\"save to file\" is checked");
      await previewTotal();
      const prev = version();
      await exportAndRead(rowsPdf);
      await settle(prev, "the page setup write");
      const sheet = (await zipPart(rows, "xl/worksheets/sheet1.xml")) ?? "";
      const setup = /<pageSetup\b[^>]*>/.exec(sheet)?.[0] ?? "";
      s.check(/orientation="landscape"/.test(setup), `pageSetup: ${setup || "none"}`);
      const v = await officeVerify(rows);
      s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
      saved = !sameBytes(original, await fileBytes(rows));
      s.check(saved, "the workbook was written");
      await s.shot();
    });

    if (!saved) h.skip("x-pdf-13", "⌘Z restores the original bytes", "", "skipped: x-pdf-12 wrote nothing to undo");
    else
      await h.step("x-pdf-13", "⌘Z restores the original bytes", "⌘Z after saving the setup restores the workbook's original bytes.", async (s) => {
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, "⌘Z of the page setup");
        const now = await fileBytes(rows);
        s.check(sameBytes(original, now), `Rows.xlsx is byte-identical to the original (${now.length} vs ${original.length} bytes)`);
        const sheet = (await zipPart(rows, "xl/worksheets/sheet1.xml")) ?? "";
        s.check(!/orientation="landscape"/.test(sheet), "no landscape pageSetup after ⌘Z");
        await s.shot();
      });

    await h.step("x-pdf-8", "Print area", "Print area A1:B10 from the selection gives 1 page with no row-11 or column-C text.", async (s) => {
      await openSheet("desk/Grid.xlsx");
      await clickCell(0, 0);
      await clickCell(9, 1, true);
      s.must(sameRect(selection(), { firstRow: 0, firstCol: 0, lastRow: 9, lastCol: 1 }), "A1:B10 is selected");
      await openDialog();
      click(await testId("sheet-pdf-area-from-selection"));
      await waitFor(() => byTestId("sheet-pdf-area")?.textContent?.trim() === "A1:B10", "print area A1:B10", 5000);
      const total = await previewTotal();
      s.check(total === 1, `the preview shows ${total} page(s)`);
      const info = await exportAndRead(pdfAt("desk/Grid.pdf"));
      const t = info.text.join(" ");
      s.note(`text: ${t.slice(0, 200)}`);
      s.check(info.pages === 1, `the PDF has ${info.pages} page(s)`);
      s.check(t.includes("R1A") && t.includes("R10B"), "A1 and B10 are printed");
      s.check(!/R1[1-9][ABC]|R20[ABC]/.test(t), "no row-11..20 text");
      s.check(!/R\d+C/.test(t), "no column-C text");
      await s.shot();
    });

    let bctc: QaPdf | null = null;
    await h.step("x-pdf-text-4", "Footer Trang &P/&N", "The footer \"Trang &P/&N\" renders as \"Trang 2/N\" on page 2.", async (s) => {
      await openSheet("desk/BCTCIn.xlsx");
      await openDialog();
      s.check(!!byTestId("sheet-pdf-landscape")?.classList.contains("on"), "the dialog starts from the file's landscape setup");
      const info = await exportAndRead(pdfAt("desk/BCTCIn.pdf"));
      bctc = info;
      s.must(info.pages >= 2, `the PDF has ${info.pages} pages`);
      const t = squash(pageText(s, info, 2));
      s.check(t.includes(`Trang2/${info.pages}`), `page 2 shows "Trang 2/${info.pages}"`);
      s.check(squash(info.text[0]).includes(`Trang1/${info.pages}`), `page 1 shows "Trang 1/${info.pages}"`);
      await s.shot();
    });

    await h.step("x-pdf-text-5", "Accounting negative in parentheses (vi)", "-1234567 in the accounting format with locale vi shows \"(1.234.567)\".", async (s) => {
      const res = await host().exportPdfBytes({ projectId: p.project.id, path: "desk/BCTCIn.xlsx" }, "vi");
      s.must(!!res.bytes && !res.path, "the export returned bytes without writing a file");
      const info = await hostCan("pdfInfo")(res.bytes!);
      const t = pageText(s, info, 1);
      s.check(t.includes("(1.234.567)"), "page 1 shows (1.234.567)");
      s.check(!t.includes("-1.234.567") && !t.includes("-1234567"), "no minus-sign form");
    });

    await h.step("x-pdf-text-8", "Vietnamese text extracts", "The PDF's extracted text contains \"Tiền và tương đương tiền\".", async (s) => {
      const info = bctc ?? (await hostCan("pdfInfo")(await fileBytes(p.abs("desk/BCTCIn.pdf"))));
      const t = info.text.join(" ");
      s.check(t.includes("Tiền và tương đương tiền") || squash(t).includes("Tiềnvàtươngđươngtiền"), `the text contains "Tiền và tương đương tiền" (${info.text[0]?.slice(0, 80)})`);
    });
  },
};

export default scenario;
