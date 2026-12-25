/**
 * Files with a password in each of the three editors. The password is the made-up one of the test
 * files; it stands in no title, check or note, so the report has none.
 */
import { invoke } from "@tauri-apps/api/core";
import { byTestId, click, press, sleep, testId, typeInto, waitFor } from "amba-office-qa/dom";
import { closeFile, fileBytes, openFromTree, projectWith, sameBytes } from "amba-office-qa/files";
import { grid } from "amba-office-qa/grid";
import type { Harness, StepContext } from "amba-office-qa/harness";
import { stripShows } from "amba-office-qa/slides";
import type { Scenario } from "amba-office-qa/scenario";
import { clickText, paraIndex, typeText, wordIdle, wordKey } from "amba-office-qa/word";
import { leave, openText, slideShows, typeIn, undo } from "../deck";
import { tabOf, wordings } from "../host";
import { line, shown, showsText, type, unchanged, written } from "../steps";

const RIGHT = "amba-qa-1";
const WRONG = "not this one";
const TYPED = "Viết thêm";

interface Kind {
  id: string;
  name: string;
  fixture: string;
  file: string;
  /** The parts one of which has the text in the file. */
  parts: string[];
  /** The content is on the screen; with `text` also what was typed. */
  shows(text?: string): Promise<unknown>;
  edit(): Promise<void>;
  undo(): Promise<void>;
}

const KINDS: Kind[] = [
  {
    id: "sheet",
    name: "workbook",
    fixture: "grid-xlsx",
    file: "desk/budget.xlsx",
    parts: ["xl/worksheets/sheet1.xml", "xl/sharedStrings.xml"],
    shows: (text = "R1A") => showsText(0, 0, text, 20_000),
    edit: () => type(0, 0, TYPED),
    async undo() {
      press("z", { meta: true }, grid().el);
      await written();
    },
  },
  {
    id: "word",
    name: "text document",
    fixture: "edit-docx",
    file: "desk/letter.docx",
    parts: ["word/document.xml"],
    shows: (text = "") => waitFor(() => paraIndex(`${text}Đoạn một`) >= 0, "the first paragraph", 20_000),
    async edit() {
      await clickText(paraIndex("Đoạn một"), 0);
      await typeText(TYPED);
      await wordIdle();
    },
    async undo() {
      await wordKey("z", { meta: true });
      await wordIdle();
    },
  },
  {
    id: "deck",
    name: "slide deck",
    fixture: "deck-pptx",
    file: "desk/talk.pptx",
    parts: ["ppt/slides/slide1.xml"],
    async shows(text = "Slide QA số 1") {
      await stripShows(6);
      await waitFor(() => slideShows(text), "the title on the slide");
    },
    async edit() {
      typeIn(await openText("Slide QA số 1"), TYPED);
      await waitFor(() => slideShows(TYPED), "the title on the slide");
      await leave();
    },
    undo: () => undo(),
  },
];

const inPane = (id: string) => {
  const pane = document.querySelector<HTMLElement>("[data-testid='studio-pane']:not(.away)");
  return pane && byTestId(id, pane);
};
const prompt = () => inPane("office-password-prompt");
const field = () => inPane("office-password-input") as HTMLInputElement | null;
const lock = (rel: string) => byTestId("studio-file-lock", tabOf(rel)!);
/** The package's texts stand in the page's language, English at first. */
const said = (id: string) => inPane(id)?.textContent?.trim() ?? "";

async function give(password: string) {
  typeInto(field()!, password);
  press("Enter", {}, field()!);
  // A script's key does not send the form.
  click(await waitFor(() => inPane("office-password-submit"), "the Open button"));
}

interface Opened {
  encrypted: boolean;
  refused: string | null;
  part: string | null;
}
const openAs = (path: string, password: string, part: string) => invoke<Opened>("qa_open_locked", { path, password, part });

/** The file on the disk: protected, closed to another password, and with the text inside. */
async function keepsPassword(s: StepContext, abs: string, parts: string[], text: string) {
  const other = await openAs(abs, WRONG, parts[0]);
  s.check(other.encrypted && other.refused === "crypto_wrong_password", `with another password the file says: ${other.refused}`);
  const read = await Promise.all(parts.map((part) => openAs(abs, RIGHT, part)));
  s.check(read.every((r) => r.encrypted && r.refused === null), "with its own password the file opens");
  s.check(read.some((r) => r.part?.normalize("NFC").includes(text)), `"${text}" is in the file`);
}

/** Nothing the page keeps has a password in it. */
function keptNowhere(s: StepContext) {
  const kept = [document.documentElement.outerHTML, JSON.stringify({ ...localStorage }), JSON.stringify({ ...sessionStorage }), location.href];
  const typed = [...document.querySelectorAll("input, textarea")].map((e) => (e as HTMLInputElement).value);
  s.check(![...kept, ...typed].some((text) => text.includes(RIGHT) || text.includes(WRONG)), "the page has kept no password");
}

