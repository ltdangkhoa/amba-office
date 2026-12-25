/**
 * Fast find on a large sheet: a 200,000 × 8 workbook (`big-xlsx-10`, synthetic, ~10 MB,
 * generated into the scratch work folder at run time, nothing committed). The grid's find bar
 * searches through the host a page at a time (the office crate's fast find); pages
 * add up to the whole answer; a capped query reads "20000+"; a search cancelled through
 * the host stops at once and the next one runs; formula text (`SUM(C150001:`,
 * only in H150001's formula) is still found.
 *
 * The grid's find searches the workbook the grid shows (no second copy of the file); the
 * bar shows the first page at once and reads "N+" while the rest loads (lf-7). Find & Replace
 * over the whole workbook counts on the same fast path, and its count is what replace-all
 * changes (lf-8).
 *
 * Times (first page, repeat, cancel latency) are noted on each run (debug app) for the report.
 */
import { invoke } from "@tauri-apps/api/core";
import { byTestId, press, testId, typeInto, waitFor } from "../dom";
import { closeFile, openFromTree, projectWith } from "../files";
import { clickCell, grid, viewerRoot } from "../grid";
import type { Harness } from "../harness";
import { host, type QaFindPage, type QaFound } from "../host";
import type { Scenario } from "../scenario";

const FILE = "big/Find-200k.xlsx";
const COLD = "big/Find-200k-cold.xlsx";
const SHEET = "Số liệu";
/** 0-based last row: a header and 200,000 data rows. */
const LAST = 200_000;
/** A customer code: every 2,000th row holds it (B), 100 matches. */
const CODE = "KH-00007";
/** Formula text only: H150001 is `=SUM(C150001:G150001)`. */
const FORMULA = "SUM(C150001:";
/** A cancel stops a cold search within this (debug app; the crate checks its token every few ms). */
const CANCEL_BUDGET_MS = 1_500;
/** Every data row's code starts with it: 200,000 matches, past the bar's cap. */
const COMMON = "KH-0";
/** The bar's first page (FIND_FIRST_PAGE in useSheetFind.ts). */
const FIRST_PAGE = 1000;

const root = () => viewerRoot() as HTMLElement;
const part = (id: string) => byTestId(id, root());
const count = () => part("canvas-find-count")?.textContent?.trim() ?? "";
/** The total of the count ("–/1000+" → "1000+"). */
const total = () => count().split("/").pop() ?? "";
const complete = () => grid().layoutComplete?.() ?? true;
const lastRow = () => grid().geometry.value?.lastRow ?? -1;

