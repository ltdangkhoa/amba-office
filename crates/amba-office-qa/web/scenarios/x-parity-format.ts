/**
 * The format painter's lock (double-click), format keys while the file
 * is read-only, and the date dialog's seed per language, against the real app on the synthetic
 * BCTC-like `bctc-xlsx` (sheet CĐKT: header row 1, items rows 2–7, total row 8; columns A–D).
 *
 * A person drives the format bar's painter button (click, click, dblclick as WebKit sends a
 * double-click), the grid's keys and the Date menu. Formats are read back from the file on disk;
 * the last step undoes every write and compares the bytes.
 */
import { byTestId, click, frames, sleep, testId, waitFor } from "../dom";
import { fileBytes, officeVerify, openFromTree, projectWith, sameBytes } from "../files";
import { clickCell, control, engineFormat, gridKey, pickControl, pressControl, settle, version, viewerRoot, type SheetFile } from "../grid";
import type { Harness, StepContext } from "../harness";
import { host } from "../host";
import type { Scenario } from "../scenario";

const FILE = "desk/BCTC.xlsx";
const SHEET = "CĐKT";
/** C3, D4, E5 (0-based row, col): the locked painter's targets; F6 and E7 stay as they are (G is off screen: column A is wide). */
const TARGETS: Array<[number, number, string]> = [
  [2, 2, "C3"],
  [3, 3, "D4"],
  [4, 4, "E5"],
];

const notice = () => byTestId("canvas-notice", viewerRoot() as HTMLElement)?.textContent?.trim() ?? "";

async function painterOn(): Promise<boolean> {
  return (await control("painter")).classList.contains("on");
}

/** A double-click on the painter as WebKit delivers it: click, click, dblclick. */
async function doubleClickPainter() {
  const b = await control("painter");
  click(b);
  await frames(1);
  click(b);
  b.dispatchEvent(new MouseEvent("dblclick", { bubbles: true, cancelable: true, detail: 2 }));
  await frames(2);
}

/** Clicks a cell and checks that no write follows. */
async function clickNoWrite(row: number, col: number): Promise<boolean> {
  const prev = version();
  await clickCell(row, col);
  await sleep(700);
  return version() === prev;
}

async function verified(s: StepContext, abs: string, what: string) {
  const v = await officeVerify(abs);
  s.check(v.problems.length === 0, `${what}: the Office verifier finds no problem${v.problems.length ? ` (${v.problems.join("; ")})` : ""}`);
}

