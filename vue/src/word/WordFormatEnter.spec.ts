// Enter behind text typed after ⌘B: the new paragraph is on the page at once and has the format too, as behind text that
// had it before; text, format and split are written behind it in that order, and no key pressed meanwhile is lost. Through
// the mounted editor with a fake host: `disk` is the file, each letter with its format, and as in a file an empty paragraph
// made by a split has a mark like the letter before it.
import { mount, type VueWrapper } from "@vue/test-utils";
import type { DisplayList } from "amba-office-render";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h } from "vue";
import { bareDocumentPort, noHistory } from "../document/port.testkit";

const decoded = vi.hoisted(() => ({ lists: new Map<string, DisplayList>() }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: (bytes: Uint8Array) => decoded.lists.get(`${bytes[0]}`)! }));

import { provideWordPort, WordEditor, type WordHost, type WordPort, type WordTypedAsk } from "./index";
import { changedSpan } from "./textChange";
import type { Session } from "./typingSession";
import { CHAR_W, fakeContext, fakeDocument } from "./word.testkit";
import { linedPages } from "./wordLines.testkit";

const ipc = { layout: vi.fn(), page: vi.fn(), typed: vi.fn(), edit: vi.fn(), check: vi.fn(), split: vi.fn(), merge: vi.fn(), format: vi.fn(), revert: vi.fn(), read: vi.fn() };
type Api = Record<string, (...a: unknown[]) => Promise<never>>;

/** The host over `ipc`, whose functions get project and path first. */
function hostOf(): WordHost {
  const api = linedPages({ layout: ipc.layout, page: ipc.page, typed: ipc.typed }, (b) => decoded.lists.get(`${b[0]}`), {
    edit: ipc.edit, check: ipc.check, split: ipc.split, merge: ipc.merge, format: ipc.format, revert: ipc.revert, readDocxRunFormat: ipc.read,
  }) as unknown as Api;
  const layout = (markup?: boolean) => api.fetchDocxPageLayout("p", "a", markup);
  const to = (name: string) => (...a: unknown[]) => api[name]("p", "a", ...a);
  return {
    layout, firstPages: (_: number, markup?: boolean) => layout(markup), layoutUpdate: () => Promise.reject(new Error("no updates")),
    page: to("fetchDocxPage"), typedLines: to("fetchDocxTypedLines"), step: to("stepDocx"), runFormat: to("readDocxRunFormat"),
    checkParagraph: to("check"), editParagraph: to("edit"), splitParagraph: to("split"), mergeParagraphs: to("merge"), format: to("format"), revert: to("revert"),
  } as unknown as WordHost;
}

let files = 0;

// ─── The file ───

type Format = Record<string, unknown>;
interface Para {
  text: string;
  /** Of each letter. */
  as: Format[];
  /** Of the paragraph mark: what is typed into the empty paragraph is like it. */
  mark?: Format;
}
const plain = (text: string): Para => ({ text, as: Array.from(text, () => ({})) });
let disk: Para[] = [];
let version = 1;
let busy = false;
let before = new Map<string, Para[]>();
const now = () => `${version}:100`;
const copy = () => disk.map((p) => ({ text: p.text, mark: p.mark, as: p.as.map((f) => ({ ...f })) }));

/** Paragraph `n` with its formatted parts in brackets: `A [bold b]c`. */
function shown(n: number): string {
  const name = (f: Format) => Object.keys(f).filter((k) => f[k]).sort().map((k) => (f[k] === true ? k : `${k}=${f[k]}`)).join("+");
  let [out, open] = ["", ""];
  Array.from(disk[n].text).forEach((c, i) => {
    const is = name(disk[n].as[i]);
    if (is !== open) out += (open ? "]" : "") + (is ? `[${is} ` : "");
    open = is;
    out += c;
  });
  return out + (open ? "]" : "");
}
/** The next layout and pages are the file's. */
function serve() {
  const doc = fakeDocument(disk.map(({ text }) => ({ text })), now());
  decoded.lists.clear();
  doc.lists.forEach((l, i) => decoded.lists.set(`${i}`, l));
  return doc.layout;
}
/** One write: refused where the page was behind; `change` is what it does. */
function write(base: string, at: number, expected: string, change: () => void) {
  if (busy) throw { kind: "busy", message: "busy" };
  if (base !== now() || disk[at]?.text !== expected) throw { kind: "conflict", message: "changed", currentVersion: now() };
  const was = copy();
  change();
  before.set(`r${++version}`, was);
  return { fileVersion: now(), revisionId: `r${version}` };
}
/** `text` in the place of `p`'s: new letters are as the one before them. */
function reworded(p: Para, text: string): Para {
  const { from, to, oldTo } = changedSpan(p.text, text, -1);
  const like = p.as[from - 1] ?? p.as[from] ?? p.mark ?? {};
  return { text, mark: p.mark, as: [...p.as.slice(0, from), ...Array.from({ length: to - from }, () => ({ ...like })), ...p.as.slice(oldTo)] };
}

