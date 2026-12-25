// Cut and copy when the clipboard refuses, answers late or never, or the cells take time to come: what a
// paste then writes is what the user copied or cut last, here or in another program.
import { mount, type VueWrapper } from "@vue/test-utils";
import { cellA1, rememberCopy, type CellRect } from "amba-office-render";
import { afterEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h, watch } from "vue";
import SheetEditor from "./SheetEditor.vue";
import { memoryShell, recordingContext } from "./sheetPort.testkit";
import { settle, stubPage } from "./sheetWriters.testkit";
import { useSheetShell, type SheetShell } from "./useSheetShell";

const rect = (r: number, c: number, r2 = r, c2 = c): CellRect => ({ firstRow: r, firstCol: c, lastRow: r2, lastCol: c2 });
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
/** Longer than a clipboard may take. */
const NEVER = 3100;
/** A cell whose tile is not read before it is asked for. */
const FAR = 4000;

let w: VueWrapper | null = null;
stubPage();
afterEach(() => {
  w?.unmount();
  w = null;
  rememberCopy(null);
});

async function open() {
  const sheets = [
    {
      name: "Jan",
      cells: [
        { row: 0, col: 0, value: "pear" },
        { row: 1, col: 0, value: "plum" },
        { row: 0, col: 1, value: 7, formula: "3+4" },
        { row: FAR, col: 0, value: "far" },
        { row: FAR + 1, col: 0, value: "farther" },
        { row: FAR + 1, col: 40, value: "end" },
      ],
    },
    { name: "Feb", cells: [{ row: 0, col: 0, value: "fig" }, { row: FAR, col: 0, value: "other" }] },
  ];
  const memory = memoryShell(sheets, {
    ownCopy: { remember: (c) => rememberCopy(c && { ...c, projectId: "", filePath: "book" }), isSameFile: (c) => c.filePath === "book" },
  });
  const { grid, edit } = memory.host;
  const source = grid.source()!;
  let gate: Promise<void> | null = null;
  const tile: typeof source.tile = async (sheet, r, ...rest) => {
    if (r.row > 1000) await gate;
    return source.tile(sheet, r, ...rest);
  };
  /** What each paste wrote: the cells, and the ones it moved them from. */
  const pasted: string[] = [];
  const host = {
    ...memory.host,
    grid: { ...grid, source: () => ({ ...source, tile }) },
    edit: {
      ...edit,
      paste: async (sheet: string, cells: Array<{ row: number; col: number; value: string }>, _m: unknown, _v: boolean, _b: string, from?: { sheet: string } & CellRect) => {
        pasted.push(cells.map((c) => `${sheet}!${cellA1(c.row, c.col)}=${c.value}`).join() + (from ? ` from ${from.sheet}!${cellA1(from.firstRow, from.firstCol)}:${cellA1(from.lastRow, from.lastCol)}` : ""));
        return { fileVersion: "v1", revisionId: null, cells: cells.length };
      },
    },
  };

  /** The computer's clipboard, with something of another application on it. */
  const clip = { text: "elsewhere", write: async (text: string): Promise<void> => void (clip.text = text) };
  vi.stubGlobal("navigator", { userAgent: "", platform: "", clipboard: { writeText: (t: string) => clip.write(t), readText: async () => clip.text } });

  let shell!: SheetShell;
  const Host = defineComponent({
    setup() {
      shell = useSheetShell({
        host: host as never,
        sheets: () => sheets.map((s) => ({ name: s.name })),
        emptySheet: (name) => ({ name }),
        showFormulas: () => undefined,
        context: () => Object.assign(recordingContext().ctx, { canvas: { width: 800, height: 600 } }) as never,
      });
      shell.attach();
      return () => h(SheetEditor, { shell });
    },
  });
  w = mount(Host, { attachTo: document.body });
  await settle();
  const field = w.find(".canvas-overlay textarea").element as HTMLTextAreaElement;
  const press = (key: string) => field.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ctrlKey: key.length === 1 }));
  const pasteEvent = () => {
    const e = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(e, "clipboardData", { value: { getData: (t: string) => (t === "text/plain" ? clip.text : "") } });
    press("v");
    field.dispatchEvent(e);
  };
  const t = {
    shell, clip, pasted, sheets, press,
    key: async (k: string) => (press(k), settle()),
    select: (r: CellRect) => (shell.sel.selectRect(r), shell.focusGrid()),
    /** ⌘V at a cell: the browser hands over what the clipboard holds. */
    paste: async (row = 9, col = 9) => (t.select(rect(row, col)), pasteEvent(), settle()),
    /** Paste in the menu, which gets no clipboard handed over. */
    menuPaste: async (row = 9, col = 9) => (t.select(rect(row, col)), await shell.paste.paste(false), settle()),
    refuse: () => void (clip.write = () => Promise.reject(new Error("denied"))),
    allow: () => void (clip.write = async (text) => void (clip.text = text)),
    mark: () => {
      const m = shell.paste.cutMark.value;
      return m && `${m.sheet}!${cellA1(m.rect.firstRow, m.rect.firstCol)}:${cellA1(m.rect.lastRow, m.rect.lastCol)}`;
    },
    said: () => shell.notice.value,
    /** Tiles far down cannot be read. */
    lost: () => void ((gate = Promise.reject(new Error("gone"))), gate.catch(() => {})),
    /** Tiles far down come only once the answer is called. */
    slow: () => {
      let go!: () => void;
      gate = new Promise<void>((r) => (go = r));
      return async () => (go(), (gate = null), settle(), wait(5), settle());
    },
  };
  return t;
}