async function everyday(h: Harness, k: Kind, abs: string) {
  const original = await fileBytes(abs);
  let edited = original;

  const ok = await h.step(`locked-${k.id}-1`, `A ${k.name}: wrong, then right`, `Open a ${k.name} that has a password: the box names the file and waits for the password. A wrong one is said in the box; with the right one the file shows, its tab has a lock, and the file is as it was.`, async (s) => {
    await openFromTree(k.file);
    s.must(!!prompt(), "the box is there");
    s.check(said("office-password-name") === k.file.split("/")[1], `the box names: ${said("office-password-name")}`);
    s.check(field()!.type === "password" && document.activeElement === field(), "the field is masked and has the focus");
    s.check(!lock(k.file), "the tab has no lock yet");
    const grid = inPane("canvas-sheet-viewer");
    if (grid) s.check(getComputedStyle(grid).visibility === "hidden" && !!grid.closest("[inert]"), "nothing of the editor is there beside the box");
    await s.shot("box");
    await give(WRONG);
    await waitFor(() => said("office-password-error") !== "", "the answer to a wrong password", 20_000);
    s.check(field()!.value === "" && document.activeElement === field(), "the field is empty and has the focus again");
    await s.shot("wrong");
    await give(RIGHT);
    await k.shows();
    s.check(!prompt(), "the box is gone");
    s.check(wordings("has_password").includes(lock(k.file)?.getAttribute("aria-label") ?? ""), `the lock says: ${lock(k.file)?.getAttribute("aria-label")}`);
    keptNowhere(s);
    await unchanged(s, abs, original, "the file");
    await s.shot("open");
  });
  if (!ok) return;

  await h.step(`locked-${k.id}-2`, "Change it", "Type: without a question the file has the text, still under the same password.", async (s) => {
    await k.edit();
    edited = await waitFor(async () => {
      const now = await fileBytes(abs);
      return sameBytes(now, original) ? null : now;
    }, "the change in the file", 20_000);
    await keepsPassword(s, abs, k.parts, TYPED);
    s.check(line() === "" && !prompt(), `no question and no notice${line()}`);
  });

  await h.step(`locked-${k.id}-3`, "Undo", "Press ⌘Z: the file has its first bytes again.", async (s) => {
    for (let i = 0; i < 12 && !sameBytes(await fileBytes(abs), original); i++) {
      await k.undo();
      await sleep(300);
    }
    await k.shows();
    await unchanged(s, abs, original, "the file");
  });

  await h.step(`locked-${k.id}-4`, "Close and open again", "Change it again, close it and open it: it asks once more, and the same password shows the change.", async (s) => {
    await k.edit();
    await waitFor(async () => !sameBytes(await fileBytes(abs), original), "the change in the file", 20_000);
    await closeFile(k.file);
    edited = await fileBytes(abs);
    await openFromTree(k.file);
    s.must(!!prompt(), "the box is there again");
    await give(RIGHT);
    await k.shows(TYPED);
    await unchanged(s, abs, edited, "the changed file");
    await keepsPassword(s, abs, k.parts, TYPED);
    await closeFile(k.file);
  });
}

const scenario: Scenario = {
  ref: "locked",
  title: "Files with a password",
  async run(h) {
    const SLOW = "desk/slow.xlsx";
    const OPEN = "desk/known.xlsx";
    const OLDER = "desk/older.xlsx";
    const p = await projectWith(h, "locked", [
      ...KINDS.map((k): [string, string] => [`locked-${k.fixture}`, k.file]),
      ["locked-slow-grid-xlsx", SLOW],
      ["locked-default-grid-xlsx", OPEN],
      ["locked-standard-grid-xlsx", OLDER],
    ]);
    for (const k of KINDS) await everyday(h, k, p.abs(k.file));

    await h.step("locked-cancel", "Cancel a slow one", "Give a password to a file that takes long to check: the box says that it works. Esc stops it at once; the file stays closed and as it was, and the button brings the box back.", async (s) => {
      const before = await fileBytes(p.abs(SLOW));
      await openFromTree(SLOW);
      await give(WRONG);
      await waitFor(() => said("office-password-status") !== "", "the box to say that it works", 3000);
      s.check(prompt()!.getAttribute("aria-busy") === "true", `it says: ${said("office-password-status")}`);
      await s.shot("busy");
      const start = performance.now();
      press("Escape", {}, field()!);
      await waitFor(() => inPane("office-password-locked"), "the note", 1000);
      s.check(performance.now() - start < 500, "it stopped at once");
      await sleep(1500);
      s.check(!!inPane("office-password-locked") && said("office-password-error") === "", "no late answer comes");
      click(inPane("office-password-retry")!);
      await waitFor(() => document.activeElement === field(), "the field with the focus");
      keptNowhere(s);
      await unchanged(s, p.abs(SLOW), before, "the file");
      await closeFile(SLOW);
    });

    await h.step("locked-known", "A workbook under the password every program knows", "Open it: it shows without a question.", async (s) => {
      await openFromTree(OPEN);
      await showsText(0, 0, "R1A");
      s.check(!prompt(), "no box");
      await closeFile(OPEN);
    });

    await h.step("locked-older", "The older encryption", "Open a workbook that was protected the older way: the same box opens it.", async (s) => {
      await openFromTree(OLDER);
      s.must(!!prompt(), "the box is there");
      await give(RIGHT);
      await showsText(0, 0, "R1A", 20_000);
      s.check(shown(0, 0) === "R1A", "the cells show");
      await closeFile(OLDER);
    });

    await h.step("locked-looks", "Light and dark", "The box in light and dark, in Vietnamese and English.", async (s) => {
      await openFromTree(OLDER);
      for (const [language, theme] of [["vi", "light"], ["vi", "dark"], ["en", "light"], ["en", "dark"]]) {
        for (const [id, value] of [["studio-language", language], ["studio-theme", theme]]) {
          const select = (await testId(id)) as HTMLSelectElement;
          select.value = value;
          select.dispatchEvent(new Event("change", { bubbles: true }));
        }
        await waitFor(() => document.documentElement.dataset.theme === theme && document.documentElement.lang === language, `${language}, ${theme}`);
        s.check(!!prompt(), `the box in ${language}, ${theme}: ${prompt()?.querySelector(".office-password-title")?.textContent?.trim()}`);
        await s.shot(`${language}-${theme}`);
      }
    });
  },
};
export default scenario;
