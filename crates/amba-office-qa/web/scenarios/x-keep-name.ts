/**
 * A new sheet name whose save meets a file that somebody else changed (`sheets-xlsx`: Sheet1,
 * Sheet2, Sheet3). The second writer goes past the editor while the rename is on its way. The name
 * stays in its box; Enter sends it again as long as nobody else wrote. After somebody else's change
 * it belongs to no tab, for a tab of the same name may be another sheet: it goes only to the tab that
 * is double-clicked. A closed file offers it.
 *
 * After every step the names are read from `workbook.xml`: no sheet got a name nobody gave it.
 */
import type { SheetOp } from "amba-office-render";
import { byTestId, frames, press, sleep, testId, typeInto, waitFor } from "../dom";
import { closeFile, fileBytes, officeVerify, openFromTree, projectWith, sameBytes, zipPart } from "../files";
import { settle, version, viewerRoot } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host, type QaDocument } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/So giu ten.xlsx";
/** Longer than any write that is started by itself. */
const PAUSE_MS = 1500;
const STEPS: Array<[id: string, short: string]> = [
  ["xn-1", "The file is held for a moment"],
  ["xn-2", "Somebody else moves the sheet"],
  ["xn-3", "Somebody else renames the sheet"],
  ["xn-4", "Somebody else puts another sheet of that name in its place"],
  ["xn-5", "Somebody else deletes the sheet, and the file is closed"],
];

/** A writer other than the editor on screen. */
export interface OtherSheetWriter {
  /** Holds the editor's next sheet change until `write` has run. `sent`: it was asked for. */
  beforeNext(write: () => Promise<unknown>): { sent: () => boolean; off: () => void };
  /** Changes the sheets on the version `base`; rejects when nothing was written. */
  change(f: QaDocument, ops: SheetOp[], base: string): Promise<unknown>;
  /** What the app shows about text a closed file did not get; null when it shows nothing. */
  keptNotice(): HTMLElement | null;
}

