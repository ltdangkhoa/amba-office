/**
 * Excel parity 1, point 2: list validation as Excel does it, against the real app on the
 * synthetic `parity-list-xlsx` (sheet Sheet1, the list Đỏ, Xanh, Vàng: B2 `stop` with "Ignore
 * blank" off, its own title "Màu không hợp lệ" and text, B2 holds Đỏ; C2 `warning`; D2
 * `information`).
 *
 * The user drives the grid with keys and answers Excel's error alerts in the app's dialog
 * (stop: OK = Retry; warning: Continue? Yes / No / Cancel; information: OK / Cancel). Every written value
 * is read back from the file on disk.
 *
 * Excel parity 3 (steps 6–8): on `parity-list-long-xlsx` (sheet Input, list rules over
 * `=Codes!$A$1:$A$10500`, longer than the 10,000 values the dropdown offers: B2 `stop` "Not a
 * code", C2 `warning`, D2 `information`) a typed value is checked against the whole source.
 * Step 9 types on while such a check is on its way: neither text may be lost.
 */
import { press, sleep, testId, waitFor } from "../dom";
import { answerDialog, shownDialog, waitDialog } from "../dialog";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { clickCell, displayed, grid, gridKey, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const texts = (key: string) => host().texts(key);
const FILE = "desk/ParityList.xlsx";
const LONG = "desk/ListLong.xlsx";
const LONG_STEPS = ["x-parity-list-6", "x-parity-list-7", "x-parity-list-8", "x-parity-list-9"];
const STOP_TEXT = "Chỉ chọn Đỏ, Xanh hoặc Vàng";
const STOP_TITLE = "Màu không hợp lệ";
const WARN_TEXT = "Nên chọn Đỏ, Xanh hoặc Vàng";
const INFO_TEXT = "Giá trị này không có trong danh sách";

const root = () => viewerRoot() as HTMLElement;
const list = () => root().querySelector<HTMLElement>('[data-testid="canvas-validation-list"]');
const editorEl = () => document.querySelector<HTMLTextAreaElement>('[data-testid="canvas-cell-editor"]');

async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

/** Types `text` into the selected cell's editor (opened by its first key) and presses Enter there. */
async function typeEnter(text: string): Promise<HTMLTextAreaElement> {
  press(text[0], {}, grid().el);
  const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
  ed.value = text;
  ed.dispatchEvent(new Event("input", { bubbles: true }));
  await sleep(50);
  press("Enter", {}, ed);
  return ed;
}

/** Opens the active cell's list with Alt+↓. */
async function openList() {
  press("ArrowDown", { alt: true }, grid().el);
  await waitFor(() => list(), "the list after Alt+↓", 5000);
}

const scenario: Scenario = {
  ref: "x-parity-list",
  title: "List validation: Tab pick, blank refusal, Excel's error alerts (Excel parity)",
  async run(h: Harness) {
    const p = await projectWith(h, "Parity list QA", [
      ["parity-list-xlsx", FILE],
      ["parity-list-long-xlsx", LONG],
    ]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: "Sheet1" };
    const text = async (a1: string, row: number, col: number) => (await displayed(f, row, col, 1, 1)).get(a1)?.text ?? "";

    const opened = await h.step("x-parity-list-1", "Tab picks and moves right", "Select B2, Alt+↓, ↓, Tab: B2 reads Xanh and C2 is selected. Shift+Tab from an open list on C2 picks and selects B2.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      s.must((await text("B2", 1, 1)) === "Đỏ", "B2 starts as Đỏ");
      await clickCell(1, 1);
      await openList();
      await gridKey("ArrowDown");
      s.check(list()?.querySelector(".active")?.textContent?.trim() === "Xanh", "↓ highlights Xanh");
      let prev = version();
      await gridKey("Tab");
      await settle(prev, "the Tab pick on B2");
      s.check(!list(), "the list is closed");
      s.check((await text("B2", 1, 1)) === "Xanh", `B2 reads "${await text("B2", 1, 1)}" in the file`);
      let a = grid().active.value;
      s.check(a.row === 1 && a.col === 2, `C2 is selected (row ${a.row}, col ${a.col})`);
      await s.shot("tab");
      await openList();
      prev = version();
      await gridKey("Tab", { shift: true });
      await settle(prev, "the Shift+Tab pick on C2");
      s.check((await text("C2", 1, 2)) === "Đỏ", `C2 reads "${await text("C2", 1, 2)}" (the highlighted first item)`);
      a = grid().active.value;
      s.check(a.row === 1 && a.col === 1, `B2 is selected (row ${a.row}, col ${a.col})`);
      await verified(s, abs, "after the picks");
    });
    if (!opened) {
      for (const id of ["x-parity-list-2", "x-parity-list-3", "x-parity-list-4", "x-parity-list-5"]) h.skip(id, id, "", "skipped: step x-parity-list-1 failed");
      await longList(h, p);
      return;
    }

    await h.step("x-parity-list-2", "Ignore blank off refuses an empty commit", "B2 holds Xanh. F2, delete the text, Enter: the stop alert shows the rule's title and message; OK leaves the editor open; Esc cancels and B2 still reads Xanh. Delete on B2 clears it without an alert.", async (s) => {
      await clickCell(1, 1);
      const before = await fileBytes(abs);
      await gridKey("F2");
      const ed = (await testId("canvas-cell-editor", document, 5000)) as HTMLTextAreaElement;
      ed.value = "";
      ed.dispatchEvent(new Event("input", { bubbles: true }));
      await sleep(50);
      press("Enter", {}, ed);
      const alert = await waitDialog("the stop alert", 5000);
      s.check(alert.kind === "alert", `an alert with one button (${alert.kind})`);
      s.check(alert.text.includes(STOP_TITLE) && alert.text.includes(STOP_TEXT), `it shows the rule's title and text: "${alert.text.trim()}"`);
      await s.shot("stop");
      await answerDialog("confirm");
      s.check(!!editorEl(), "OK (Retry) leaves the editor open");
      s.check(sameBytes(await fileBytes(abs), before), "nothing was written");
      press("Escape", {}, editorEl() ?? ed);
      await waitFor(() => !editorEl(), "the editor to close on Esc", 4000);
      s.check((await text("B2", 1, 1)) === "Xanh", `B2 still reads "${await text("B2", 1, 1)}"`);
      const prev = version();
      await gridKey("Delete");
      await settle(prev, "the Delete of B2");
      s.check(!shownDialog(), "Delete shows no alert");
      s.check((await text("B2", 1, 1)) === "", `B2 is empty in the file ("${await text("B2", 1, 1)}")`);
      await verified(s, abs, "after the Delete");
    });

    await h.step("x-parity-list-3", "Warning asks Continue? Yes / No / Cancel", "Type Tím in C2 + Enter: the dialog shows the rule's text and asks Continue? with Yes / No / Cancel. Cancel drops the text, and so does Esc: C2 keeps its value. Typed again, No keeps the editor on Tím; Enter again and Yes writes Tím.", async (s) => {
      await clickCell(1, 2);
      const before = await fileBytes(abs);
      await typeEnter("Tím");
      const ask = await waitDialog("the warning's question", 5000);
      const cont = texts("canvas_validation_continue");
      s.check(ask.kind === "confirm" && ask.text.includes(WARN_TEXT) && cont.some((c) => ask.text.includes(c)), `the dialog asks: "${ask.text.trim()}"`);
      s.check(texts("canvas_validation_yes").includes(ask.confirmLabel) && texts("canvas_validation_no").includes(ask.noLabel ?? "") && texts("btn_cancel").includes(ask.cancelLabel ?? ""), `its buttons read ${ask.confirmLabel} / ${ask.noLabel} / ${ask.cancelLabel}`);
      s.check(texts("canvas_validation_title").some((t) => ask.text.includes(t)), "a rule without a title gets the default title");
      await s.shot("warning");
      const kept = await text("C2", 1, 2);
      await answerDialog("cancel");
      await waitFor(() => !editorEl(), "Cancel to close the editor", 4000);
      s.check(sameBytes(await fileBytes(abs), before), "Cancel wrote nothing");
      await clickCell(1, 2);
      await typeEnter("Tím");
      await waitDialog("the question before Esc", 5000);
      press("Escape");
      await waitFor(() => !shownDialog() && !editorEl(), "Esc to close the dialog and the editor", 4000);
      await sleep(400);
      s.check(sameBytes(await fileBytes(abs), before) && (await text("C2", 1, 2)) === kept, `Esc wrote nothing: C2 keeps "${kept}"`);
      await clickCell(1, 2);
      const ed = await typeEnter("Tím");
      await waitDialog("the question before No", 5000);
      await answerDialog("no");
      s.check(editorEl()?.value === "Tím", `No keeps the editor open on "${editorEl()?.value}"`);
      s.check(sameBytes(await fileBytes(abs), before), "nothing was written");
      const prev = version();
      press("Enter", {}, editorEl() ?? ed);
      await waitDialog("the question again", 5000);
      await answerDialog("confirm");
      await settle(prev, "the warning's Yes");
      s.check((await text("C2", 1, 2)) === "Tím", `C2 reads "${await text("C2", 1, 2)}" in the file`);
      await verified(s, abs, "after Yes");
    });

    await h.step("x-parity-list-4", "Information OK / Cancel", "Type Tím in D2 + Enter: the dialog shows the rule's text with OK / Cancel; OK writes it. On another try (Cam), Cancel closes the editor and D2 keeps Tím.", async (s) => {
      await clickCell(1, 3);
      let prev = version();
      await typeEnter("Tím");
      const info = await waitDialog("the information dialog", 5000);
      s.check(info.kind === "confirm" && info.text.includes(INFO_TEXT), `the dialog shows: "${info.text.trim()}"`);
      s.check(texts("confirm_dialog_ok").includes(info.confirmLabel) && texts("btn_cancel").includes(info.cancelLabel ?? ""), `its buttons read ${info.confirmLabel} / ${info.cancelLabel}`);
      await s.shot("information");
      await answerDialog("confirm");
      await settle(prev, "the information OK");
      s.check((await text("D2", 1, 3)) === "Tím", `D2 reads "${await text("D2", 1, 3)}" in the file`);
      await clickCell(1, 3);
      const before = await fileBytes(abs);
      prev = version();
      await typeEnter("Cam");
      await waitDialog("the information dialog again", 5000);
      await answerDialog("cancel");
      await waitFor(() => !editorEl(), "Cancel to close the editor", 4000);
      await sleep(400);
      s.check(!editorEl(), "Cancel closes the editor");
      s.check(version() === prev && sameBytes(await fileBytes(abs), before), "nothing was written");
      s.check((await text("D2", 1, 3)) === "Tím", `D2 keeps "${await text("D2", 1, 3)}"`);
    });

    await h.step("x-parity-list-5", "Case-insensitive match", "Type xanh in B2 + Enter: written without a dialog.", async (s) => {
      await clickCell(1, 1);
      const prev = version();
      let asked = false;
      const watch = new MutationObserver(() => (asked ||= !!shownDialog()));
      watch.observe(document.body, { childList: true, subtree: true });
      await typeEnter("xanh");
      await settle(prev, "the value xanh");
      watch.disconnect();
      s.check(!asked && !shownDialog(), "no dialog was shown");
      const b2 = await text("B2", 1, 1);
      s.check(b2.toLowerCase() === "xanh", `B2 reads "${b2}" in the file`);
      await verified(s, abs, "at the end");
    });

    await longList(h, p);
  },
};

