/** A file of each kind without our bars, as an app that has its own shows it: it is read, driven from outside, and never written. */
import type { OfficeView } from "amba-office-vue/tauri";
import { click, press, sleep, waitFor } from "amba-office-qa/dom";
import { fileBytes, openFromTree, projectWith } from "amba-office-qa/files";
import { clickCell, grid } from "amba-office-qa/grid";
import type { Scenario } from "amba-office-qa/scenario";
import { viewer as deckView, viewTestId } from "amba-office-qa/slides";
import { clickText, paraIndex, wordView } from "amba-office-qa/word";
import { files, viewers, viewOf } from "../../src/host/files";
import { slideShows } from "../deck";
import { paneOf } from "../host";
import { shown, unchanged } from "../steps";

/** Longer than an editor waits before it saves. */
const PAUSE_MS = 1500;
/** Every bar, field and tab an editor has around its file. */
const BARS = ["[data-tool-tab]", ".canvas-topbar", "[data-testid='sheet-tab']", "[data-testid='slides-thumbs']", "[data-testid='slides-notes']", "input", "textarea"];

interface Kind {
  id: string;
  name: string;
  fixture: "grid-xlsx" | "edit-docx" | "deck-pptx";
  file: string;
  /** Its first text, which find looks for too. */
  text: string;
  shows(): boolean;
  /** A click into the text; gives what takes the keys then. */
  enter(): Promise<HTMLElement>;
  fits: boolean;
}

const KINDS: Kind[] = [
  {
    id: "sheet",
    name: "workbook",
    fixture: "grid-xlsx",
    file: "desk/budget.xlsx",
    text: "R1A",
    shows: () => shown(0, 0) === "R1A",
    async enter() {
      await clickCell(0, 0);
      return grid().el;
    },
    fits: false,
  },
  {
    id: "word",
    name: "text document",
    fixture: "edit-docx",
    file: "desk/letter.docx",
    text: "Đoạn một",
    shows: () => paraIndex("Đoạn một") >= 0,
    async enter() {
      await clickText(paraIndex("Đoạn một"), 2);
      return wordView().el;
    },
    fits: true,
  },
  {
    id: "deck",
    name: "slide deck",
    fixture: "deck-pptx",
    file: "desk/talk.pptx",
    text: "Slide QA số 1",
    shows: () => slideShows("Slide QA số 1"),
    async enter() {
      click(await viewTestId("slides-main"));
      return deckView()!;
    },
    fits: true,
  },
];

/** Whether the content can be seen; the views throw while there is none. */
function seen(k: Kind) {
  try {
    return k.shows();
  } catch {
    return false;
  }
}

const scenario: Scenario = {
  ref: "viewer",
  title: "Files without our bars: read, driven by the app, never written",
  async run(h) {
    const p = await projectWith(h, "viewer", KINDS.map((k) => [k.fixture, k.file]));
    for (const k of KINDS) {
      const abs = p.abs(k.file);
      const before = await fileBytes(abs);
      const id = () => files.find((f) => `${f.folder}/${f.name}` === abs.split("/").slice(-2).join("/"))!.id;
      const bars = () => BARS.filter((bar) => paneOf(k.file)?.querySelector(bar));
      const view = (): OfficeView => viewOf(id())!;

      const ok = await h.step(`viewer-${k.id}-1`, `A ${k.name} without bars`, `Show an open ${k.name} as a viewer: the content stays, and every bar, tab and field around it is gone.`, async (s) => {
        await openFromTree(k.file);
        await waitFor(() => seen(k), "the content in the editor", 20_000);
        s.must(bars().length > 0, "the editor has its bars");
        viewers.set(id(), true);
        await waitFor(() => bars().length === 0 && !!viewOf(id()) && seen(k), "the content without bars", 20_000);
        s.check(bars().length === 0, `no part around the file is left${bars().join(", ")}`);
        await s.shot();
      });
      if (!ok) continue;

      await h.step(`viewer-${k.id}-2`, "Type into it", "Click into the text, type, delete and undo: nothing opens to type in, nothing is said, and the file keeps its bytes.", async (s) => {
        const keys = await k.enter();
        for (const key of ["x", "7", "F2", "Enter", "Backspace", "Delete", "Tab"]) press(key, {}, keys);
        for (const key of ["b", "x", "z", "d"]) press(key, { meta: true }, keys);
        await sleep(PAUSE_MS);
        s.check(bars().length === 0, `no field and no bar has come${bars().join(", ")}`);
        s.check(seen(k), "the text is as it was");
        await unchanged(s, abs, before, "the file");
      });

      await h.step(`viewer-${k.id}-3`, "Drive it from outside", "Zoom, go to the last part and find a text by the handle an app gets: the file follows, and no find bar shows.", async (s) => {
        const { zoom, parts, find } = view();
        zoom.set(150);
        await waitFor(() => zoom.percent === 150, "the zoom of 150%", 5000);
        s.check(!zoom.fitted && !!zoom.fit === k.fits, `it can${k.fits ? "" : "not"} be fitted to the window`);
        s.check(parts.count > 0 && parts.names.length === parts.count, `${parts.count} parts: ${parts.names.join(", ")}`);
        parts.go(parts.count - 1);
        await waitFor(() => parts.current === parts.count - 1, "the last part", 10_000);
        parts.go(0);
        await waitFor(() => parts.current === 0, "the first part", 10_000);
        find.search(k.text);
        await waitFor(() => find.count > 0 && find.current === 0, `"${k.text}" to be found`, 10_000);
        s.check(bars().length === 0, "no find bar has come");
        await s.shot();
        find.clear();
        s.check(find.count === 0 && find.current === -1, "the search is cleared");
        await unchanged(s, abs, before, "the file");
      });

      await h.step(`viewer-${k.id}-4`, "An editor again", "Show the file as an editor again: its bars are back.", async (s) => {
        viewers.delete(id());
        await waitFor(() => bars().length > 0 && seen(k), "the bars of the editor", 20_000);
        await unchanged(s, abs, before, "the file");
      });
    }
  },
};
export default scenario;
