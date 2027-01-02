import { frames, waitFor } from "amba-office-qa/dom";
import { closeFile, openFromTree, projectWith } from "amba-office-qa/files";
import type { StepContext } from "amba-office-qa/harness";
import type { Scenario } from "amba-office-qa/scenario";
import { catalogues, LANGUAGES, type Language, type TextKey } from "../../src/i18n";
import { button } from "../host";
import { showsText } from "../steps";

const FILE = "desk/book.xlsx";
const BUTTONS: [string, TextKey][] = [
  ["studio-open", "open"],
  ["studio-new", "new_file"],
  ["studio-save-copy", "save_copy"],
  ["studio-about", "about"],
];

async function pick(id: string, value: string) {
  const select = document.querySelector<HTMLSelectElement>(`[data-testid='${id}']`)!;
  select.value = value;
  select.dispatchEvent(new Event("change", { bubbles: true }));
  await frames(3);
}

/** What a person can read or hear on the page. */
function words(): string[] {
  const attributes = [...document.querySelectorAll("[title], [aria-label]")].flatMap((e) => [e.getAttribute("title"), e.getAttribute("aria-label")]);
  return [document.body.innerText, ...attributes].filter((w): w is string => !!w);
}

function looks(s: StepContext, code: Language, theme: string) {
  const texts = catalogues[code];
  for (const [id, key] of BUTTONS) {
    const b = document.querySelector<HTMLElement>(`[data-testid='${id}']`)!;
    s.check(b.innerText.trim() === texts[key], `${theme}: ${id} says "${b.innerText.trim()}"`);
  }
  const cut = [...document.querySelectorAll<HTMLElement>(".bar button, .bar select, .empty button")].filter((e) => {
    const r = e.getBoundingClientRect();
    return e.scrollWidth > e.clientWidth + 1 || e.scrollHeight > e.clientHeight + 1 || r.left < 0 || r.right > innerWidth;
  });
  s.check(cut.length === 0, `${theme}: nothing in the bar is cut off${cut.map((e) => ` · ${e.innerText}`).join("")}`);
  const raw = words().flatMap((w) => w.match(/\b[a-z]+(?:_[a-z0-9]+)+\b|\{\w+\}/g) ?? []);
  s.check(raw.length === 0, `${theme}: no raw text key${raw.length ? `: ${raw.join(", ")}` : ""}`);
  s.check(document.documentElement.dataset.theme === theme, `the page is ${document.documentElement.dataset.theme}`);
}

const scenario: Scenario = {
  ref: "theme-languages",
  title: "Light and dark in four languages",
  async run(h) {
    await projectWith(h, "looks", [["grid-xlsx", FILE]]);
    for (const { code, name } of LANGUAGES) {
      await h.step(`looks-${code}`, name, `Choose ${name}, light and dark, with a file and without: the buttons say it in that language, nothing is cut off and no raw key is shown.`, async (s) => {
        await pick("studio-language", code);
        s.check(document.documentElement.lang === code, `the page is in ${document.documentElement.lang}`);
        for (const theme of ["light", "dark"]) {
          await pick("studio-theme", theme);
          await waitFor(() => document.querySelector(".empty"), "the empty window");
          looks(s, code, theme);
          await s.shot(`${theme}-empty`);
          await openFromTree(FILE);
          await button("studio-save-copy");
          await showsText(0, 0, "R1A");
          looks(s, code, theme);
          await s.shot(theme);
          await closeFile(FILE);
        }
      });
    }
  },
};
export default scenario;
