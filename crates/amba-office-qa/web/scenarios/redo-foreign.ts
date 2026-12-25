/**
 * Something undone in a document, then somebody else writes the file, then ⌘⇧Z. A deleted row and
 * "accept all" go by number or by "all": made again they would take what the other one wrote, so they
 * are refused, the reason is shown and the step stays. A text is typed again only where its paragraph is
 * certain: not in an empty cell (their new row has one too, right there), but in a paragraph with a text
 * of its own (`table-docx`, `review-docx`).
 *
 * After every step the file is read from the disk.
 */
import { click, sleep, testId, waitFor } from "../dom";
import { closeAll, fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { pickControl } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host, type QaDocument } from "../host";
import type { Scenario } from "../scenario";
import { bodyParas, clickText, documentXml, fileShows, layoutVersion, noNotice, notice, paraIndex, paraText, typeText, wordIdle, wordKey, wordReady, wordView } from "../word";
import type { OtherWriter } from "./w-keep-text";

const ROW_FILE = "desk/Lam lai hang.docx";
const REVIEW_FILE = "desk/Lam lai duyet.docx";
const CELL_FILE = "desk/Lam lai o trong.docx";
const TEXT_FILE = "desk/Lam lai chu.docx";
const REVIEW_KIND = "review-docx";
const FIRST = "Đoạn đầu";
const OWN = "Đoạn để ngắt trang ở đây.";
const THEIRS = "Dòng của người khác.";
const IDS = ["101", "102", "103", "104"];
/** Longer than the pause after which typed text is saved. */
const PAUSE_MS = 1500;
const W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const STEPS: Array<[id: string, short: string]> = [
  ["rf-1", "A deleted row, then their row above it"],
  ["rf-2", "Accept all, then a tracked change of theirs"],
  ["rf-3", "Typed in an empty cell, then their row above it"],
  ["rf-4", "Typed in a text of its own, then their change elsewhere"],
];

/** The other writer, who can also put a row in a table and write a whole file. */
export interface ForeignWriter extends OtherWriter {
  /** Puts an empty row above row `at` of the body's table number `table`. */
  insertRow(f: QaDocument, table: number, at: number, base: string): Promise<unknown>;
  /** Writes the fixture `kind` over the file `abs`. */
  overwrite(abs: string, kind: string): Promise<unknown>;
}

const nfc = (s: string) => s.normalize("NFC");

/** The text of each cell of the first table, row by row. */
function tableRows(xml: string): string[] {
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  return Array.from(doc.getElementsByTagNameNS(W, "tr")).map((tr) =>
    Array.from(tr.getElementsByTagNameNS(W, "tc"))
      .map((tc) => nfc(Array.from(tc.getElementsByTagNameNS(W, "t")).map((t) => t.textContent ?? "").join("")) || "∅")
      .join(" "),
  );
}