const scenario: Scenario = {
  ref: "x-parity-format",
  title: "Format painter lock, read-only format keys, date seed",
  async run(h: Harness) {
    const p = await projectWith(h, "Parity format QA", [["bctc-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const f: SheetFile = { projectId: p.project.id, path: FILE, sheet: SHEET };
    const original = await fileBytes(abs);
    let writes = 0;

    const opened = await h.step("x-parity-format-1", "Double-click the painter: it stays on", "Bold B2. Double-click the painter, then click C3, D4 and E5: all three turn bold and the painter stays on. Click the painter once: it goes off; clicking F6 changes nothing.", async (s) => {
      await openFromTree(FILE);
      await testId("canvas-sheet-viewer", document, 20_000);
      await testId("office-format-bar", document, 20_000);
      await waitFor(() => version(), "the sheet layout", 20_000);
      for (const [r, c, a1] of [...TARGETS, [5, 5, "F6"] as [number, number, string]]) s.must(!(await engineFormat(f, r, c)).bold, `${a1} starts not bold`);
      await clickCell(1, 1);
      if (!(await engineFormat(f, 1, 1)).bold) {
        const prev = version();
        await pressControl("bold");
        await settle(prev, "bold B2");
        writes++;
      }
      s.check((await engineFormat(f, 1, 1)).bold, "B2 is bold");
      await doubleClickPainter();
      s.check(await painterOn(), "the double-click turns the painter on");
      for (const [r, c, a1] of TARGETS) {
        const prev = version();
        await clickCell(r, c);
        await settle(prev, `paint ${a1}`);
        writes++;
        s.check((await engineFormat(f, r, c)).bold, `${a1} turned bold`);
        s.check(await painterOn(), `the painter is still on after ${a1}`);
      }
      await s.shot("locked");
      click(await control("painter"));
      await frames(2);
      s.check(!(await painterOn()), "one click on the painter turns it off");
      s.check(await clickNoWrite(5, 5), "clicking F6 writes nothing");
      s.check(!(await engineFormat(f, 5, 5)).bold, "F6 is not bold");
      await verified(s, abs, "after the locked painter");
    });
    if (!opened) {
      for (const id of ["x-parity-format-2", "x-parity-format-3", "x-parity-format-4", "x-parity-format-5", "x-parity-format-6"]) h.skip(id, id, "", "skipped: step x-parity-format-1 failed");
      return;
    }

    await h.step("x-parity-format-2", "Esc lets a locked painter go", "Select B2, double-click the painter, press Esc, click F6: the painter is off and nothing changes.", async (s) => {
      await clickCell(1, 1);
      await doubleClickPainter();
      s.check(await painterOn(), "the painter is on (locked)");
      await gridKey("Escape");
      await frames(2);
      s.check(!(await painterOn()), "Esc turns it off");
      s.check(await clickNoWrite(5, 5), "clicking F6 writes nothing");
      s.check(!(await engineFormat(f, 5, 5)).bold, "F6 is not bold");
    });

    await h.step("x-parity-format-3", "Single click pastes once", "Select B2, click the painter once, click F6 (bold), then click E7: E7 is unchanged and the painter is off.", async (s) => {
      await clickCell(1, 1);
      await pressControl("painter");
      s.check(await painterOn(), "one click arms the painter");
      const prev = version();
      await clickCell(5, 5);
      await settle(prev, "paint F6");
      writes++;
      s.check((await engineFormat(f, 5, 5)).bold, "F6 turned bold");
      s.check(!(await painterOn()), "the painter went off after one paste");
      s.check(await clickNoWrite(6, 4), "clicking E7 writes nothing");
      s.check(!(await engineFormat(f, 6, 4)).bold, "E7 is not bold");
      await s.shot("once");
    });

    await h.step("x-parity-format-4", "Read-only refuses ⌘B", "While an agent holds the file, ⌘B on B3: the busy notice shows and the file's bytes do not change.", async (s) => {
      await clickCell(2, 1);
      const before = await fileBytes(abs);
      await host().hold(f, true);
      try {
        await waitFor(() => byTestId("sheet-tabbar-busy", viewerRoot()), "the read-only state", 8000);
        await gridKey("b", { meta: true });
        const busy = host().texts("canvas_edit_busy_notice");
        await waitFor(() => busy.some((b) => notice().includes(b)), "the busy notice", 4000);
        s.check(true, `the notice reads "${notice()}"`);
        await sleep(500);
        s.check(sameBytes(await fileBytes(abs), before), "the file's bytes did not change");
        await s.shot("busy");
      } finally {
        await host().hold(f, false);
      }
      await waitFor(() => !byTestId("sheet-tabbar-busy", viewerRoot()), "the file editable again", 10_000);
      s.check(!(await engineFormat(f, 2, 1)).bold, "B3 did not turn bold");
    });

    await h.step("x-parity-format-5", "Date dialog seed per language", "In English, Date menu → Other formats on a number cell: the code field starts at m/d/yyyy; in Vietnamese at dd/mm/yyyy.", async (s) => {
      let was: string | null = null;
      try {
        for (const [lang, seed] of [["en", "m/d/yyyy"], ["vi", "dd/mm/yyyy"]] as const) {
          const before = host().setLanguage(lang);
          was ??= before;
          await sleep(300);
          await clickCell(1, 2);
          await pickControl("date", "custom");
          const input = (await testId("canvas-numfmt-input", document, 4000)) as HTMLInputElement;
          s.check(input.value === seed, `${lang}: the code field starts at "${input.value}" (expected ${seed})`);
          await s.shot(`seed-${lang}`);
          click(await testId("canvas-numfmt-cancel", document, 2000));
          await waitFor(() => !byTestId("canvas-numfmt-dialog"), "the dialog to close", 3000);
        }
      } finally {
        if (was) host().setLanguage(was);
      }
    });

    await h.step("x-parity-format-6", "⌘Z back to the original bytes", "Press ⌘Z once per write (bold, three locked pastes, one single paste): the file ends byte-identical to the original.", async (s) => {
      for (let i = 0; i < writes; i++) {
        const prev = version();
        await gridKey("z", { meta: true });
        await settle(prev, `⌘Z ${i + 1}`);
      }
      await sleep(300);
      s.check(sameBytes(await fileBytes(abs), original), `after ${writes} × ⌘Z the file is byte-identical to the original`);
    });
  },
};

export default scenario;