/** Watches for any dialog while `act` runs; true when one showed. */
async function dialogDuring(act: () => Promise<void>): Promise<boolean> {
  let asked = false;
  const watch = new MutationObserver(() => (asked ||= !!shownDialog()));
  watch.observe(document.body, { childList: true, subtree: true });
  try {
    await act();
  } finally {
    watch.disconnect();
  }
  return asked || !!shownDialog();
}

/** Letters as the keyboard sends them to the field `el`: none is waited for. */
function typeLetters(el: HTMLTextAreaElement, text: string) {
  for (const key of text) {
    if (!el.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }))) continue;
    if (!el.dispatchEvent(new InputEvent("beforeinput", { data: key, inputType: "insertText", bubbles: true, cancelable: true }))) continue;
    el.setRangeText(key, el.selectionStart, el.selectionEnd, "end");
    el.dispatchEvent(new InputEvent("input", { data: key, inputType: "insertText", bubbles: true }));
  }
}

/**
 * Holds back the answers to the command that ends with `name` until `release` (the app's calls go through the
 * page's `fetch`). Only while a step runs: `stop` puts `fetch` back and releases what is held.
 */
function holdAnswers(name: string) {
  const own = window.fetch;
  const held: Array<() => void> = [];
  const took: number[] = [];
  const release = () => held.splice(0).forEach((go) => go());
  window.fetch = async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = typeof input === "string" ? input : input instanceof URL ? input.href : input.url;
    const sent = performance.now();
    const answer = await own.call(window, input, init);
    if (decodeURIComponent(url).endsWith(name)) {
      took.push(Math.round(performance.now() - sent));
      await new Promise<void>((go) => held.push(go));
    }
    return answer;
  };
  return {
    held: () => held.length,
    /** How long each held answer took to come, in ms. */
    took: () => took,
    release,
    stop() {
      window.fetch = own;
      release();
    },
  };
}