export const wordRedoForeign = (other: ForeignWriter): Scenario => ({
  ref: "redo-foreign",
  title: "Redo in a document that somebody else wrote since",
  async run(h: Harness) {
    h.stepDeadlineMs = 90_000;
    const p = await projectWith(h, "Word redo foreign QA", [["table-docx", ROW_FILE, ["rf-1"]], [REVIEW_KIND, REVIEW_FILE, ["rf-2"]], ["table-docx", CELL_FILE, ["rf-3"]], ["table-docx", TEXT_FILE, ["rf-4"]]]);
    const doc = (path: string): QaDocument => ({ projectId: p.project.id, path });
    const redoSteps = () => wordView().editor.redoStack.value.length;
    const rows = async (abs: string) => tableRows(await documentXml(abs));

    /** The one open document: every open one keeps a view of its own. */
    async function open(path: string) {
      await closeAll();
      await openFromTree(path);
      await wordReady();
      await waitFor(() => wordView().layout.value && !wordView().layout.value!.partial, "the whole document laid out", 20_000);
    }
    /** Runs `change` on the shown version; resolves once the page shows what it wrote. */
    async function theirs(change: (base: string) => Promise<unknown>) {
      await wordIdle();
      const base = layoutVersion();
      await change(base);
      await waitFor(() => layoutVersion() !== base, "the other writer's version on the page", 20_000);
      await wordIdle();
    }
    /** ⌘Z, and the file is `was` again. */
    async function undone(s: StepContext, abs: string, was: Uint8Array) {
      await wordIdle();
      await wordKey("z", { meta: true });
      await waitFor(async () => sameBytes(await fileBytes(abs), was), "the bytes from before the step", 10_000).catch(() => null);
      s.must(sameBytes(await fileBytes(abs), was), "⌘Z gives the bytes from before the step");
      await wordIdle();
    }
    /** ⌘⇧Z twice: each time the reason is shown, the step is still there and the file keeps its bytes. */
    async function refused(s: StepContext, abs: string) {
      const before = await fileBytes(abs);
      const steps = redoSteps();
      s.must(steps === 1, `one step to make again (${steps})`);
      for (const time of ["first", "second"]) {
        await noNotice();
        await wordKey("z", { meta: true, shift: true });
        const said = await waitFor(notice, "a notice about the redo", 5000);
        s.check(host().texts("word_step_foreign").some((t) => said.includes(t)), `the ${time} ⌘⇧Z says why: "${said}"`);
        await sleep(PAUSE_MS);
        s.check(redoSteps() === steps, `the step is still there after the ${time} ⌘⇧Z (${redoSteps()})`);
        s.check(sameBytes(await fileBytes(abs), before), `the ${time} ⌘⇧Z writes nothing`);
      }
    }
    async function verify(s: StepContext, abs: string) {
      const v = await officeVerify(abs);
      s.check(!v.problems.length, `the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }

    await h.step(...STEPS[0], "The second row is deleted and that is undone. Somebody else puts a row in its place. ⌘⇧Z is refused and says why: their row and all three others are in the file.", async (s) => {
      const abs = p.abs(ROW_FILE);
      const original = await fileBytes(abs);
      await open(ROW_FILE);
      await clickText(paraIndex("R2C1"), 1);
      await pickControl("table", "rowDelete");
      await waitFor(async () => (await rows(abs)).join("|") === "R1C1 R1C2 R1C3|R3C1 R3C2 R3C3", "the row gone from the file", 10_000);
      await undone(s, abs, original);
      await theirs((base) => other.insertRow(doc(ROW_FILE), 0, 1, base));
      const with4 = "R1C1 R1C2 R1C3|∅ ∅ ∅|R2C1 R2C2 R2C3|R3C1 R3C2 R3C3";
      s.must((await rows(abs)).join("|") === with4, `their row is in the file: ${(await rows(abs)).join(" | ")}`);
      await refused(s, abs);
      const now = await rows(abs);
      s.check(now.join("|") === with4, `the table in the file: ${now.join(" | ")}`);
      await verify(s, abs);
      await s.shot("row");
    });

    await h.step(...STEPS[1], "One change is accepted, then all of them, and \"all\" is undone. Somebody else writes the document with the first change still open. ⌘⇧Z is refused: all four tracked changes are in the file.", async (s) => {
      const abs = p.abs(REVIEW_FILE);
      const open4 = async () => {
        const xml = await documentXml(abs);
        return IDS.filter((id) => xml.includes(`w:id="${id}"`)).join(" ");
      };
      await open(REVIEW_FILE);
      if (!document.querySelector('[data-testid="word-review-pane"]')) click(await testId("word-review-toggle"));
      await testId("word-review-pane", document, 5000);
      const item = await waitFor(() => Array.from(document.querySelectorAll<HTMLElement>('[data-testid="word-review-item"]')).find((e) => nfc(e.textContent ?? "").includes(nfc("chèn của An"))) ?? null, "An's insertion in the pane", 8000);
      click(await waitFor(() => item.querySelector<HTMLElement>('[data-testid="word-review-item-accept"]'), "its Accept button", 3000));
      await waitFor(async () => (await open4()) === "102 103 104", "the first change accepted in the file", 10_000);
      await wordIdle();
      const before = await fileBytes(abs);
      click(await testId("word-review-accept-all"));
      await waitFor(async () => (await open4()) === "", "no tracked change left in the file", 10_000);
      await undone(s, abs, before);
      await theirs(() => other.overwrite(abs, REVIEW_KIND));
      s.must((await open4()) === IDS.join(" "), `the changes in their file: ${await open4()}`);
      await refused(s, abs);
      s.check((await open4()) === IDS.join(" "), `the tracked changes in the file: ${await open4()}`);
      await verify(s, abs);
      await s.shot("review");
    });

    await h.step(...STEPS[2], "A cell is emptied, a 5 is typed in it, and the 5 is undone. Somebody else puts an empty row in above it. ⌘⇧Z is refused: no cell has the 5, theirs least of all.", async (s) => {
      const abs = p.abs(CELL_FILE);
      await open(CELL_FILE);
      const cell = paraIndex("R2C1");
      await clickText(cell, 4);
      for (let i = 0; i < 4; i++) await wordKey("Backspace");
      await waitFor(async () => (await rows(abs))[1] === "∅ R2C2 R2C3", "the cell emptied in the file", 10_000);
      await wordIdle();
      const empty = await fileBytes(abs);
      // Away and back: the 5 is a step of its own.
      await clickText(paraIndex(FIRST), 2);
      await clickText(cell, 0);
      await typeText("5");
      await waitFor(async () => (await rows(abs))[1] === "5 R2C2 R2C3", "the 5 in its cell in the file", 10_000);
      await undone(s, abs, empty);
      await theirs((base) => other.insertRow(doc(CELL_FILE), 0, 1, base));
      s.must(paraText(cell) === "", "an empty cell of their row has the number the cell had");
      await refused(s, abs);
      const now = await rows(abs);
      s.check(now.join("|") === "R1C1 R1C2 R1C3|∅ ∅ ∅|∅ R2C2 R2C3|R3C1 R3C2 R3C3", `the table in the file: ${now.join(" | ")}`);
      await verify(s, abs);
      await s.shot("cell");
    });

    await h.step(...STEPS[3], "A letter is typed in a paragraph below the table and undone. Somebody else changes the first paragraph. ⌘⇧Z types the letter again, in its own paragraph, and their text stays.", async (s) => {
      const abs = p.abs(TEXT_FILE);
      const original = await fileBytes(abs);
      await open(TEXT_FILE);
      await clickText(paraIndex(OWN), 4);
      await typeText("X");
      const mine = nfc("ĐoạnX để ngắt trang ở đây.");
      await fileShows(abs, (paras) => paras.some((x) => x.text === mine), "the letter in the file");
      await undone(s, abs, original);
      const i = paraIndex(FIRST);
      await theirs((base) => other.setText(doc(TEXT_FILE), i, paraText(i), THEIRS, base));
      const want = bodyParas(await documentXml(abs)).map((x) => (x.text === nfc(OWN) ? mine : x.text));
      s.must(want.includes(nfc(THEIRS)) && want.includes(mine), `the file before ⌘⇧Z has both paragraphs: ${want.join(" | ")}`);
      await wordKey("z", { meta: true, shift: true });
      await fileShows(abs, (paras) => paras.some((x) => x.text === mine), "the letter in the file again").catch(() => null);
      await wordIdle();
      const now = bodyParas(await documentXml(abs)).map((x) => x.text);
      s.check(now.join("|") === want.join("|"), `the file: ${now.join(" | ")}`);
      s.check(redoSteps() === 0, "nothing is left to make again");
      await verify(s, abs);
      await s.shot("text");
    });
  },
});