const FAILED = "office_kept_copy_failed";
const HERE_ONLY = "canvas_copy_here_only";
const COPIED_ONLY = "canvas_cut_copied_only";
const UNFINISHED = "canvas_paste_copy_unfinished";
const MOVED = "Jan!J10='pear from Jan!A1:A1";

// First in this file: nothing was copied or written before in this page.
describe("the first copy of a session", () => {
  it("the window left while the cells are read: the cut has no mark, and what is copied elsewhere is pasted", async () => {
    const t = await open();
    const come = t.slow();
    t.refuse();
    t.select(rect(FAR, 0));
    await t.key("x");
    window.dispatchEvent(new Event("blur"));
    await come();
    expect([t.mark(), t.said()]).toEqual([null, FAILED]);
    t.clip.text = "newer";
    await t.paste();
    expect([t.pasted, t.mark()]).toEqual([["Jan!J10=newer"], null]);
  });
});

describe("a clipboard that takes the copy", () => {
  it("a cut marks its cells, and the paste moves them", async () => {
    const t = await open();
    t.select(rect(0, 0, 1, 1));
    await t.key("x");
    expect([t.mark(), t.said(), t.clip.text]).toEqual(["Jan!A1:B2", "canvas_cut_ready", "pear\t7\nplum\t"]);
    await t.paste();
    expect(t.pasted).toEqual(["Jan!J10='pear,Jan!K10==3+4,Jan!J11='plum,Jan!K11= from Jan!A1:B2"]);
  });

  it("a copy ends the mark of the cut before it", async () => {
    const t = await open();
    t.select(rect(0, 0));
    await t.key("x");
    t.select(rect(1, 0));
    await t.key("c");
    expect([t.mark(), t.said()]).toEqual([null, "canvas_copied 1"]);
    await t.menuPaste();
    expect(t.pasted).toEqual(["Jan!J10='plum"]);
  });
});