const tick = (ms = 0) => vi.advanceTimersByTimeAsync(ms);
const rest = () => tick(3000);

// ─── The view ───

interface Vm {
  scale: number;
  editor: { notice: { value: { text: string } | null } };
  typing: { session: { value: Session | null } };
}
let wrapper: VueWrapper | null = null;
const vm = () => wrapper!.findComponent(WordEditor).vm as unknown as Vm;
const input = () => wrapper!.find("[data-testid='word-type-input']").element as HTMLTextAreaElement;

async function open() {
  const host = hostOf();
  const bare = bareDocumentPort(`report ${++files}.docx`);
  let typing: Parameters<typeof bare.closing.typedBy>[0] | null = null;
  const closing = { ...bare.closing, typedBy: (t: typeof typing) => void (typing = t), leaving: () => typing?.leaving() ?? null };
  const port = { ...bare, closing, host: () => host, groupMenu: (items: unknown) => items, extras: () => ({ marksFor: () => [], menuItems: () => [], history: noHistory }) } as unknown as WordPort;
  wrapper = mount(defineComponent({ setup: () => (provideWordPort(port), () => h(WordEditor)) }), { attachTo: document.body });
  await tick(200);
}
async function click(line: number, index: number) {
  const s = vm().scale;
  const el = wrapper!.find(".wpv-page[data-page='0']").element as HTMLElement;
  const r = el.getBoundingClientRect();
  el.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, cancelable: true, button: 0, clientX: r.left + (72 + index * CHAR_W + 1) * s, clientY: r.top + (72 + 18 * line + 9) * s }));
  window.dispatchEvent(new MouseEvent("pointerup"));
  await tick(150);
}
let pace = 130;
async function type(text: string) {
  for (const ch of Array.from(text)) {
    input().dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data: ch, bubbles: true, cancelable: true }));
    await tick(pace);
  }
}
async function key(k: string, mods: KeyboardEventInit = {}) {
  input().dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...mods }));
  await tick(pace);
}
const cmd = (k: string) => key(k, { metaKey: true });

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
  for (const f of [...Object.values(ipc)]) f.mockReset();
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  disk = ["Phần 1", "Doanh thu ", "Đoạn cuối"].map(plain);
  [version, busy, pace] = [1, false, 130];
  before = new Map();
  const store: Record<string, string> = {};
  vi.stubGlobal("localStorage", { store, getItem: (k: string) => store[k] ?? null, setItem: (k: string, v: string) => void (store[k] = v), removeItem: (k: string) => void delete store[k] });
  ipc.layout.mockImplementation(async () => serve());
  ipc.page.mockImplementation(async (_p: string, _r: string, page: number) => new Uint8Array([page]));
  ipc.check.mockImplementation(async (_p: string, _f: string, at: number, expected: string, base: string) => {
    if (base !== now() || disk[at]?.text !== expected) throw { kind: "conflict", message: "changed", currentVersion: now() };
    return { fileVersion: base, paragraph: at, links: [] };
  });
  ipc.edit.mockImplementation(async (_p: string, _f: string, at: number, expected: string, text: string, base: string) => ({
    ...write(base, at, expected, () => (disk[at] = reworded(disk[at], text))), paragraph: at, previous: expected, text,
  }));
  ipc.split.mockImplementation(async (_p: string, _f: string, at: number, expected: string, k: number, base: string, _t: unknown, more?: { text: string }) => {
    let [first, second] = ["", ""];
    const done = write(base, at, expected, () => {
      const p = more ? reworded(disk[at], more.text) : disk[at];
      const cps = Array.from(p.text);
      [first, second] = [cps.slice(0, k).join(""), cps.slice(k).join("")];
      disk.splice(at, 1, { text: first, as: p.as.slice(0, k), mark: p.mark }, { text: second, as: p.as.slice(k), mark: second ? p.mark : { ...(p.as[k - 1] ?? p.mark) } });
    });
    return { ...done, paragraph: at, first, second };
  });
  ipc.format.mockImplementation(async (_p: string, _f: string, r: { from: number; fromText: string; fromOffset: number; to: number; toOffset: number }, change: Format, base: string) =>
    write(base, r.from, r.fromText, () => {
      for (let i = r.fromOffset; i < r.toOffset; i++) Object.assign(disk[r.from].as[i], change);
    }));
  ipc.merge.mockImplementation(async (_p: string, _f: string, at: number, expected: string, next: string, base: string) => {
    if (disk[at + 1]?.text !== next) throw { kind: "conflict", message: "changed", currentVersion: now() };
    const done = write(base, at, expected, () => disk.splice(at, 2, { text: expected + next, as: [...disk[at].as, ...disk[at + 1].as], mark: disk[at].mark }));
    return { ...done, paragraph: at, text: expected + next, junction: Array.from(expected).length };
  });
  ipc.revert.mockImplementation(async (_p: string, _f: string, id: string, base: string) => {
    const was = before.get(id)!;
    return write(base, 0, disk[0].text, () => (disk = was));
  });
  ipc.read.mockImplementation(async (_p: string, _f: string, r: { from: number; fromOffset: number; toOffset: number }) => {
    const f = disk[r.from]?.as[Math.max(0, r.fromOffset - (r.fromOffset === r.toOffset ? 1 : 0))] ?? {};
    return { font: "Carlito", size: 11, bold: !!f.bold, italic: !!f.italic, underline: false, strike: false, color: "auto", highlight: "none", align: "left", line: 1, spaceBefore: 0, spaceAfter: 0, indentLeft: 0, style: "Normal", list: "none", listLevel: null, styles: [], canBullet: true, canNumber: true };
  });
  const ctx = fakeContext();
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(() => ctx.ctx as never);
  vi.stubGlobal("requestAnimationFrame", (fn: FrameRequestCallback) => (fn(0), 1));
});
afterEach(async () => {
  wrapper?.unmount();
  wrapper = null;
  await tick(60_000);
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const slow = (ms: number) => {
  for (const f of [ipc.edit, ipc.format, ipc.split]) {
    const now = f.getMockImplementation()!;
    f.mockImplementation(async (...a: unknown[]) => (await new Promise((r) => setTimeout(r, ms)), now(...a)));
  }
};
const all = () => disk.map((_, i) => shown(i));

describe("Word page view: Enter behind text typed under a format", () => {
  beforeEach(async () => {
    await open();
    await click(1, 10);
  });

  it.each([0, 40, 130, 300, 900])("⌘B, a word, Enter, a word: both are bold, keys %i ms apart", async (ms) => {
    pace = ms;
    await cmd("b");
    await type("mot");
    await key("Enter");
    await type("hai ba");
    await rest();
    expect(all()).toEqual(["Phần 1", "Doanh thu [bold mot]", "[bold hai ba]", "Đoạn cuối"]);
  });

  it.each([0, 130])("while each write takes long, keys %i ms apart", async (ms) => {
    slow(700);
    pace = ms;
    await cmd("b");
    await type("mot");
    await key("Enter");
    await type("hai");
    await key("Enter");
    await type("ba");
    await tick(12_000);
    expect(all()).toEqual(["Phần 1", "Doanh thu [bold mot]", "[bold hai]", "[bold ba]", "Đoạn cuối"]);
  });

  it("⌘B off in the new paragraph", async () => {
    await cmd("b");
    await type("mot");
    await key("Enter");
    await type("hai");
    await cmd("b");
    await type(" ba");
    await rest();
    expect(all().slice(1, 3)).toEqual(["Doanh thu [bold mot]", "[bold hai] ba"]);
  });

  it("⌘B off before Enter: the new paragraph is plain", async () => {
    await cmd("b");
    await type("mot");
    await cmd("b");
    await type(" hai");
    await key("Enter");
    await type("ba");
    await rest();
    expect(all().slice(1, 3)).toEqual(["Doanh thu [bold mot] hai", "ba"]);
  });

  it("⌘Z takes the steps back one by one", async () => {
    await cmd("b");
    await type("mot");
    await key("Enter");
    await type("hai");
    await rest();
    const seen = [];
    for (let i = 0; i < 6 && disk[1].text !== "Doanh thu "; i++) {
      await cmd("z");
      await tick(300);
      seen.push(all().slice(1, -1));
    }
    expect(seen[seen.length - 1]).toEqual(["Doanh thu "]);
    expect(seen).toContainEqual(["Doanh thu [bold mot]"]);
  });

  it("the file is busy meanwhile: every key is there after it", async () => {
    await cmd("b");
    await type("mot");
    busy = true;
    await key("Enter");
    await type("hai");
    await tick(1000);
    busy = false;
    await tick(15_000);
    expect(all()).toEqual(["Phần 1", "Doanh thu [bold mot]", "[bold hai]", "Đoạn cuối"]);
  });

  it("the format is refused: said, and Enter and the text are written all the same", async () => {
    ipc.format.mockRejectedValue({ kind: "refused", reason: "unsupported", message: "", detail: "" });
    await cmd("b");
    await type("mot");
    await key("Enter");
    await type("hai");
    await rest();
    expect(all()).toEqual(["Phần 1", "Doanh thu mot", "hai", "Đoạn cuối"]);
  });

  it.each([0, 130])("⌘B, Enter, a word: the word is bold, keys %i ms apart", async (ms) => {
    pace = ms;
    await cmd("b");
    await key("Enter");
    await key("Enter");
    await type("hai");
    await cmd("b");
    await type(" ba");
    await rest();
    expect(all()).toEqual(["Phần 1", "Doanh thu ", "", "[bold hai] ba", "Đoạn cuối"]);
  });

  it("⌘B, Enter before a word that is there: only what is typed is bold", async () => {
    await click(2, 5);
    await cmd("b");
    await key("Enter");
    await type("mot");
    await rest();
    expect(all().slice(2)).toEqual(["Đoạn ", "[bold mot]cuối"]);
  });

  it("⌘B, Enter while the file is busy: every key is there after it", async () => {
    await cmd("b");
    busy = true;
    await key("Enter");
    await type("hai");
    await tick(1000);
    busy = false;
    await tick(15_000);
    expect(all()).toEqual(["Phần 1", "Doanh thu ", "[bold hai]", "Đoạn cuối"]);
  });

  it.each([0, 20, 130, 300])("closed %i ms after the last letter: the letters have the format", async (ms) => {
    pace = 0;
    await cmd("b");
    await type("mot");
    await tick(ms);
    wrapper!.unmount();
    wrapper = null;
    await tick(5000);
    expect(shown(1)).toBe("Doanh thu [bold mot]");
    expect(ipc.format).toHaveBeenCalledTimes(1);
  });

  it("closed while the file is busy: the letters are written once it is free", async () => {
    await cmd("b");
    await type("mot");
    busy = true;
    wrapper!.unmount();
    wrapper = null;
    await tick(1000);
    busy = false;
    await tick(15_000);
    expect(disk[1].text).toBe("Doanh thu mot");
  });

  // As without a format: Enter takes the place of what is selected.
  it.each([
    ["one of the letters", 0, 1, "Doanh thu [bold mo]"],
    ["one of the letters, once the format is written", 900, 1, "Doanh thu [bold mo]"],
    ["all of them", 0, 3, "Doanh thu "],
    ["all of them and one before", 0, 4, "Doanh thu"],
  ])("Enter over a selection: %s", async (_, wait, letters, first) => {
    pace = 0;
    await cmd("b");
    await type("mot");
    await tick(wait);
    for (let i = 0; i < letters; i++) await key("ArrowLeft", { shiftKey: true });
    await key("Enter");
    await type("hai");
    await tick(20_000);
    expect([shown(1), disk[2].text, disk.length]).toEqual([first, "hai", 4]);
  });

  it.each([0, 1000])("Enter over a selection while the file is busy for %i ms", async (ms) => {
    pace = 0;
    await cmd("b");
    await type("mot");
    busy = true;
    await key("ArrowLeft", { shiftKey: true });
    await key("Enter");
    await type("hai");
    await tick(ms);
    busy = false;
    await tick(20_000);
    expect(disk.map((p) => p.text)).toEqual(["Phần 1", "Doanh thu mo", "hai", "Đoạn cuối"]);
  });

  it("no format waits: Enter and the text before it are one write still", async () => {
    await type("mot");
    await key("Enter");
    await type("hai");
    await rest();
    expect(ipc.format).not.toHaveBeenCalled();
    expect(all().slice(1, 3)).toEqual(["Doanh thu mot", "hai"]);
  });

  // ─── The page before the file ───

  /** Holds the answers of `f` back until `go`. */
  function held(f: (typeof ipc)["edit"]) {
    const real = f.getMockImplementation()!;
    let go = () => {};
    const gate = new Promise<void>((r) => (go = r));
    f.mockImplementation(async (...a: unknown[]) => (await gate, real(...a)));
    return go;
  }
  /** Before the next call of `f` reaches the file, `change` does. */
  function first(f: (typeof ipc)["edit"], change: () => unknown) {
    const real = f.getMockImplementation()!;
    f.mockImplementationOnce(async (...a: unknown[]) => (change(), real(...a)));
  }
  /** Another writer's version of the file. */
  const foreign = (change = () => {}) => () => (change(), void version++);
  const session = () => vm().typing.session.value;
  const asked = () => ipc.typed.mock.calls.map((c) => c[0] as WordTypedAsk);
  const owed = () => (session()?.held ? session()!.text : null);
  async function boldWord() {
    pace = 0;
    await cmd("b");
    await type("mot");
  }

  it("the new paragraph takes letters before the file has answered anything, drawn as they will be", async () => {
    await boldWord();
    const go = held(ipc.edit);
    await key("Enter");
    expect(session()).toMatchObject({ paragraph: 2, text: "", owned: true });
    await type("hai");
    await tick(500);
    expect(session()).toMatchObject({ paragraph: 2, text: "hai" });
    expect([ipc.format.mock.calls.length, ipc.split.mock.calls.length, disk.length]).toEqual([0, 0, 3]);
    // "mot" and what is typed behind it.
    const ask = asked()[asked().length - 1];
    expect(ask).toMatchObject({ expected: ["Doanh thu "], texts: ["Doanh thu mot", "hai"], format: { range: { text: 0, start: 10, end: 16 }, change: { bold: true } } });
    go();
    await rest();
    expect(all()).toEqual(["Phần 1", "Doanh thu [bold mot]", "[bold hai]", "Đoạn cuối"]);
  });

  it("text, format and split are one write each, and the pages are laid out once behind them", async () => {
    await boldWord();
    const before = ipc.layout.mock.calls.length;
    const order: string[] = [];
    for (const k of ["edit", "format", "split"] as const) {
      const real = ipc[k].getMockImplementation()!;
      ipc[k].mockImplementation(async (...a: unknown[]) => (order.push(k), real(...a)));
    }
    await key("Enter");
    await rest();
    expect(order).toEqual(["edit", "format", "split"]);
    expect(ipc.layout.mock.calls.length - before).toBe(1);
  });

  it("Enter inside the letters, and before text that is there: only what will be like them is drawn so", async () => {
    await click(2, 5);
    await boldWord();
    const go = held(ipc.edit);
    await key("Enter");
    await type("hai");
    expect(asked()[asked().length - 1]).toMatchObject({ texts: ["Đoạn mot", "haicuối"], format: { range: { text: 0, start: 5, end: 8 } } });
    go();
    await rest();
    expect(shown(2)).toBe("Đoạn [bold mot]");
    expect(shown(3)).not.toContain("bold");
  });

  // ─── Undo ───

  /** The file after each ⌘Z. */
  async function takenBack() {
    const seen = [];
    for (let i = 0; i < 6; i++) {
      await cmd("z");
      await tick(600);
      seen.push(all().slice(1, -1));
    }
    return seen;
  }

  it("the undo steps are those of keys pressed one after the other, and redo makes them again", async () => {
    await boldWord();
    await key("Enter");
    await rest();
    expect(await takenBack()).toEqual([["Doanh thu [bold mot]"], ["Doanh thu mot"], ["Doanh thu "], ["Doanh thu "], ["Doanh thu "], ["Doanh thu "]]);
    for (let i = 0; i < 3; i++) (await key("z", { metaKey: true, shiftKey: true }), await tick(600));
    expect(all().slice(1, -1)).toEqual(["Doanh thu [bold mot]", ""]);
  });

  it.each([0, 60, 150, 250, 400])("⌘Z %i ms after Enter, while the writes are under way", async (ms) => {
    slow(100);
    await boldWord();
    await key("Enter");
    await tick(ms);
    await cmd("z");
    await tick(3000);
    expect(all().slice(1, -1)).toEqual(["Doanh thu [bold mot]"]);
    await cmd("z");
    await tick(3000);
    expect(all().slice(1, -1)).toEqual(["Doanh thu mot"]);
  });

  // ─── Refused ───

  const WRITES = ["edit", "format", "split"] as const;
  const FILE = { edit: "Doanh thu ", format: "Doanh thu mot", split: "Doanh thu [bold mot]" };

  it.each(WRITES)("someone else changes the file before %s is written: a conflict, and nothing of ours comes after it", async (k) => {
    slow(50);
    await boldWord();
    first(ipc[k], foreign(() => (disk[0] = plain("Phần 1 mới"))));
    await key("Enter");
    await type("hai");
    await rest();
    expect(all()).toEqual(["Phần 1 mới", FILE[k], "Đoạn cuối"]);
    expect(owed()).toBe("Doanh thu mot\nhai");
  });

  it.each(WRITES)("someone else writes the same text again before %s: no more is written either", async (k) => {
    slow(50);
    await boldWord();
    first(ipc[k], foreign());
    await key("Enter");
    await type("hai");
    await rest();
    expect(all()).toEqual(["Phần 1", FILE[k], "Đoạn cuối"]);
    expect(owed()).toBe("Doanh thu mot\nhai");
  });

  it.each(["format", "split"] as const)("a conflict at %s with no letter behind Enter: the page shows no paragraph the file does not have", async (k) => {
    slow(50);
    await boldWord();
    first(ipc[k], foreign());
    await key("Enter");
    await rest();
    expect(all()).toEqual(["Phần 1", FILE[k], "Đoạn cuối"]);
    expect(owed()).toBeNull();
    expect(session()?.paragraph ?? 1).toBe(1);
    expect(session()?.text ?? disk[1].text).toBe("Doanh thu mot");
  });

  it.each(WRITES)("the file cannot be written at %s: every letter is kept", async (k) => {
    slow(50);
    await boldWord();
    ipc[k].mockRejectedValue({ kind: "io", message: "no room" });
    await key("Enter");
    await type("hai");
    await rest();
    expect(owed()).toBe("Doanh thu mot\nhai");
    expect(all().length).toBe(3);
  });

  it.each(WRITES)("the file is busy at %s: all is written once it is free", async (k) => {
    slow(50);
    await boldWord();
    first(ipc[k], () => (busy = true));
    await key("Enter");
    await type("hai");
    await tick(1000);
    expect(all()).toEqual(["Phần 1", FILE[k], "Đoạn cuối"]);
    busy = false;
    await tick(15_000);
    expect(all()).toEqual(["Phần 1", "Doanh thu [bold mot]", "[bold hai]", "Đoạn cuối"]);
  });

  it("behind plain text the same is kept", async () => {
    slow(50);
    pace = 0;
    await type("mot");
    first(ipc.split, foreign());
    await key("Enter");
    await type("hai");
    await rest();
    expect(all()).toEqual(["Phần 1", "Doanh thu ", "Đoạn cuối"]);
    expect(owed()).toBe("Doanh thu mot\nhai");
  });

  it("the split is refused for good: the caret is behind the letters again", async () => {
    ipc.split.mockRejectedValue({ kind: "refused", reason: "unsupported", message: "", detail: "" });
    await boldWord();
    await key("Enter");
    await rest();
    expect(all()).toEqual(["Phần 1", "Doanh thu [bold mot]", "Đoạn cuối"]);
    await type("x");
    await rest();
    expect(disk[1].text).toBe("Doanh thu motx");
  });

  it.each([0, 60, 200])("Backspace %i ms after Enter takes it back", async (ms) => {
    slow(50);
    await boldWord();
    await key("Enter");
    await tick(ms);
    await key("Backspace");
    await type("x");
    await tick(5000);
    expect(all()).toEqual(["Phần 1", "Doanh thu [bold motx]", "Đoạn cuối"]);
  });

  it.each([0, 60, 200])("closed %i ms after Enter and a word: all of it is written", async (ms) => {
    slow(50);
    await boldWord();
    await key("Enter");
    await type("hai");
    await tick(ms);
    wrapper!.unmount();
    wrapper = null;
    await tick(5000);
    expect(all()).toEqual(["Phần 1", "Doanh thu [bold mot]", "[bold hai]", "Đoạn cuối"]);
  });
});