export const sheetKeepName = (other: OtherSheetWriter): Scenario => ({
  ref: "x-keep-name",
  title: "A new sheet name stays when somebody else changed the file, and goes to no other sheet",
  async run(h: Harness) {
    const p = await projectWith(h, "Sheet keep name QA", [["sheets-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const file: QaDocument = { projectId: p.project.id, path: FILE };
    const root = () => viewerRoot() as HTMLElement;
    const tab = (name: string) => Array.from(root().querySelectorAll<HTMLElement>('[data-testid="sheet-tab"]')).find((t) => t.dataset.sheet?.normalize("NFC") === name) ?? null;
    const box = () => byTestId("sheet-rename-input", root()) as HTMLInputElement | null;
    const inTab = () => box()?.closest<HTMLElement>('[data-testid="sheet-tab"]')?.dataset.sheet?.normalize("NFC") ?? null;
    /** The sheets of the file in tab order, with their number in it. */
    const sheets = async () =>
      Array.from(((await zipPart(abs, "xl/workbook.xml")) ?? "").matchAll(/<sheet\b[^>]*>/g)).map((m) => ({
        name: (/\bname="([^"]*)"/.exec(m[0])?.[1] ?? "").normalize("NFC"),
        id: /\bsheetId="([^"]*)"/.exec(m[0])?.[1] ?? "",
      }));
    const names = async () => (await sheets()).map((x) => x.name).join(", ");

    async function openBox(sheet: string): Promise<HTMLInputElement> {
      const t = await waitFor(() => tab(sheet), `the tab ${sheet}`, 10_000);
      await waitFor(() => !byTestId("sheet-tabbar", root())?.classList.contains("read-only"), "the tab bar free to edit", 10_000);
      t.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true }));
      return waitFor(() => (inTab() === sheet ? box() : null), `the name box on ${sheet}`, 5000);
    }

    /** Types `mine` for `sheet` and presses Enter; `ops` are in the file before that is written. */
    async function renameDuring(sheet: string, mine: string, ops: SheetOp[]) {
      const base = version()!;
      const held = other.beforeNext(() => other.change(file, ops, base));
      try {
        const input = await openBox(sheet);
        typeInto(input, mine);
        await frames(2);
        press("Enter", {}, input);
        await waitFor(held.sent, "the rename", 5000);
        await settle(base, "the other writer's change");
        await waitFor(() => box() && inTab() === null, "the name beside the tabs", 10_000);
      } finally {
        held.off();
      }
    }

    /** The name is there to copy, on no tab, and Enter writes nothing. */
    async function belongsToNoTab(s: StepContext, mine: string) {
      const before = await fileBytes(abs);
      s.check(box()?.value === mine && !!box()?.readOnly, `the box holds "${box()?.value}", to copy`);
      press("Enter", {}, box()!);
      await sleep(PAUSE_MS);
      s.check(box()?.value === mine && inTab() === null, "Enter leaves it where it is");
      s.check(sameBytes(await fileBytes(abs), before), "nothing was written");
    }

    /** Double-clicks the tab `sheet`, which gets the waiting name, and saves it with Enter. */
    async function giveTo(s: StepContext, sheet: string, mine: string) {
      const input = await openBox(sheet);
      s.check(input.value === mine && !input.readOnly, `${sheet} has the name in its box`);
      const before = version();
      press("Enter", {}, input);
      await settle(before, `the name for ${sheet}`);
      await waitFor(() => !box(), "the box to go", 5000);
    }

    async function verify(s: StepContext) {
      const v = await officeVerify(abs);
      s.check(!v.problems.length, `the Office verifier passes${v.problems.length ? `: ${v.problems.join("; ")}` : ""}`);
    }
    const skipFrom = (n: number, failed: string) => STEPS.slice(n).forEach(([id, short]) => h.skip(id, short, "", `skipped: step ${failed} failed`));

    let ok = await h.step(...STEPS[0], "Sheet3 gets a new name while another writer holds the file: the name stays in its box on the tab, nothing is written. Once the file is free, Enter writes it.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await waitFor(version, "the sheet layout", 20_000);
      await sleep(300);
      const input = await openBox("Sheet3");
      typeInto(input, "Kho");
      await frames(2);
      const before = await fileBytes(abs);
      await host().hold(file, true);
      try {
        press("Enter", {}, input);
        await sleep(PAUSE_MS);
        s.check(box()?.value === "Kho" && inTab() === "Sheet3", `the box on ${inTab()} holds "${box()?.value}"`);
        s.check(sameBytes(await fileBytes(abs), before), "nothing is written while the file is held");
        await s.shot("keep-name-busy");
      } finally {
        await host().hold(file, false);
      }
      await waitFor(() => !byTestId("sheet-tabbar", root())?.classList.contains("read-only"), "the tab bar free to edit", 15_000);
      await sleep(PAUSE_MS);
      s.check(sameBytes(await fileBytes(abs), before), "the free file gets nothing by itself");
      const was = version();
      press("Enter", {}, box()!);
      await settle(was, "the name sent again");
      s.check((await names()) === "Sheet1, Sheet2, Kho", `the sheets: ${await names()}`);
      s.check(!box(), "the box is gone");
    });
    if (!ok) return skipFrom(1, "xn-1");

    ok = await h.step(...STEPS[1], "Kho gets a new name while somebody else moves it to the front: the name waits beside the tabs and Enter writes nothing. A double-click on Kho gives it the name.", async (s) => {
      await renameDuring("Kho", "Kho mới", [{ kind: "move", sheet: "Kho", to: 0 }]);
      await belongsToNoTab(s, "Kho mới");
      s.check((await names()) === "Kho, Sheet1, Sheet2", `the sheets as the other writer left them: ${await names()}`);
      await s.shot("keep-name-waiting");
      await giveTo(s, "Kho", "Kho mới");
      s.check((await names()) === "Kho mới, Sheet1, Sheet2", `the sheets: ${await names()}`);
      await verify(s);
    });
    if (!ok) return skipFrom(2, "xn-2");

    ok = await h.step(...STEPS[2], "The same while somebody else renames the sheet: their name stays until the tab is double-clicked and Enter is pressed.", async (s) => {
      await renameDuring("Kho mới", "Của tôi", [{ kind: "rename", sheet: "Kho mới", to: "Của họ" }]);
      await belongsToNoTab(s, "Của tôi");
      s.check((await names()) === "Của họ, Sheet1, Sheet2", `the sheets as the other writer left them: ${await names()}`);
      await giveTo(s, "Của họ", "Của tôi");
      s.check((await names()) === "Của tôi, Sheet1, Sheet2", `the sheets: ${await names()}`);
    });
    if (!ok) return skipFrom(3, "xn-3");

    ok = await h.step(...STEPS[3], "Somebody else deletes the sheet and puts a new, empty one of the same name in its place: the new sheet does not get the waiting name. Esc gives the name up.", async (s) => {
      const was = (await sheets())[0].id;
      await renameDuring("Của tôi", "Lạc chỗ", [
        { kind: "delete", sheet: "Của tôi" },
        { kind: "add", name: "Của tôi" },
        { kind: "move", sheet: "Của tôi", to: 0 },
      ]);
      s.note(`the number of the sheet in the file: ${was}, of the new one: ${(await sheets())[0].id}`);
      await belongsToNoTab(s, "Lạc chỗ");
      s.check((await names()) === "Của tôi, Sheet1, Sheet2", `the sheets: ${await names()}`);
      await s.shot("keep-name-other-sheet");
      const before = await fileBytes(abs);
      press("Escape", {}, box()!);
      await waitFor(() => !box(), "the box to go", 5000);
      await sleep(PAUSE_MS);
      s.check(sameBytes(await fileBytes(abs), before), "the file is as the other writer left it");
    });
    if (!ok) return skipFrom(4, "xn-4");

    await h.step(...STEPS[4], "Somebody else deletes the sheet and the file is closed: the name is not written, and a notice of the app offers it.", async (s) => {
      s.check(!other.keptNotice(), "no such notice before");
      await renameDuring("Của tôi", "Tên lúc đóng", [{ kind: "delete", sheet: "Của tôi" }]);
      const before = await fileBytes(abs);
      await closeFile(FILE);
      const notice = await waitFor(other.keptNotice, "the notice with the name", 10_000);
      s.check((notice.textContent ?? "").normalize("NFC").includes("Tên lúc đóng"), `the notice: ${notice.textContent}`);
      s.check(sameBytes(await fileBytes(abs), before), "nothing was written");
      s.check((await names()) === "Sheet1, Sheet2", `the sheets: ${await names()}`);
      await verify(s);
      await s.shot("keep-name-closed");
    });
  },
});