describe("a clipboard that refuses", () => {
  /** What ⌘C in another program does: the window is left, and the clipboard holds its text. */
  const copyElsewhere = (t: Awaited<ReturnType<typeof open>>, text: string) => (window.dispatchEvent(new Event("blur")), void (t.clip.text = text));
  /** A page that may read the clipboard without asking the user. */
  const readable = () => Object.assign(navigator, { permissions: { query: async () => ({ state: "granted" }) } });

  for (const by of ["paste", "menuPaste"] as const) {
    it(`${by}: a cut moves its cells all the same, and what other programs miss is said`, async () => {
      const t = await open();
      t.refuse();
      t.select(rect(0, 0));
      await t.key("x");
      expect([t.mark(), t.said(), t.clip.text]).toEqual(["Jan!A1:A1", HERE_ONLY, "elsewhere"]);
      await t[by]();
      expect([t.pasted, t.mark()]).toEqual([[MOVED], null]);
    });

    it(`${by}: a copy pastes its cells, not what lay on the clipboard before`, async () => {
      const t = await open();
      t.refuse();
      t.select(rect(0, 1));
      await t.key("c");
      expect([t.mark(), t.said()]).toEqual([null, HERE_ONLY]);
      await t[by]();
      await t[by]();
      expect(t.pasted).toEqual(["Jan!J10==3+4", "Jan!J10==3+4"]);
    });

    it(`${by}: a text copied in a browser after the cut is pasted, and the cut cells stay`, async () => {
      const t = await open();
      t.refuse();
      t.select(rect(0, 0));
      await t.key("x");
      copyElsewhere(t, "from the browser");
      await t[by]();
      expect([t.pasted, t.mark()]).toEqual([["Jan!J10=from the browser"], null]);
    });

    it(`${by}: after an earlier cut, the last one is moved`, async () => {
      const t = await open();
      t.select(rect(0, 1));
      await t.key("x");
      t.refuse();
      t.select(rect(0, 0));
      await t.key("x");
      expect(t.mark()).toBe("Jan!A1:A1");
      await t[by]();
      expect(t.pasted).toEqual([MOVED]);
    });
  }

  for (const by of ["paste", "menuPaste"] as const) {
    it(`${by}: a value typed into the cut cell ends the cut, and the paste writes a copy of what was cut`, async () => {
      const t = await open();
      t.refuse();
      t.select(rect(0, 0));
      await t.key("x");
      expect(t.mark()).toBe("Jan!A1:A1");
      t.shell.editor.open("22");
      await t.shell.editor.commit("down");
      await settle();
      expect([t.mark(), t.said()]).toEqual([null, "canvas_cut_dropped"]);
      await t[by]();
      expect(t.pasted).toEqual(["Jan!J10='pear"]);
      expect(t.sheets[0].cells.find((c) => c.row === 0 && c.col === 0)?.value).toBe(22);
    });
  }

  for (const by of ["paste", "menuPaste"] as const) {
    for (const k of ["x", "c"]) {
      it(`${by}: ⌘${k.toUpperCase()}, the window left while the cells are read: what is copied elsewhere is pasted, again and again`, async () => {
        const t = await open();
        const come = t.slow();
        t.refuse();
        t.select(rect(FAR, 0));
        await t.key(k);
        window.dispatchEvent(new Event("blur"));
        await come();
        t.clip.text = "newer";
        await t[by]();
        await t[by]();
        expect([t.pasted, t.mark()]).toEqual([["Jan!J10=newer", "Jan!J10=newer"], null]);
      });
    }

    it(`${by}: cells that take time to come, and the window stays: the cut moves them`, async () => {
      const t = await open();
      const come = t.slow();
      t.refuse();
      t.select(rect(FAR, 0));
      await t.key("x");
      await come();
      await t[by]();
      expect([t.pasted, t.mark()]).toEqual([[`Jan!J10='far from Jan!A${FAR + 1}:A${FAR + 1}`], null]);
    });
  }

  it("a readable clipboard: only another window looked at, the cut still moves; a change the page did not see wins", async () => {
    for (const [change, pasted] of [[false, MOVED], [true, "Jan!J10=newer"]] as const) {
      const t = await open();
      readable();
      t.refuse();
      t.select(rect(0, 0));
      await t.key("x");
      if (change) t.clip.text = "newer";
      else window.dispatchEvent(new Event("blur"));
      await t.paste();
      expect(t.pasted).toEqual([pasted]);
      w!.unmount();
    }
  });

  it("a clipboard that is not readable: a paste shows what it holds, so a later look elsewhere does not matter", async () => {
    const t = await open();
    t.refuse();
    t.select(rect(0, 0));
    await t.key("c");
    await t.paste();
    window.dispatchEvent(new Event("blur"));
    await t.paste();
    copyElsewhere(t, "newer");
    await t.paste();
    expect(t.pasted).toEqual(["Jan!J10='pear", "Jan!J10='pear", "Jan!J10=newer"]);
  });

  it("the window was left and the clipboard can be read by no one: the menu says so and writes nothing", async () => {
    const t = await open();
    t.refuse();
    t.select(rect(0, 0));
    await t.key("x");
    copyElsewhere(t, "newer");
    navigator.clipboard.readText = () => Promise.reject(new Error("denied"));
    await t.menuPaste();
    expect([t.pasted, t.said(), t.mark()]).toEqual([[], "canvas_paste_denied", "Jan!A1:A1"]);
  });

  it("several ranges: the sheet has their values, and a paste here takes them", async () => {
    const t = await open();
    t.refuse();
    t.select(rect(0, 0));
    t.shell.sel.toggleCell(0, 1);
    expect(t.shell.sel.ranges.value).toHaveLength(2);
    await t.key("c");
    expect(t.said()).toBe(HERE_ONLY);
    await t.paste();
    expect(t.pasted).toEqual(["Jan!J10='pear,Jan!K10=7"]);
  });
});

