import { fileBytes, openFromTree, projectWith, zipPart } from "amba-office-qa/files";
import type { StepContext } from "amba-office-qa/harness";
import type { Scenario } from "amba-office-qa/scenario";
import { showsText, sound, type, unchanged } from "../steps";

const FILE = "desk/old.xlsx";

/** The day on this computer's clock, as a sheet counts it. */
function today(): number {
  const now = new Date();
  return Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()) / 86_400_000 + 25_569;
}

const scenario: Scenario = {
  ref: "today",
  title: "A file saved long ago with TODAY() in it",
  async run(h) {
    const p = await projectWith(h, "today", [["old-today-xlsx", FILE]]);
    const abs = p.abs(FILE);
    const before = await fileBytes(abs);
    const saved = async (sheet: number) => /<c r="A1"[^>]*>.*?<v>([^<]*)<\/v>/.exec((await zipPart(abs, `xl/worksheets/sheet${sheet}.xml`)) ?? "")?.[1] ?? "";
    // Should midnight pass during a step, either day is right.
    const day = async (s: StepContext, what: string, from: number, got: () => Promise<string>) => {
      const value = await got();
      s.check(value === `${from}` || value === `${today()}`, `${what}: ${value}, today is ${today()}`);
    };

    await h.step("today-1", "Today's date, and the file as it was", "Open a file whose TODAY() was saved in 2023: the cell shows today, and the file is not written.", async (s) => {
      s.must((await saved(1)) === "45000", `the file has the old day: ${await saved(1)}`);
      await openFromTree(FILE);
      await showsText(0, 0, `${today()}`);
      s.check(true, `A1 shows ${today()}`);
      await unchanged(s, abs, before, "the file");
    });

    await h.step("today-2", "Saved with the next change", "Type into another cell: the file now has today's date, also in the formula of the other sheet that depends on it.", async (s) => {
      const from = today();
      await type(0, 1, "typed");
      await day(s, "A1 in the file", from, () => saved(1));
      await day(s, "the day after it, on the other sheet", from + 1, () => saved(2));
      await showsText(0, 0, `${today()}`);
      await sound(s, abs);
    });
  },
};

export default scenario;
