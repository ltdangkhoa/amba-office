/**
 * Formulas without cached values in the canvas grid. Fixture `uncached-xlsx`
 * (synthetic, made by `qa_fixture`): sheet `Đối chiếu` reconciles invoices against VAT
 * returns with `SUMPRODUCT((MID(range,4,7)=$A2)*range)`, `INDEX/MATCH` on quoted sheets and
 * `B2-C2`, all written the way openpyxl writes them (`<f>…</f><v/>`, `fullCalcOnLoad="1"`),
 * plus one `GEOMEAN` the engine does not compute. The fixture builder writes the reference values
 * it computed from the data to `<work>/qa-ref/uncached-xlsx.json`.
 */
import { byTestId as anyTestId, click, sleep, testId as testIdWait, waitFor } from "../dom";
import { fileBytes, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { clickCell, grid, version, viewerRoot } from "../grid";
import type { Harness } from "../harness";
import { host, hostCan } from "../host";
import type { Scenario } from "../scenario";

const byTestId = (id: string) => anyTestId(id, viewerRoot());
const FILE = "desk/Uncached.xlsx";
const PDF = "desk/Uncached.pdf";
const SHEET1 = "xl/worksheets/sheet1.xml";

interface Reference {
  sheet: string;
  /** A1 → value, B2:G5. */
  cells: Record<string, number>;
  /** A1 of the GEOMEAN cell. */
  unsupported: string;
}

/** 0-based (row, col) of an A1 address with a one-letter column. */
const rc = (a1: string): [number, number] => [Number(a1.slice(1)) - 1, a1.charCodeAt(0) - 65];

const cellAt = (a1: string) => {
  const [r, c] = rc(a1);
  return grid().cellAt?.(r, c)?.cell ?? null;
};

/** The readout's text and its [?] tip (the tip's screen-reader text). */
function readout(): { failed: string | null; label: string; tip: string } | null {
  const el = byTestId("canvas-amba-computed");
  if (!el) return null;
  return { failed: el.getAttribute("data-failed"), label: byTestId("canvas-amba-label")?.textContent?.trim() ?? "", tip: byTestId("canvas-amba-help")?.getAttribute("data-help") ?? "" };
}

const scenario: Scenario = {
  ref: "xlsx-uncached",
  title: "Formulas without cached values: the app computes them for display",
  async run(h: Harness) {
    const p = await projectWith(h, "Uncached QA", [["uncached-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const original = await fileBytes(abs);
    const reference = JSON.parse(new TextDecoder().decode(await fileBytes(`${h.config.workDir}/qa-ref/uncached-xlsx.json`))) as Reference;
    const addresses = Object.keys(reference.cells);

    const opened = await h.step("unc-1", "The grid shows the numbers", `Open ${FILE} from the tree: on ${reference.sheet}, B2:G5 show the numbers the fixture builder computed from the invoices and returns (the file stores no value for them).`, async (s) => {
      await openFromTree(FILE);
      await waitFor(() => version(), "the sheet layout", 30_000);
      await waitFor(() => cellAt("B2"), "the first tile", 20_000);
      const wrong: string[] = [];
      for (const a of addresses) {
        const c = cellAt(a);
        const v = c?.value.kind === "number" ? c.value.value : null;
        if (v === null || Math.abs(v - reference.cells[a]) > 1e-6) wrong.push(`${a}=${c ? JSON.stringify(c.value) : "none"} (want ${reference.cells[a]})`);
      }
      s.check(wrong.length === 0, `${addresses.length} cells equal the reference${wrong.length ? `: ${wrong.join(", ")}` : ""}`);
      s.check(addresses.every((a) => cellAt(a)?.amba?.note === null), "every one is marked as computed by the app");
      s.note(`B2 shows "${cellAt("B2")?.text}", D3 shows "${cellAt("D3")?.text}"`);
      await s.shot();
    });
    if (!opened) {
      for (const id of ["unc-2", "unc-3", "unc-4", "unc-5", "unc-6"]) h.skip(id, "", "", "skipped: unc-1 failed");
      return;
    }

    await h.step("unc-2", "The readout says the app computed it", "Click B2: [data-testid=canvas-amba-computed] reads the app's text for a value the file has no saved result for, with a [?] tip; click A2 (a stored text): the readout is gone.", async (s) => {
      await clickCell(1, 1);
      const r = await waitFor(() => readout(), "the readout", 5_000);
      s.check(r.failed === "0", "marked as computed, not as failed");
      s.check(r.label.length > 10 && host().texts("canvas_amba_computed").includes(r.label), `label: "${r.label}"`);
      s.check(r.tip.length > 20, `[?] tip: "${r.tip.slice(0, 120)}"`);
      await s.shot("B2");
      await clickCell(1, 0);
      await sleep(150);
      s.check(!readout(), "no readout on a stored value");
    });

    await h.step("unc-3", "An unsupported function shows the marker", `${reference.unsupported} (GEOMEAN) shows #AMBA?, never a blank; selected, the readout is marked as failed and its [?] tip names GEOMEAN.`, async (s) => {
      const c = cellAt(reference.unsupported);
      s.check(c?.value.kind === "error" && c.value.value === "#AMBA?", `${reference.unsupported} = ${JSON.stringify(c?.value)}`);
      s.check(c?.text === "#AMBA?", `shown as "${c?.text}"`);
      s.check(!!c?.amba?.note && /GEOMEAN/.test(c.amba.note), `note: ${c?.amba?.note}`);
      const [r, col] = rc(reference.unsupported);
      await clickCell(r, col);
      const out = await waitFor(() => readout(), "the readout", 5_000);
      s.check(out.failed === "1", "marked as failed");
      s.check(/GEOMEAN/.test(out.tip), `the tip names the function: "${out.tip.slice(0, 160)}"`);
      await s.shot();
    });

    await h.step("unc-4", "Find sees the computed values", "Find (the command of the grid's find box) for B2's number on the sheet: it matches B2 and C2.", async (s) => {
      const q = String(reference.cells.B2);
      const found = await host().find({ projectId: p.project.id, path: FILE, sheet: reference.sheet }, q, "en");
      s.note(`find ${q}: ${JSON.stringify(found.cells)}`);
      s.check(JSON.stringify(found.cells.slice(0, 4)) === JSON.stringify([1, 1, 1, 2]), "B2 and C2 match");
    });

    await h.step("unc-5", "The PDF shows the same numbers", `Export the sheet with the grid's PDF button: ${PDF} contains every non-zero reference number and #AMBA?.`, async (s) => {
      await host().startPdfExport();
      await testIdWait("sheet-pdf-dialog", document, 10_000);
      const exportBtn = (await testIdWait("sheet-pdf-export", document, 10_000)) as HTMLButtonElement;
      await waitFor(() => !exportBtn.disabled, "the preview's page total", 20_000);
      await host().willSave(PDF);
      click(exportBtn);
      await waitFor(() => {
        const err = anyTestId("sheet-pdf-error")?.textContent?.trim();
        if (err) throw new Error(`export refused: ${err}`);
        return !anyTestId("sheet-pdf-dialog");
      }, "the export", 30_000);
      const info = await hostCan("pdfInfo")(await fileBytes(p.abs(PDF)));
      const text = info.text.join(" ").replace(/[.,\s]/g, "");
      const missing = addresses.filter((a) => reference.cells[a] !== 0 && !text.includes(String(Math.abs(reference.cells[a]))));
      s.check(missing.length === 0, `${addresses.length} numbers in the PDF${missing.length ? `; missing ${missing.join(", ")}` : ""}`);
      s.check(text.includes("#AMBA?"), "the marker is printed too");
      s.note(`PDF: ${info.pages} page(s); ${info.text[0]?.slice(0, 160)}`);
    });

    await h.step("unc-6", "The .xlsx is unchanged", `${FILE} is byte-identical to the fixture; its formulas still have no cached value (<v/>).`, async (s) => {
      s.check(sameBytes(original, await fileBytes(abs)), "byte-identical");
      const xml = (await zipPart(abs, SHEET1)) ?? "";
      s.check((xml.match(/<v\/>/g) ?? []).length === 25, `${(xml.match(/<v\/>/g) ?? []).length} empty cached values remain`);
    });
  },
};

export default scenario;