describe("a clipboard that answers late or never", () => {
  it("the cut is marked at once and pastes before the answer; that no other program got it is said later", async () => {
    const t = await open();
    t.clip.write = () => new Promise(() => {});
    t.select(rect(0, 0));
    await t.key("x");
    expect([t.mark(), t.said()]).toEqual(["Jan!A1:A1", "canvas_cut_ready"]);
    await t.paste();
    expect(t.pasted).toEqual([MOVED]);
    await wait(NEVER);
    expect(t.said()).toBe(HERE_ONLY);
  });

  it("a copy made elsewhere later is what the menu pastes", async () => {
    const t = await open();
    t.clip.write = () => new Promise(() => {});
    t.select(rect(0, 0));
    await t.key("x");
    await wait(NEVER);
    document.dispatchEvent(new Event("copy"));
    t.clip.text = "later";
    await t.menuPaste();
    expect(t.pasted).toEqual(["Jan!J10=later"]);
  });

  it("an answer after the wait: the clipboard has the cut then, and what is copied after it wins unseen", async () => {
    const t = await open();
    let take!: () => void;
    t.clip.write = (text) => new Promise<void>((done) => (take = () => ((t.clip.text = text), done())));
    t.select(rect(0, 0));
    await t.key("x");
    await wait(NEVER);
    take();
    await settle();
    t.clip.text = "newer";
    await t.paste();
    expect(t.pasted).toEqual(["Jan!J10=newer"]);
  });

  it("the text of an earlier copy comes last: the later copy is pasted", async () => {
    const t = await open();
    let take!: () => void;
    t.clip.write = (text) => new Promise<void>((done) => (take = () => ((t.clip.text = text), done())));
    t.select(rect(1, 0));
    await t.key("c");
    t.allow();
    t.select(rect(0, 0));
    await t.key("x");
    take();
    await settle();
    expect(t.clip.text).toBe("plum");
    await t.paste();
    expect(t.pasted).toEqual([MOVED]);
  });

  it("several ranges: said", async () => {
    const t = await open();
    t.clip.write = () => new Promise(() => {});
    t.select(rect(0, 0));
    t.shell.sel.toggleCell(0, 1);
    await t.key("c");
    await wait(NEVER);
    expect(t.said()).toBe(HERE_ONLY);
  });

  it("a rich write that is refused late does not put its text there after all", async () => {
    const t = await open();
    vi.stubGlobal("ClipboardItem", class {});
    let refuse!: (e: Error) => void;
    Object.assign(navigator.clipboard, { write: () => new Promise((_, no) => (refuse = no)) });
    t.select(rect(0, 0));
    await t.key("x");
    await wait(NEVER);
    expect(t.said()).toBe(HERE_ONLY);
    refuse(new Error("denied"));
    await settle();
    expect([t.clip.text, t.mark()]).toEqual(["elsewhere", "Jan!A1:A1"]);
  });
});

