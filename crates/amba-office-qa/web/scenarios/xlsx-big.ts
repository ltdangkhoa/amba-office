/**
 * A bloated workbook in the canvas grid. Fixture `bloated-xlsx` (synthetic, made by
 * `qa_fixture`): sheet "Big sheet" with 628 rows of data in A–BH, styled empty cells out to XFB
 * (about 2M `<c>`), 56,613 named styles, 7 frozen columns and 2 frozen rows, saved at 70 %.
 *
 * Budget: each resize write lands (the grid shows the written version) within 1,000 ms in the
 * debug app; the Rust test measures the write itself (~260 ms debug).
 */
import { byTestId as anyTestId, click, frames, drag, sleep, testId as anyTestIdWait, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { colEdgeX, grid, gridKey, headerY, nextVersion, version, viewerRoot, zoomInPlace, zoomOf, zoomPicker, zoomPlace } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const byTestId = (id: string) => anyTestId(id, viewerRoot());
const testId = (id: string, timeout = 10_000) => anyTestIdWait(id, viewerRoot(), timeout);
const FILE = "desk/Bloated.xlsx";
const PART = "xl/worksheets/sheet2.xml";
const AZ = 51;
const RESIZE_BUDGET_MS = 1_000;

const mountedGrids = () => ((window as unknown as { __ambaCanvasGrids?: unknown[] }).__ambaCanvasGrids ?? []).length;

function chooseZoom(pct: number) {
  const sel = zoomPicker();
  if (!sel) throw new Error("no zoom picker");
  // As a user picks: only a value the picker offers (70 % is the sheet's own zoom).
  if (![...sel.options].some((o) => o.value === String(pct))) throw new Error(`the zoom picker does not offer ${pct}%`);
  sel.value = String(pct);
  sel.dispatchEvent(new Event("change", { bubbles: true }));
}

/** Scrolls the grid so column `col` is in view; true when the main pane shows it. */
async function revealCol(col: number): Promise<boolean> {
  const g = grid();
  const geo = g.geometry.value!;
  const to = geo.reveal(3, col, g.view.value);
  g.scrollTo?.(to.scrollLeft, to.scrollTop);
  await frames(3);
  const main = geo.regions(g.view.value).find((r) => r.key === "main");
  return !!main && main.c0 <= col && col <= main.c1;
}

const notice = () => byTestId("canvas-notice")?.textContent?.trim() ?? "";
const busyShown = () => !!byTestId("canvas-readonly") || /writing this file|đang ghi file/i.test(notice());

/** Widths of `<col min=max=…>` for 1-based columns in the sheet XML. */
function colWidth(xml: string, col1: number): number | null {
  const m = new RegExp(`<col min="${col1}" max="${col1}" width="([0-9.]+)"`).exec(xml);
  return m ? Number(m[1]) : null;
}

/** Opens Dọn file, sets the own-format box, confirms, and follows the progress to the end. */
async function runTidy(s: StepContext, own: boolean) {
  await host().startTidy();
  await testId("canvas-tidy-dialog");
  s.note(["canvas-tidy-same", "canvas-tidy-own-note", "canvas-tidy-styles"].map((id) => byTestId(id)?.textContent?.trim() ?? "").join(" | "));
  const box = byTestId("canvas-tidy-own") as HTMLInputElement | null;
  s.must(!!box, "the own-format checkbox is shown");
  if (box!.checked !== own) click(box!);
  await frames(2);
  s.check(box!.checked === own, `own-format cells ${own ? "ticked" : "unticked"}`);
  const v = version();
  const t0 = performance.now();
  click(await testId("canvas-tidy-confirm"));
  const progress = await testId("canvas-tidy-progress", 5_000);
  s.check(!!progress, "the progress is shown while it runs");
  s.check(!!byTestId("canvas-readonly"), "the grid is read-only while it runs");
  const phases = new Set<string>();
  let shot = false;
  await waitFor(async () => {
    const ph = byTestId("canvas-tidy-progress")?.getAttribute("data-phase");
    if (ph) phases.add(ph);
    if (!shot && ph === "verifying") {
      shot = true;
      await s.shot("progress");
    }
    return version() !== v ? true : null;
  }, "the cleaned file", 180_000);
  s.note(`cleaned in ${Math.round(performance.now() - t0)} ms; phases seen: ${[...phases].join(" → ")}`);
  s.check(phases.size >= 2, `the phases advanced (${[...phases].join(", ")})`);
  await waitFor(() => !byTestId("canvas-tidy-progress"), "the progress to close", 5_000);
}

/** ⌘Z, then the file must be the fixture byte for byte. */
async function undoTo(s: StepContext) {
  const v = version();
  await gridKey("z", { meta: true });
  await nextVersion(v, "the undo", 20_000);
  await sleep(200);
  s.check(sameBytes(ORIGINAL!, await fileBytes(ABS!)), "⌘Z: byte-identical to the original");
}

let ORIGINAL: Uint8Array | null = null;
let ABS: string | null = null;

const scenario: Scenario = {
  ref: "xlsx-big",
  title: "Bloated workbook: zoom, wide frozen pane, fast resizes, Dọn file",
  async run(h: Harness) {
    const p = await projectWith(h, "Big QA", [["bloated-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const original = await fileBytes(abs);
    ORIGINAL = original;
    ABS = abs;

    const opened = await h.step("xbig-1", "Opens at the saved 70 % zoom", "Open desk/Bloated.xlsx from the tree: the grid shows sheet \"Big sheet\" at 70 % ([data-testid=canvas-zoom] = 70) and its extent ends at the data (column BH), not at XFB.", async (s) => {
      const before = mountedGrids();
      await openFromTree(FILE);
      await waitFor(() => mountedGrids() > before, "a grid for the file", 30_000);
      await waitFor(() => version(), "the sheet layout", 60_000);
      await sleep(300);
      const g = grid();
      s.check(Math.abs(zoomOf(g) - 0.7) < 1e-9, `the grid zoom is ${zoomOf(g)}`);
      const picker = zoomPicker();
      s.check(picker?.value === "70" && zoomInPlace(picker), `the zoom picker in the ${zoomPlace()} shows ${picker?.value ?? "nothing"}%`);
      const geo = g.geometry.value!;
      s.check(geo.lastCol === 59, `the content ends at column ${geo.lastCol + 1} (BH = 60)`);
      s.check(geo.cols.count < 200, `the scroll range has ${geo.cols.count} columns, not 16,382`);
      await s.shot();
    });
    if (!opened) {
      for (const id of ["xbig-2", "xbig-3", "xbig-4", "xbig-5", "xbig-6", "xbig-7"]) h.skip(id, "", "", "skipped: xbig-1 failed");
      return;
    }

    await h.step("xbig-2", "Horizontal scroll reaches AZ with the frozen pane", "At 70 % and at 100 %, scrolling right shows column AZ; when the 7 frozen columns are wider than 60 % of the view, they scroll with the cells and [data-testid=canvas-frozen-wide] is shown.", async (s) => {
      for (const pct of [70, 100]) {
        chooseZoom(pct);
        await frames(4);
        const g = grid();
        const geo = g.geometry.value!;
        const fileFrozen = geo.frozenCols + geo.looseCols;
        const wide = geo.cols.offset(7) > 0.6 * (g.view.value.width - geo.headerW);
        s.check(fileFrozen === 7, `${pct}%: the file freezes ${fileFrozen} columns`);
        s.check(!!g.frozenLoose?.value === wide, `${pct}%: freeze ${wide ? "loose" : "kept"} (${Math.round(geo.cols.offset(7))} of ${Math.round(g.view.value.width)} px)`);
        s.check(!!byTestId("canvas-frozen-wide") === wide, `${pct}%: the wide-freeze note is ${wide ? "shown" : "hidden"}`);
        s.check(await revealCol(AZ), `${pct}%: column AZ is in view after scrolling right`);
        await s.shot(`zoom ${pct}`);
        g.scrollTo?.(0, 0);
        await frames(2);
      }
      chooseZoom(70);
      await frames(4);
    });

    const resized = await h.step("xbig-3", "Two quick resizes land, no busy notice", `Drag column H's right edge 40 px left, then at once column I's 30 px left: no busy notice, both widths are in ${PART}, each write lands within ${RESIZE_BUDGET_MS} ms.`, async (s) => {
      const g = grid();
      g.scrollTo?.(0, 0);
      await frames(3);
      const v0 = version();
      const y = headerY();
      const t0 = performance.now();
      const hx = colEdgeX(7);
      await drag(g.el, hx, y, hx - 40, y, 3);
      // Narrower, so I's edge stays on screen in a small window.
      const ix = colEdgeX(8);
      s.check(ix < g.el.getBoundingClientRect().right - 4, "column I's edge is on screen");
      await drag(g.el, ix, y, ix - 30, y, 3);
      let sawBusy = busyShown();
      const times: number[] = [];
      let last = v0;
      const deadline = performance.now() + 10_000;
      while (times.length < 2 && performance.now() < deadline) {
        sawBusy ||= busyShown();
        const v = version();
        if (v && v !== last) {
          times.push(performance.now());
          last = v;
        }
        await sleep(15);
      }
      s.check(!sawBusy, "no busy / read-only notice while the two resizes were written");
      s.check(times.length >= 1, `${times.length} write(s) landed`);
      const spans = times.map((t, i) => Math.round(t - (i === 0 ? t0 : times[i - 1])));
      s.note(`writes landed after ${spans.join(" ms, ")} ms`);
      s.check(spans.every((ms) => ms < RESIZE_BUDGET_MS), `each write within ${RESIZE_BUDGET_MS} ms (${spans.join(", ")})`);
      const xml = await waitFor(async () => {
        const x = await zipPart(abs, PART);
        return x && colWidth(x, 8) !== null && colWidth(x, 9) !== null ? x : null;
      }, "both widths in the sheet XML", 10_000);
      const h8 = colWidth(xml, 8)!;
      const i9 = colWidth(xml, 9)!;
      s.check(h8 < 18.5 && i9 < 18.5 && h8 !== i9, `H = ${h8}, I = ${i9} characters (default 18.54)`);
      await s.shot();
    });

    await h.step("xbig-4", "The written file passes the verifier", "qa_office_check on desk/Bloated.xlsx after the resizes: no problem (parts well-formed, entries readable, reader checks).", async (s) => {
      const v = await officeVerify(abs);
      s.check(v.problems.length === 0, v.problems.length ? `problems: ${v.problems.join("; ")}` : "no problem");
      if (v.notes.length) s.note(v.notes.slice(0, 5).join("; "));
    });

    await h.step("xbig-5", "⌘Z restores the original bytes", "⌘Z until the grid's undo stack is empty: desk/Bloated.xlsx is byte-identical to the fixture.", async (s) => {
      if (!resized) s.must(false, "xbig-3 failed");
      for (let i = 0; i < 2; i++) {
        const v = version();
        await gridKey("z", { meta: true });
        await nextVersion(v, `undo ${i + 1}`, 10_000).catch(() => null);
        await sleep(200);
        if (sameBytes(original, await fileBytes(abs))) break;
      }
      s.check(sameBytes(original, await fileBytes(abs)), "byte-identical to the original");
    });

    await h.step("xbig-6", "Dọn file with own-format cells, then ⌘Z", "[data-testid=canvas-tidy] is offered; the dialog lists both kinds of cells and the unused styles; tick [data-testid=canvas-tidy-own] and confirm: [data-testid=canvas-tidy-progress] shows its phases while it runs; the sheet's <dimension> is A1:BH628, no cell past BH, the named styles are gone, the verifier passes; ⌘Z: byte-identical to the fixture.", async (s) => {
      await runTidy(s, true);
      const xml = (await zipPart(abs, PART)) ?? "";
      s.check(xml.includes('<dimension ref="A1:BH628"/>'), "dimension A1:BH628");
      s.check(!/r="(XFB|BI)\d+"/.test(xml), "no cell left past column BH");
      const styles = (await zipPart(abs, "xl/styles.xml")) ?? "";
      const named = /<cellStyles count="(\d+)"/.exec(styles)?.[1];
      s.check(Number(named) < 10, `${named} named styles left`);
      const check = await officeVerify(abs);
      s.check(check.problems.length === 0, check.problems.length ? `problems: ${check.problems.join("; ")}` : "verifier: no problem");
      s.check(!(await host().tidyOffered(800)), "no longer offered");
      await s.shot();
      await undoTo(s);
    });

    await h.step("xbig-7", "Dọn file without own-format cells keeps them", "Open Dọn file again, untick [data-testid=canvas-tidy-own], confirm: cells formatted like their row are gone, the cells with a format of their own (e.g. XFB2) remain, the verifier passes; ⌘Z: byte-identical to the fixture.", async (s) => {
      await runTidy(s, false);
      const xml = (await zipPart(abs, PART)) ?? "";
      s.check(!xml.includes('<c r="XFB1" '), "XFB1 (formatted like its row) is removed");
      s.check(xml.includes('<c r="XFB2" s="998"/>'), "XFB2 (a format of its own) remains");
      const check = await officeVerify(abs);
      s.check(check.problems.length === 0, check.problems.length ? `problems: ${check.problems.join("; ")}` : "verifier: no problem");
      await s.shot();
      await undoTo(s);
    });
  },
};

export default scenario;
