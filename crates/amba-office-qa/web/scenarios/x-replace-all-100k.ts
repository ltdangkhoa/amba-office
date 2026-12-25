/**
 * One replace-all of 100,000 cells, against the real app on the synthetic `replace-100k-xlsx`
 * (sheet "Bảng", A1:A100000 all read QA). The host's cap `MAX_REPLACE_CELLS` is 1,000,000 (a
 * safety bound), so every match is written as one edit and one ⌘Z restores the bytes.
 *
 * The step uses the find bar (Ctrl+H, the find and replace boxes, "Replace all") and ⌘Z in the
 * grid; the file on disk is read back after each write.
 */
import { byTestId, click, press, sleep, testId, typeInto, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { clickCell, displayed, grid, gridKey, nextVersion, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness } from "../harness";
import type { Scenario } from "../scenario";

const FILE = "desk/Replace100k.xlsx";
const SHEET = "Bảng";
const N = 100_000;

const root = () => viewerRoot() as HTMLElement;
const part = (id: string) => byTestId(id, root());
const field = (id: string) => part(id) as HTMLInputElement | null;
const status = () => part("canvas-replace-status")?.textContent?.trim() ?? "";
/** 100000 as the status may print it (plain, or grouped by the language). */
const countShown = (t: string) => /100[.,\s  ]?000/.test(t);

const scenario: Scenario = {
  ref: "x-replace-all-100k",
  title: "Replace all of 100,000 cells is one undo step",
  async run(h: Harness) {
    const p = await projectWith(h, "Replace 100k QA", [["replace-100k-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };
    const original = await fileBytes(abs);

    await h.step("x-replace-all-100k-1", "Replace all of 100,000 cells is one undo step", "Find QA, replace with OK, Replace all: the status says 100,000 cells replaced and no cap; A100000 reads OK; one ⌘Z restores the bytes.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 60_000);
      await waitFor(() => version(), "the sheet layout", 60_000);
      await clickCell(0, 0);
      press("h", { ctrl: true }, grid().el);
      typeInto(await waitFor(() => field("canvas-find"), "the find box", 5000), "QA");
      typeInto(await waitFor(() => field("canvas-replace-input"), "the replace box", 5000), "OK");
      await waitFor(() => /\d/.test(part("canvas-replace-total")?.textContent ?? "") || null, "the match count", 60_000);
      await sleep(150);
      const prev = version();
      const t0 = performance.now();
      click(part("canvas-replace-all")!);
      await nextVersion(prev, "the replace of 100,000 cells", 300_000);
      const done = await waitFor(() => (countShown(status()) ? status() : null), "the replace status", 60_000);
      const secs = (performance.now() - t0) / 1000;
      s.note(`Replace all of ${N} cells took ${secs.toFixed(1)} s (click to the new version)`);
      s.check(countShown(done), `the status names 100,000 cells: "${done}"`);
      s.check(!/(at most|tối đa)/i.test(done), `the status names no cap: "${done}"`);
      await s.shot("replaced");
      const first = (await displayed(f, 0, 0, 1, 1)).get("A1")?.text ?? "";
      const last = (await displayed(f, N - 1, 0, 1, 1)).get(`A${N}`)?.text ?? "";
      s.check(first === "OK" && last === "OK", `A1 reads "${first}", A${N} reads "${last}"`);
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, `the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
      press("Escape", {}, field("canvas-find") ?? grid().el);
      const before = version();
      await gridKey("z", { meta: true });
      await nextVersion(before, "⌘Z", 120_000);
      await sleep(300);
      s.check(sameBytes(await fileBytes(abs), original), "one ⌘Z restores the original bytes");
      const back = (await displayed(f, N - 1, 0, 1, 1)).get(`A${N}`)?.text ?? "";
      s.check(back === "QA", `A${N} reads "${back}" again`);
    });
  },
};

export default scenario;