const scenario: Scenario = {
  ref: "x-large-find",
  title: "Large sheet find: paged host find, cap, cancel, formula text",
  async run(h: Harness) {
    const p = await projectWith(h, "Large Find QA", [["big-xlsx-10", FILE]]);
    const on = (path: string) => ({ projectId: p.project.id, path, sheet: SHEET });
    const ask = (file: string, query: string, page?: QaFindPage) => host().find(on(file), query, "en", page);

    const opened = await h.step("lf-1", "Mở trang 200.000 hàng", `Mở ${FILE}: lưới đọc xong cả trang (${LAST + 1} hàng).`, async (s) => {
      await openFromTree(FILE);
      await waitFor(() => (complete() && lastRow() === LAST ? true : null), "the whole layout", 180_000);
      s.check(lastRow() === LAST, `${lastRow() + 1} rows`);
    });
    if (!opened) {
      for (const id of ["lf-2", "lf-3", "lf-4", "lf-5", "lf-7", "lf-6", "lf-8"]) h.skip(id, "", "", "skipped: lf-1 failed");
      return;
    }

    await h.step("lf-2", "Tìm theo trang trên máy chủ", `Tìm "${CODE}" theo trang 30 ô: các trang nối lại bằng đúng kết quả cả trang (100 ô, cột B, theo thứ tự hàng); hỏi lại cùng câu thì trả ngay.`, async (s) => {
      const t0 = performance.now();
      const whole = await ask(FILE, CODE);
      const firstMs = performance.now() - t0;
      const t1 = performance.now();
      await ask(FILE, CODE);
      const repeatMs = performance.now() - t1;
      const paged: number[] = [];
      let from: [number, number] | null = null;
      let pages = 0;
      for (;;) {
        const r: QaFound = await ask(FILE, CODE, { from: from ?? [0, 0], limit: 30, searchId: "qa-lf-2" });
        pages++;
        s.check(r.cells.length <= 60, `page ${pages}: ${r.cells.length / 2} cells (≤ 30)`);
        paged.push(...r.cells);
        if (!r.next) break;
        from = r.next;
      }
      s.note(`whole-sheet find ${Math.round(firstMs)} ms, same question again ${Math.round(repeatMs)} ms, ${pages} pages`);
      s.check(whole.cells.length === 200 && !whole.truncated, `${whole.cells.length / 2} matches, not truncated`);
      s.check(whole.cells.every((v, i) => i % 2 === 0 || v === 1), "all in column B");
      s.check(pages === 4 && JSON.stringify(paged) === JSON.stringify(whole.cells), `4 pages add up to the whole answer (${pages} pages)`);
    });

    await h.step("lf-3", "Thanh tìm: kết quả, Enter, Tiếp", `Ctrl+F, gõ "${CODE}": đếm 100; Enter tới ô B đầu tiên khớp, nút Tiếp tới ô khớp sau đó. Gõ "KH-0": đếm "20000+" (giới hạn).`, async (s) => {
      await clickCell(0, 0);
      press("f", { ctrl: true }, grid().el);
      const box = (await testId("canvas-find", root(), 5000)) as HTMLInputElement;
      const t = performance.now();
      typeInto(box, CODE);
      await waitFor(() => /100\b/.test(count()) || null, "the match count", 60_000);
      s.note(`count shown ${Math.round(performance.now() - t)} ms after typing`);
      press("Enter", {}, box);
      const first = await waitFor(() => (grid().active.value.col === 1 && grid().active.value.row > 0 ? { ...grid().active.value } : null), "the first match", 10_000);
      s.check(/^1\/100$/.test(count()), `the count reads ${count()} at row ${first.row + 1}`);
      part("canvas-find-next")?.click();
      const second = await waitFor(() => (grid().active.value.row > first.row ? { ...grid().active.value } : null), "the next match", 10_000);
      s.check(second.col === 1 && /^2\/100$/.test(count()), `next → B${second.row + 1} (${count()})`);
      const t2 = performance.now();
      typeInto(box, "KH-0");
      await waitFor(() => /20000\+/.test(count()) || null, "the capped count", 120_000);
      s.note(`capped count shown ${Math.round(performance.now() - t2)} ms after typing`);
      s.check(/20000\+/.test(count()), `the count reads ${count()}`);
      await s.shot("capped");
    });

    await h.step("lf-4", "Huỷ một lần tìm đang chạy", `Trên bản sao chưa mở (${COLD}): bắt đầu tìm theo trang rồi huỷ nó: lệnh trả "cancelled" trong vòng ${CANCEL_BUDGET_MS} ms; trang sau của lần tìm đó cũng bị từ chối; một lần tìm mới vẫn trả kết quả.`, async (s) => {
      await invoke("qa_fixture", { kind: "big-xlsx-10", path: p.abs(COLD) });
      const running = ask(COLD, CODE, { limit: 50, searchId: "qa-lf-4" }).then(
        () => "answered",
        (e) => String(e),
      );
      await new Promise((r) => setTimeout(r, 30));
      const t = performance.now();
      await host().cancelFind("qa-lf-4", false);
      const outcome = await running;
      const ms = performance.now() - t;
      s.note(`cold search after cancel: ${outcome} in ${Math.round(ms)} ms`);
      s.check(outcome === "cancelled" || outcome === "answered", `the search ended (${outcome})`);
      s.check(ms < CANCEL_BUDGET_MS, `ended ${Math.round(ms)} ms after the cancel (budget ${CANCEL_BUDGET_MS})`);
      const later = await ask(COLD, CODE, { limit: 50, searchId: "qa-lf-4" }).then(
        () => "answered",
        (e) => String(e),
      );
      s.check(later === "cancelled", `a later page of the cancelled search is refused (${later})`);
      const fresh = await ask(COLD, CODE, { limit: 50, searchId: "qa-lf-4b" });
      s.check(fresh.cells.length === 100 && !!fresh.next, `a new search answers its first page (${fresh.cells.length / 2} cells, next ${fresh.next?.join(",")})`);
    });

    await h.step("lf-5", "Tìm theo công thức", `Gõ "${FORMULA}" vào ô tìm: đúng 1 kết quả, Enter tới H150001 (chỉ công thức của ô đó chứa chuỗi này).`, async (s) => {
      const box = (await testId("canvas-find", root(), 5000)) as HTMLInputElement;
      typeInto(box, FORMULA);
      await waitFor(() => /^(–|1)\/1$/.test(count()) || null, "one match", 60_000);
      press("Enter", {}, box);
      await waitFor(() => (grid().active.value.row === 150_000 && grid().active.value.col === 7 ? true : null), "H150001", 10_000);
      s.check(true, `Enter → H150001 (${count()})`);
      const r = await ask(FILE, "=sum(c2:");
      s.check(JSON.stringify(r.cells) === "[1,7]", `host find "=sum(c2:" → ${r.cells.join(",")} (H2 only)`);
      await s.shot("formula");
    });

    await h.step("lf-7", "Trang đầu hiện ngay, đếm N+", `Gõ "zz" rồi "${COMMON}" (khớp mọi hàng): đếm hiện "${FIRST_PAGE}+" (trang đầu) trước khi các trang sau về, rồi tăng dần tới "20000+"; Enter (ô đang chọn H150001) tải tiếp các trang và tới B150002.`, async (s) => {
      const box = (await testId("canvas-find", root(), 5000)) as HTMLInputElement;
      typeInto(box, "zz-none");
      await waitFor(() => (!/\d/.test(count()) ? true : null), "no match", 60_000);
      const seen: string[] = [];
      const el = part("canvas-findbar") ?? root();
      const note = () => {
        const c = total();
        if (/\d/.test(c) && seen[seen.length - 1] !== c) seen.push(c);
      };
      const obs = new MutationObserver(note);
      obs.observe(el, { subtree: true, childList: true, characterData: true });
      const t = performance.now();
      let firstMs = 0;
      try {
        typeInto(box, COMMON);
        await waitFor(() => (/^\d+\+$/.test(total()) ? true : null), "the first page", 60_000);
        firstMs = performance.now() - t;
        note();
        await waitFor(() => (total() === "20000+" ? true : null), "the capped count", 120_000);
      } finally {
        obs.disconnect();
      }
      const allMs = performance.now() - t;
      s.note(`first page shown ${Math.round(firstMs)} ms after typing, "20000+" after ${Math.round(allMs)} ms; counts seen: ${seen.join(" → ")}`);
      s.check(seen[0] === `${FIRST_PAGE}+`, `the first count shown is the first page: "${seen[0]}"`);
      s.check(seen.every((c) => c.endsWith("+")), `"N+" until the cap (${seen.length} counts)`);
      s.check(seen[seen.length - 1] === "20000+", `the count ends at "${seen[seen.length - 1]}"`);
      // The active cell is H150001 (lf-5): Enter goes to the next match after it, B150002,
      // past the 20,000 loaded hits; the pages up to it are fetched on the way.
      press("Enter", {}, box);
      const at = await waitFor(() => (grid().active.value.row > 150_000 && grid().active.value.col === 1 ? { ...grid().active.value } : null), "the match after H150001", 60_000);
      const [n, of] = count().split("/");
      s.check(at.row === 150_001 && Number(n) === 150_001 && of.endsWith("+"), `Enter past the loaded hits → B${at.row + 1} (${count()})`);
    });

    await h.step("lf-6", "Đóng thanh tìm rồi tìm lại", `Esc đóng thanh tìm (máy chủ bỏ bản tìm của file); Ctrl+F, gõ "${CODE}" lại: đếm 100.`, async (s) => {
      const box = (await testId("canvas-find", root(), 5000)) as HTMLInputElement;
      press("Escape", {}, box);
      await waitFor(() => !part("canvas-findbar") || null, "the find bar to close", 3000);
      s.check(!part("canvas-findbar"), "Esc closes the find bar");
      press("f", { ctrl: true }, grid().el);
      const again = (await testId("canvas-find", root(), 5000)) as HTMLInputElement;
      typeInto(again, CODE);
      await waitFor(() => /100\b/.test(count()) || null, "the match count again", 60_000);
      s.check(/100\b/.test(count()), `the count reads ${count()}`);
      press("Escape", {}, again);
      await closeFile(FILE);
    });

    await h.step("lf-8", "Tìm & thay cả sổ: số đếm bằng số ô được thay", `Trên ${COLD}: tìm để thay "${CODE}" phạm vi cả sổ đếm 100 ô (cột B); thay tất cả bằng "KH-X0007": số ô thay + bỏ qua đúng bằng số đếm; tìm lại đếm 0.`, async (s) => {
      const opts = { matchCase: false, entireCell: false, lookIn: "formulas", within: "workbook" } as const;
      const findAll = (query: string) => host().replaceFind(on(COLD), query, opts, "en");
      const t = performance.now();
      const m = await findAll(CODE);
      const findMs = performance.now() - t;
      s.check(m.total === 100 && m.cells.length === 200 && !m.truncated, `${m.total} matches, ${m.cells.length / 2} listed`);
      s.check(m.cells.every((v, i) => i % 2 === 0 || v === 1), "all in column B");
      const base = await host().layout(on(COLD)).then((l) => l.fileVersion);
      const t2 = performance.now();
      const r = await host().replaceAll(on(COLD), CODE, "KH-X0007", opts, base, "en");
      const replaceMs = performance.now() - t2;
      s.note(`whole-workbook count ${Math.round(findMs)} ms, replace-all of ${r.replaced} cells ${Math.round(replaceMs)} ms`);
      s.check(r.replaced + r.skipped === m.total && !r.capped, `replaced ${r.replaced} + skipped ${r.skipped} = the count ${m.total}`);
      const after = await findAll(CODE);
      s.check(after.total === 0, `a new count finds ${after.total}`);
    });
  },
};

export default scenario;