/** Steps 6–9: a list rule over 10,500 values (the dropdown offers 10,000) checks the whole source. */
async function longList(h: Harness, p: Awaited<ReturnType<typeof projectWith>>) {
  const abs = p.abs(LONG);
  const f: SheetFile = { projectId: p.project.id, path: LONG, sheet: "Input" };
  const text = async (a1: string, row: number, col: number) => (await displayed(f, row, col, 1, 1)).get(a1)?.text ?? "";

  const opened = await h.step(LONG_STEPS[0], "A value past the 10,000th item is accepted", "On Input, select B2, type sku-10400 and Enter: B2 reads sku-10400 with no alert. Alt+↓ shows the list starting at SKU-0001.", async (s) => {
    const shown = version();
    await openFromTree(LONG);
    await testId("canvas-sheet-viewer", document, 20_000);
    await waitFor(() => (version() && version() !== shown ? version() : null), "the ListLong layout", 20_000);
    await clickCell(1, 1);
    const prev = version();
    const asked = await dialogDuring(async () => {
      await typeEnter("sku-10400");
      await settle(prev, "the value sku-10400");
    });
    s.check(!asked, "no alert was shown");
    const b2 = await text("B2", 1, 1);
    s.check(b2 === "sku-10400", `B2 reads "${b2}" in the file`);
    await clickCell(1, 1);
    const asking = performance.now();
    await openList();
    s.note(`the list of 10,000 values opened in ${Math.round(performance.now() - asking)} ms`);
    const first = list()?.querySelector('[data-testid="canvas-validation-item"]')?.textContent?.trim();
    s.check(first === "SKU-0001", `the list starts at "${first}"`);
    await s.shot("long-list");
    press("Escape", {}, grid().el);
    await waitFor(() => !list(), "the list to close", 4000);
    await verified(s, abs, "after sku-10400");
  });
  if (!opened) {
    for (const id of LONG_STEPS.slice(1)) h.skip(id, id, "", `skipped: step ${LONG_STEPS[0]} failed`);
    return;
  }

  await h.step(LONG_STEPS[1], "A value missing from a long list is refused", "Type SKU-99999 in B2 and Enter: the stop alert shows Not a code; Retry keeps the editor on SKU-99999; Esc cancels and B2 keeps its value.", async (s) => {
    await clickCell(1, 1);
    const before = await fileBytes(abs);
    const ed = await typeEnter("SKU-99999");
    const alert = await waitDialog("the stop alert", 8000);
    s.check(alert.kind === "alert" && alert.text.includes("Not a code"), `the stop alert shows: "${alert.text.trim()}" (${alert.kind})`);
    await s.shot("long-stop");
    await answerDialog("confirm");
    s.check(editorEl()?.value === "SKU-99999", `Retry keeps the editor on "${editorEl()?.value}"`);
    press("Escape", {}, editorEl() ?? ed);
    await waitFor(() => !editorEl(), "the editor to close on Esc", 4000);
    s.check(sameBytes(await fileBytes(abs), before), "nothing was written");
    const b2 = await text("B2", 1, 1);
    s.check(b2 === "sku-10400", `B2 keeps "${b2}"`);
  });

  await h.step(LONG_STEPS[2], "Warning and information over a long list", "Type SKU-99999 in C2 + Enter: the Continue? dialog shows; Yes writes it. Type SKU-10499 in D2 + Enter: written with no dialog.", async (s) => {
    await clickCell(1, 2);
    let prev = version();
    await typeEnter("SKU-99999");
    const ask = await waitDialog("the warning's question", 8000);
    s.check(ask.kind === "confirm" && texts("canvas_validation_continue").some((c) => ask.text.includes(c)), `the dialog asks: "${ask.text.trim()}"`);
    await answerDialog("confirm");
    await settle(prev, "the warning's Yes");
    const c2 = await text("C2", 1, 2);
    s.check(c2 === "SKU-99999", `C2 reads "${c2}" in the file`);
    await clickCell(1, 3);
    prev = version();
    const asked = await dialogDuring(async () => {
      await typeEnter("SKU-10499");
      await settle(prev, "the value SKU-10499");
    });
    s.check(!asked, "no dialog was shown for SKU-10499");
    const d2 = await text("D2", 1, 3);
    s.check(d2 === "SKU-10499", `D2 reads "${d2}" in the file`);
    await verified(s, abs, "at the end of the long list");
  });

  await h.step(LONG_STEPS[3], "Typing on while a value is being checked", "The answer to the check is held back. Type sku-10300 in B2 + Enter and at once ghi chú: once the check ends, B2 and B3 hold both texts in the file. Then SKU-99999 in B2 + Enter and at once còn đây + Enter: B3 is written, and SKU-99999 is back in the editor of B2, unwritten.", async (s) => {
    const checks = holdAnswers("_validation_list_accepts");
    try {
      await clickCell(1, 1);
      let prev = version();
      let ed = await typeEnter("sku-10300");
      typeLetters(ed, "ghi chú");
      await waitFor(() => checks.held() === 1, "the check of sku-10300 to be held", 5000);
      s.must(version() === prev, "nothing is written while the check is held");
      s.check(editorEl()?.value === "ghi chú", `the letters typed meanwhile are in the open cell: "${editorEl()?.value}"`);
      const a = grid().active.value;
      s.check(a.row === 2 && a.col === 1, `B3 is being typed (row ${a.row}, col ${a.col})`);
      await s.shot("typing-on");
      checks.release();
      await settle(prev, "the value sku-10300");
      const b2 = await text("B2", 1, 1);
      s.check(b2 === "sku-10300", `B2 reads "${b2}" in the file`);
      s.must(editorEl()?.value === "ghi chú", `the text of B3 is still being typed: "${editorEl()?.value}"`);
      prev = version();
      press("Enter", {}, ed);
      await settle(prev, "the text ghi chú");
      const b3 = await text("B3", 2, 1);
      s.check(b3 === "ghi chú", `B3 reads "${b3}" in the file`);

      await clickCell(1, 1);
      prev = version();
      ed = await typeEnter("SKU-99999");
      typeLetters(ed, "còn đây");
      await waitFor(() => checks.held() === 1, "the check of SKU-99999 to be held", 5000);
      press("Enter", {}, ed);
      s.must(version() === prev, "nothing is written while the check is held");
      const asked = await dialogDuring(async () => {
        checks.release();
        await settle(prev, "the text còn đây");
      });
      s.check(!asked, "no alert interrupted the typing");
      const next = await text("B3", 2, 1);
      s.check(next === "còn đây", `B3 reads "${next}" in the file`);
      const kept = await text("B2", 1, 1);
      s.check(kept === "sku-10300", `B2 keeps "${kept}" in the file`);
      await waitFor(() => editorEl()?.value === "SKU-99999", "SKU-99999 to come back into its cell", 5000);
      const back = grid().active.value;
      s.check(back.row === 1 && back.col === 1, `it is back in B2 (row ${back.row}, col ${back.col})`);
      await s.shot("came-back");
      s.note(`the checks took ${checks.took().join(" and ")} ms (the second right after a save)`);
      press("Escape", {}, editorEl() ?? ed);
      await waitFor(() => !editorEl(), "the editor to close on Esc", 4000);
      await verified(s, abs, "after typing on");
    } finally {
      checks.stop();
    }
  });
}

export default scenario;
