/**
 * Built-in cell styles added to the workbook on first use. Run against the real app:
 * the format bar's style picker on the canvas grid writes the cells; styles.xml is read back
 * from disk (`qa_zip_part`) and the cells through the host's readout.
 *
 * Fixtures: `bctc-xlsx` (rust_xlsxwriter, no named styles but Normal) and `own-good-xlsx`
 * (sheet `Data`, defines its own "Good" with fill 99CCFF on xfId 1).
 */
import { testId, waitFor } from "../dom";
import { count, fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { clickCell, engineFormat, pickControl, settle, version, type SheetFile } from "../grid";
import type { Harness } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const OWN_GOOD_FILL = "99CCFF";

/** The `<cellStyle>` entries of styles.xml, by name. */
async function cellStyles(abs: string): Promise<Map<string, string[]>> {
  const xml = (await zipPart(abs, "xl/styles.xml")) ?? "";
  const out = new Map<string, string[]>();
  for (const e of xml.match(/<cellStyle\b[^>]*\/?>/g) ?? []) {
    const name = /name="([^"]*)"/.exec(e)?.[1] ?? "";
    out.set(name, [...(out.get(name) ?? []), e]);
  }
  return out;
}

async function openSheet(rel: string) {
  await openFromTree(rel);
  await testId("canvas-sheet-viewer", document, 20_000);
  await testId("office-format-bar", document, 20_000);
  await waitFor(() => version(), "the sheet layout", 20_000);
}

async function applyStyle(row: number, col: number, name: string) {
  await clickCell(row, col);
  const prev = version();
  await pickControl("cellStyle", name);
  await settle(prev, `cell style ${name}`);
}

const scenario: Scenario = {
  ref: "x-cell-styles",
  title: "Built-in cell styles added on first use",
  async run(h: Harness) {
    const p = await projectWith(h, "Styles QA", [
      ["bctc-xlsx", "desk/Styles.xlsx"],
      ["own-good-xlsx", "desk/OwnGood.xlsx"],
    ]);
    const styles: SheetFile = { projectId: p.project.id, path: "desk/Styles.xlsx", sheet: "CĐKT" };
    const own: SheetFile = { projectId: p.project.id, path: "desk/OwnGood.xlsx", sheet: "Data" };

    await h.step("x-style-5", "Bad/Neutral/Total/Heading 1/Title builtinIds 27/28/25/16/15", "Applying Bad, Neutral, Total, Heading 1 and Title on a workbook without them adds each as a named style with builtinId 27, 28, 25, 16 and 15.", async (s) => {
      await openSheet(styles.path);
      const want: Array<[string, number]> = [["Bad", 27], ["Neutral", 28], ["Total", 25], ["Heading 1", 16], ["Title", 15]];
      const before = await cellStyles(p.abs(styles.path));
      s.must(want.every(([n]) => !before.has(n)), `the workbook defines none of them (has ${[...before.keys()].join(", ")})`);
      for (const [i, [name]] of want.entries()) await applyStyle(i + 1, 1, name);
      const after = await cellStyles(p.abs(styles.path));
      for (const [i, [name, id]] of want.entries()) {
        const e = after.get(name) ?? [];
        s.check(e.length === 1 && e[0].includes(`builtinId="${id}"`), `${name}: one cellStyle with builtinId ${id} (${e.join(" ") || "none"})`);
        const f = await engineFormat(styles, i + 1, 1);
        s.check(f.cellStyle === name, `B${i + 2} reads as ${name} (${f.cellStyle})`);
      }
      const v = await officeVerify(p.abs(styles.path));
      s.check(!v.problems.length, `the file passes the Office verifier${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
      await s.shot();
    });

    await h.step("x-style-6", "The workbook's own Good is reused", "On a workbook that defines its own Good, applying Good links to it: no second Good, the cell takes the workbook's look.", async (s) => {
      await openSheet(own.path);
      const before = (await cellStyles(p.abs(own.path))).get("Good") ?? [];
      s.must(before.length === 1, "the fixture defines Good once");
      await applyStyle(1, 1, "Good");
      const xml = (await zipPart(p.abs(own.path), "xl/styles.xml")) ?? "";
      const after = (await cellStyles(p.abs(own.path))).get("Good") ?? [];
      s.check(after.length === 1 && count(xml, /builtinId="26"/) === 1, `still one Good (${after.join(" ")})`);
      s.check(after[0] === before[0], "the Good entry is unchanged (same xfId)");
      const f = await engineFormat(own, 1, 1);
      s.check(f.cellStyle === "Good", `B2 reads as Good (${f.cellStyle})`);
      s.check(f.fill === OWN_GOOD_FILL, `B2 has the workbook's own Good fill ${OWN_GOOD_FILL} (${f.fill}), not the built-in one`);
      await s.shot();
    });

    await h.step("x-style-8", "Unknown names are refused, the file is unchanged", "A cell style name that is neither in the workbook nor built in is refused and the file is not written.", async (s) => {
      const abs = p.abs(styles.path);
      const before = await fileBytes(abs);
      const base = version();
      s.must(!!base, "the grid has a file version");
      for (const name of ["Không có kiểu này", "Heading 9"]) {
        let error = "";
        try {
          await host().formatCells(styles, [{ firstRow: 1, firstCol: 2, lastRow: 1, lastCol: 2 }], { kind: "cellStyle", name }, base!);
        } catch (e) {
          error = typeof e === "object" && e && "message" in e ? String((e as { message: unknown }).message) : String(e);
        }
        s.check(!!error, `"${name}" is refused${error ? `: ${error}` : " (it was applied)"}`);
      }
      s.check(sameBytes(before, await fileBytes(abs)), "the file's bytes are unchanged");
      await s.shot();
    });
  },
};

export default scenario;