describe("too many cells", () => {
  const LARGE = rect(0, 0, FAR + 1, 40);
  const TOO_BIG = `canvas_copy_too_big ${(FAR + 2) * 41} 100000`;

  it("a cut and a copy are said with the limit, and leave no earlier mark", async () => {
    for (const key of ["x", "c"]) {
      const t = await open();
      t.select(rect(0, 0));
      await t.key("x");
      t.select(LARGE);
      await t.key(key);
      expect([t.mark(), t.said(), t.clip.text]).toEqual([null, TOO_BIG, "pear"]);
      await t.paste();
      expect(t.pasted).toEqual(["Jan!J10='pear"]);
      w!.unmount();
    }
  });

  it("several ranges get the same words, not those for ranges that do not line up", async () => {
    const t = await open();
    t.select(rect(0, 0, FAR + 1, 30));
    t.shell.sel.toggleCell(0, 32);
    await t.key("c");
    expect(t.said()).toBe(`canvas_copy_too_big ${(FAR + 2) * 31 + 1} 100000`);
    await t.key("x");
    expect(t.said()).toBe("canvas_multi_copy_refused");
  });
});

describe("cells that take time to come", () => {
  it("another selection meanwhile: the cut is of the cells it was pressed on", async () => {
    const t = await open();
    const come = t.slow();
    t.select(rect(FAR, 0));
    await t.key("x");
    t.select(rect(1, 0));
    await settle();
    expect([t.mark(), t.clip.text]).toEqual([null, "elsewhere"]);
    await come();
    expect([t.mark(), t.clip.text]).toEqual([`Jan!A${FAR + 1}:A${FAR + 1}`, "far"]);
  });

  for (const [what, key, mark] of [["cut", "x", "Jan!A2:A2"], ["copy", "c", null]] as const) {
    it(`a second ${what} meanwhile is the one that counts`, async () => {
      const t = await open();
      const come = t.slow();
      t.select(rect(FAR, 0));
      await t.key("x");
      t.select(rect(1, 0));
      await t.key(key);
      expect([t.mark(), t.clip.text]).toEqual([mark, "plum"]);
      await come();
      expect([t.mark(), t.clip.text]).toEqual([mark, "plum"]);
      await t.menuPaste();
      expect(t.pasted).toEqual([`Jan!J10='plum${mark ? " from Jan!A2:A2" : ""}`]);
    });
  }

  it("another sheet meanwhile: nothing is copied from it, and that is said", async () => {
    for (const key of ["x", "c"]) {
      const t = await open();
      const come = t.slow();
      t.select(rect(FAR, 0, FAR + 1, 0));
      await t.key(key);
      t.shell.tabs.select("Feb");
      await settle();
      await come();
      expect([t.mark(), t.clip.text, t.said()]).toEqual([null, "elsewhere", FAILED]);
      w!.unmount();
    }
  });

  it("another sheet once the cells are read: the cut stays that of the first one", async () => {
    const t = await open();
    let done!: () => void;
    t.clip.write = async (text) => (await new Promise<void>((r) => (done = r)), void (t.clip.text = text));
    t.select(rect(0, 0));
    await t.key("x");
    t.shell.tabs.select("Feb");
    await settle();
    done();
    await settle();
    expect(t.mark()).toBe("Jan!A1:A1");
    await t.paste();
    expect(t.pasted).toEqual(["Feb!J10='pear from Jan!A1:A1"]);
  });

  it("Esc meanwhile: the cut marks nothing", async () => {
    const t = await open();
    const come = t.slow();
    t.select(rect(FAR, 0));
    await t.key("x");
    // What a host's Esc calls.
    t.shell.paste.cancelCut();
    await come();
    expect(t.mark()).toBeNull();
  });

  it("a paste meanwhile waits for the copy, not for what was on the clipboard before", async () => {
    for (const by of ["paste", "menuPaste"] as const) {
      const t = await open();
      const come = t.slow();
      t.select(rect(FAR, 0));
      await t.key("x");
      void t[by]();
      await settle();
      expect(t.pasted).toEqual([]);
      await come();
      expect([by, t.pasted]).toEqual([by, [`Jan!J10='far from Jan!A${FAR + 1}:A${FAR + 1}`]]);
      w!.unmount();
    }
  });

  for (const by of ["paste", "menuPaste"] as const) {
    for (const [k, refused] of [["x", true], ["x", false], ["c", true], ["c", false]] as const) {
      it(`${by}: the window left after ⌘${k.toUpperCase()}: a paste before the cells are read writes nothing, the next one ${refused ? "what was copied elsewhere (refused)" : "a copy of the cells (taken)"}`, async () => {
        const t = await open();
        const come = t.slow();
        if (refused) t.refuse();
        t.select(rect(FAR, 0));
        await t.key(k);
        window.dispatchEvent(new Event("blur"));
        t.clip.text = "newer";
        await t[by]();
        expect([t.pasted, t.said()]).toEqual([[], UNFINISHED]);
        await come();
        const taken = [k === "x" ? COPIED_ONLY : "canvas_copied 1", "far"];
        expect([t.pasted, t.mark(), t.said(), t.clip.text]).toEqual([[], null, ...(refused ? [FAILED, "newer"] : taken)]);
        await t[by]();
        await t[by]();
        const once = refused ? "Jan!J10=newer" : "Jan!J10='far";
        expect(t.pasted).toEqual([once, once]);
      });
    }
  }

  it("several ranges, the window left meanwhile: other programs get them", async () => {
    const t = await open();
    const come = t.slow();
    t.select(rect(FAR, 0));
    t.shell.sel.toggleCell(FAR, 40);
    await t.key("c");
    window.dispatchEvent(new Event("blur"));
    await come();
    expect([t.said(), t.clip.text]).toEqual(["canvas_copied 2", "far\t"]);
  });

  it("the window left after the paste was pressed: it still waits for the copy", async () => {
    const t = await open();
    const come = t.slow();
    t.refuse();
    t.select(rect(FAR, 0));
    await t.key("x");
    await t.paste();
    window.dispatchEvent(new Event("blur"));
    await come();
    expect([t.pasted, t.mark()]).toEqual([[`Jan!J10='far from Jan!A${FAR + 1}:A${FAR + 1}`], null]);
    t.clip.text = "newer";
    await t.paste();
    expect(t.pasted[1]).toBe("Jan!J10=newer");
  });

  // The host draws the marching ants from the mark.
  it("a cut that no longer counts is never shown: no mark for a moment, and the mark goes before its notice", async () => {
    const seen = (t: Awaited<ReturnType<typeof open>>) => {
      const log: string[] = [];
      watch(t.shell.paste.cutMark, (m) => void log.push(m ? "marked" : "unmarked"), { flush: "sync" });
      watch(t.shell.notice, (n) => n && void log.push(n, t.mark() ?? "no mark"), { flush: "sync" });
      return log;
    };
    for (const refused of [true, false]) {
      const t = await open();
      const come = t.slow();
      if (refused) t.refuse();
      const log = seen(t);
      t.select(rect(FAR, 0));
      await t.key("x");
      window.dispatchEvent(new Event("blur"));
      await come();
      expect(log).toEqual([refused ? FAILED : COPIED_ONLY, "no mark"]);
      w!.unmount();
    }
    const t = await open();
    let refuse!: (e: Error) => void;
    t.clip.write = () => new Promise((_, no) => (refuse = no));
    const log = seen(t);
    t.select(rect(0, 0));
    await t.key("x");
    expect(t.mark()).toBe("Jan!A1:A1");
    log.length = 0;
    window.dispatchEvent(new Event("blur"));
    refuse(new Error("denied"));
    await settle();
    expect(log).toEqual(["unmarked", FAILED, "no mark"]);
  });

  for (const by of ["paste", "menuPaste"] as const) {
    it(`${by}: cells at hand, and the window left before the clipboard takes them: the cut moves them`, async () => {
      const t = await open();
      let take!: () => void;
      t.clip.write = (text) => new Promise((done) => (take = () => ((t.clip.text = text), done())));
      t.select(rect(0, 0));
      await t.key("x");
      window.dispatchEvent(new Event("blur"));
      take();
      await settle();
      expect([t.mark(), t.said()]).toEqual(["Jan!A1:A1", "canvas_cut_ready"]);
      await t[by]();
      expect([t.pasted, t.mark()]).toEqual([[MOVED], null]);
    });

    it(`${by}: focus that moves in the page, or an earlier copy the clipboard takes meanwhile, does not end a cut`, async () => {
      const t = await open();
      let take!: () => void;
      t.clip.write = (text) => new Promise((done) => (take = () => ((t.clip.text = text), done())));
      t.select(rect(0, 0));
      t.shell.sel.toggleCell(0, 1);
      await t.key("c");
      const come = t.slow();
      t.select(rect(FAR, 0));
      await t.key("x");
      take();
      await settle();
      const other = document.body.appendChild(document.createElement("input"));
      other.focus();
      t.shell.focusGrid();
      other.remove();
      t.refuse();
      await come();
      expect([t.mark(), t.said()]).toEqual([`Jan!A${FAR + 1}:A${FAR + 1}`, HERE_ONLY]);
      await t[by]();
      expect(t.pasted).toEqual([`Jan!J10='far from Jan!A${FAR + 1}:A${FAR + 1}`]);
    });
  }

  it("the window left while the clipboard takes its time, and then refuses: no mark for cells that no paste would move", async () => {
    const t = await open();
    let refuse!: (e: Error) => void;
    t.clip.write = () => new Promise((_, no) => (refuse = no));
    t.select(rect(0, 0));
    await t.key("x");
    window.dispatchEvent(new Event("blur"));
    refuse(new Error("denied"));
    await settle();
    expect([t.mark(), t.said()]).toEqual([null, FAILED]);
    await t.paste();
    expect(t.pasted).toEqual(["Jan!J10=elsewhere"]);
  });

  it("a paste that waited for a copy the clipboard refuses takes the sheet's own", async () => {
    const t = await open();
    const come = t.slow();
    t.refuse();
    t.select(rect(FAR, 0));
    await t.key("c");
    await t.paste();
    await come();
    expect(t.pasted).toEqual(["Jan!J10='far"]);
  });

  it("a paste that waited for a copy another one took the place of writes nothing, and that is said", async () => {
    const t = await open();
    const come = t.slow();
    t.select(rect(FAR, 0));
    await t.key("x");
    await t.paste();
    t.select(rect(FAR + 1, 0));
    await t.key("c");
    expect(t.said()).toBe(FAILED);
    await come();
    expect([t.pasted, t.clip.text]).toEqual([[], "farther"]);
  });

  it("something else copied while the clipboard takes the cut: the menu pastes what is there", async () => {
    const t = await open();
    t.clip.write = async () => (await Promise.resolve(), window.dispatchEvent(new Event("blur")), void (t.clip.text = "newer"));
    t.select(rect(0, 0));
    await t.key("x");
    await t.menuPaste();
    expect(t.pasted).toEqual(["Jan!J10=newer"]);
  });

  it("cells that cannot be read: said", async () => {
    for (const key of ["x", "c"]) {
      const t = await open();
      t.lost();
      t.select(rect(FAR, 0));
      await t.key(key);
      expect([t.mark(), t.clip.text, t.said()]).toEqual([null, "elsewhere", FAILED]);
      w!.unmount();
    }
  });
});
