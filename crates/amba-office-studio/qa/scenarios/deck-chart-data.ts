import { byTestId, click, frames, sleep, testId, typeInto, waitFor } from "amba-office-qa/dom";
import { fileBytes, openFromTree, projectWith, sameBytes, zipPart } from "amba-office-qa/files";
import { host } from "amba-office-qa/host";
import type { Scenario } from "amba-office-qa/scenario";
import { inView, stripShows, viewTestId, written } from "amba-office-qa/slides";
import { undo } from "../deck";
import { line, sound } from "../steps";

const FILE = "desk/talk.pptx";
const SLIDES = 6;
const PART = "ppt/charts/chart1.xml";

const cell = (series: number, category: number) => testId(`slides-chart-cell-${series}-${category}`, document, 5000) as Promise<HTMLInputElement>;

/** The values of each series of the chart in the file, as it writes them. */
async function saved(abs: string): Promise<string[][]> {
  const xml = await zipPart(abs, PART);
  if (!xml) throw new Error(`the file has no ${PART}`);
  const doc = new DOMParser().parseFromString(xml, "application/xml");
  const all = (e: Element | Document, name: string) => [...e.getElementsByTagNameNS("http://schemas.openxmlformats.org/drawingml/2006/chart", name)];
  return all(doc, "ser").map((ser) => all(ser, "val").flatMap((val) => all(val, "v").map((v) => v.textContent ?? "")));
}

/** The middle of the selected chart, as parts of the slide's width and height. */
async function middle() {
  const box = (await waitFor(() => inView("slide-xfrm-box"), "the chart selected", 5000)).getBoundingClientRect();
  const slide = (await viewTestId("slides-main")).getBoundingClientRect();
  return { x: (box.left + box.width / 2 - slide.left) / slide.width, y: (box.top + box.height / 2 - slide.top) / slide.height };
}

/** Right-click on the chart, and its data. */
async function openData(at: { x: number; y: number }) {
  const main = await viewTestId("slides-main");
  const slide = main.getBoundingClientRect();
  main.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, composed: true, clientX: slide.left + at.x * slide.width, clientY: slide.top + at.y * slide.height, button: 2, buttons: 2 }));
  click(await waitFor(() => document.querySelector<HTMLElement>('[data-item-id="shape-chart-data"]:not([disabled])'), "the menu entry of the chart's data", 5000));
  await testId("slides-chart-data", document, 5000);
}

async function closeData(button: "slides-chart-save" | "slides-chart-cancel") {
  click(await testId(button, document, 5000));
  await waitFor(() => !byTestId("slides-chart-data"), "the dialog to close", 5000);
}

/** The deck is laid out again in another language, and with its signs. */
async function speak(code: string) {
  host().setLanguage(code);
  await sleep(500);
  await stripShows(SLIDES);
  await waitFor(async () => (await viewTestId("slides-main")).getBoundingClientRect().width > 0, "the slide", 5000);
}

const scenario: Scenario = {
  ref: "deck-chart-data",
  title: "The numbers of a chart on a slide have the person's signs",
  async run(h) {
    const p = await projectWith(h, "chart", [["deck-pptx", FILE]]);
    const abs = p.abs(FILE);
    let now = await fileBytes(abs);
    let chart = { x: 0, y: 0 };
    const language = host().setLanguage("vi");
    try {
      const ok = await h.step("chart-1", "A chart on the slide", "Open a deck and choose the column chart from Insert: the file has a chart, and it is selected.", async (s) => {
        await openFromTree(FILE);
        await stripShows(SLIDES);
        click(await viewTestId("slides-insert-chart"));
        click(await viewTestId("slides-insert-chart-column"));
        now = await written(abs, now, SLIDES, "the chart");
        s.check((await saved(abs)).length === 2, "the chart in the file has two series");
        chart = await middle();
        await sound(s, abs);
      });
      if (!ok) return;

      const first = await saved(abs);
      const before = now;
      await h.step("chart-2", "Type with a decimal comma", "With Vietnamese signs type 12,5 and 1.234 into the chart's data and save: the file has 12.5 and 1234, and every other value as before.", async (s) => {
        await openData(chart);
        typeInto(await cell(0, 0), "12,5");
        typeInto(await cell(0, 1), "1.234");
        await frames(2);
        s.check(!byTestId("slides-chart-invalid"), "no text is marked");
        await s.shot();
        await closeData("slides-chart-save");
        now = await written(abs, now, SLIDES, "the chart's data");
        const want = [["12.5", "1234", ...first[0].slice(2)], ...first.slice(1)];
        s.check(JSON.stringify(await saved(abs)) === JSON.stringify(want), `in the file: ${JSON.stringify(await saved(abs))}`);
        await sound(s, abs);
        await s.shot();
      });

      await h.step("chart-3", "Read it again", "Open the data again: 12,5 and 1234 are shown. With US English signs they are 12.5 and 1234.", async (s) => {
        for (const [code, want] of [["vi", "12,5"], ["en", "12.5"]]) {
          await speak(code);
          await openData(chart);
          const texts = [(await cell(0, 0)).value, (await cell(0, 1)).value];
          s.check(texts.join(" ") === `${want} 1234`, `${code}: ${texts.join(" ")}`);
          await closeData("slides-chart-cancel");
        }
        s.check(sameBytes(await fileBytes(abs), now), "looking wrote nothing");
      });

      await h.step("chart-4", "Type with a decimal point", "With US English signs 12,5 is no number: it is marked and cannot be saved. 1,234 is 1234 and 0.75 is 0.75 in the file.", async (s) => {
        await openData(chart);
        typeInto(await cell(1, 0), "12,5");
        await waitFor(() => byTestId("slides-chart-invalid"), "the note under the numbers", 5000);
        s.check((await cell(1, 0)).getAttribute("aria-invalid") === "true", "the number is marked");
        s.check(((await testId("slides-chart-save")) as HTMLButtonElement).disabled, "Save is off");
        await s.shot();
        typeInto(await cell(1, 0), "1,234");
        typeInto(await cell(1, 1), "0.75");
        await frames(2);
        await closeData("slides-chart-save");
        now = await written(abs, now, SLIDES, "the chart's data");
        const [a, b] = await saved(abs);
        s.check(a[0] === "12.5" && a[1] === "1234" && b[0] === "1234" && b[1] === "0.75", `in the file: ${JSON.stringify([a, b])}`);
        await sound(s, abs);
      });

      await h.step("chart-5", "Undo", "⌘Z twice: the chart has its first values, in the same bytes as before.", async (s) => {
        for (const what of ["the second data", "the first data"]) {
          await undo();
          now = await written(abs, now, SLIDES, `the undo of ${what}`);
        }
        s.check(sameBytes(now, before), "the file has the bytes it had with the new chart");
        s.check(line() === "", `no notice${line()}`);
      });
    } finally {
      host().setLanguage(language);
    }
  },
};
export default scenario;
