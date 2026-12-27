// ⌘Z and ⇧⌘Z pressed while the file is taken for longer than a write waits: what they take back is not offered, and the
// keys behind them go where they go in a free file. Through the mounted editor with a fake host: `doc` is the file.
import { mount, type VueWrapper } from "@vue/test-utils";
import type { DisplayList } from "amba-office-render";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h, ref } from "vue";
import { bareDocumentPort, noHistory } from "../document/port.testkit";

const decoded = vi.hoisted(() => ({ lists: new Map<string, DisplayList>() }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: (bytes: Uint8Array) => decoded.lists.get(`${bytes[0]}`)! }));

import { blankCell, editTable, para, paras, tablesOf, type Doc, type Para } from "./cells.testkit";
import { provideWordPort, WordEditor, type WordHost, type WordPort } from "./index";
import type { DocxPasteRun, DocxRange, DocxTableEdit, DocxTypedPlace } from "./types";
import { CHAR_W, fakeContext, fakePlaced } from "./word.testkit";
import { linedPages } from "./wordLines.testkit";

// ─── The file ───

type Item = Para & { level?: number; bold?: boolean };
let doc: Doc;
let version = 1;
let files = 0;
let before = new Map<string, string>();
/** The file is taken until then; `agent`: by a writer the host knows of. */
let until = 0;
const agent = ref(false);
/** How long the host takes for each call, ms. */
let slow = 0;
const now = () => `${version}:100`;
const list = () => paras(doc) as Item[];
const texts = () => list().map((p) => p.text);
const looks = () => list().map((p) => (p.level === undefined ? "" : `${"-".repeat(p.level + 1)} `) + (p.bold ? `*${p.text}*` : p.text));

function serve() {
  const placed = fakePlaced(texts().map((t, i) => ({ x: 72, y: 72 + 18 * i, w: 400, lines: [t] })), [], now());
  decoded.lists.clear();
  placed.lists.forEach((l, i) => decoded.lists.set(`${i}`, l));
  const tables = doc.cells.length ? tablesOf(doc) : [];
  for (const f of placed.layout.fragments) {
    const c = tables[0]?.cells.find((c) => c.first <= f.paragraph && f.paragraph <= c.last);
    if (c) f.cell = { x: 72, y: 72 + 18 * c.first, w: 400, h: 18 * (c.last - c.first + 1) };
  }
  return { ...placed.layout, stories: [], tables, revisions: [] };
}
/** Paragraphs `from` to `to` become `lines`; false over the edge of a cell. */
function put(from: number, to: number, lines: string[]): boolean {
  const first = paras(doc)[from];
  const own = [doc.before, ...doc.cells.map((c) => c.ps), doc.after].find((l) => l.includes(first))!;
  const at = own.indexOf(first);
  if (at + to - from >= own.length) return false;
  own.splice(at, to - from + 1, ...lines.map((t, i) => (i ? { ...para(t), level: (first as Item).level } : { ...first, text: t })));
  return true;
}
const taken = () => Date.now() < until;
/** One write: `change` does it; false: the file says something else. */
function write(base: string, change: () => object | false) {
  if (taken()) throw { kind: "busy", message: "busy" };
  if (base !== now()) throw { kind: "conflict", message: "changed", currentVersion: now() };
  const was = JSON.stringify(doc);
  const more = change();
  if (!more) throw { kind: "conflict", message: "changed", currentVersion: now() };
  before.set(`r${++version}`, was);
  return { fileVersion: now(), revisionId: `r${version}`, ...more };
}

const api = {
  check: async (_p: string, _f: string, at: number, expected: string, base: string) => {
    if (taken()) throw { kind: "busy", message: "busy" };
    if (base !== now() || texts()[at] !== expected) throw { kind: "conflict", message: "changed", currentVersion: now() };
    return { fileVersion: base, paragraph: at, links: [] };
  },
  edit: async (_p: string, _f: string, at: number, expected: string, text: string, base: string) =>
    write(base, () => texts()[at] === expected && ((list()[at].text = text), { paragraph: at, previous: expected, text })),
  split: async (_p: string, _f: string, at: number, expected: string, k: number, base: string, _t: unknown, typed?: { text: string }) =>
    write(base, () => {
      const cps = Array.from(typed?.text ?? expected);
      const [first, second] = [cps.slice(0, k).join(""), cps.slice(k).join("")];
      return texts()[at] === expected && put(at, at, [first, second]) && { paragraph: at, first, second };
    }),
  range: async (_p: string, _f: string, r: DocxRange, base: string) =>
    write(base, () => {
      const text = r.fromText.slice(0, r.fromOffset) + r.toText.slice(r.toOffset);
      return texts()[r.from] === r.fromText && put(r.from, r.to, [text]) && { paragraph: r.from, text, junction: r.fromOffset };
    }),
  checkRange: async () => ({}),
  paste: async (_p: string, _f: string, r: DocxRange, lines: DocxPasteRun[][], base: string) =>
    write(base, () => {
      const to = lines.map((l) => l.map((run) => run.text).join(""));
      to[0] = r.fromText.slice(0, r.fromOffset) + to[0];
      to[to.length - 1] += r.toText.slice(r.toOffset);
      return texts()[r.from] === r.fromText && put(r.from, r.to, to) && { paragraph: r.from, paragraphs: to.length };
    }),
  format: async (_p: string, _f: string, r: DocxRange, change: { bold?: boolean }, base: string) => write(base, () => ((list()[r.from].bold = change.bold), {})),
  list: async (_p: string, _f: string, r: DocxRange, action: string, base: string) =>
    write(base, () => {
      for (const p of list().slice(r.from, r.to + 1)) p.level = (p.level ?? 0) + (action === "indent" ? 1 : -1);
      return {};
    }),
  table: async (_p: string, _f: string, e: DocxTableEdit, base: string) => write(base, () => editTable(doc, e) && { rows: 0, cols: 0 }),
  replace: async (_p: string, _f: string, _l: unknown, _t: string, base: string, _s: unknown, places: DocxTypedPlace[]) =>
    write(base, () => {
      if (places.some((x) => texts()[x.paragraph] !== x.expected)) return false;
      for (const x of [...places].sort((a, b) => b.paragraph - a.paragraph)) put(x.paragraph, x.paragraph, x.text.split("\n"));
      return { replaced: places.length };
    }),
  revert: async (_p: string, _f: string, id: string, base: string) => write(base, () => ((doc = JSON.parse(before.get(id)!) as Doc), {})),
  readDocxRunFormat: vi.fn(async (_p: string, _f: string, r: DocxRange) => {
    const p = list()[r.from];
    return { font: "Carlito", size: 11, bold: !!p?.bold, italic: false, underline: false, strike: false, color: "auto", highlight: "none", align: "left", line: 1, spaceBefore: 0, spaceAfter: 0, indentLeft: 0, style: "Normal", list: p?.level === undefined ? "none" : "bullet", listLevel: p?.level ?? null, styles: [], canBullet: true, canNumber: true };
  }),
};

function hostOf(): WordHost {
  const pages = { layout: vi.fn(async () => serve()), page: vi.fn(async (_p: string, _r: string, page: number) => new Uint8Array([page])) };
  const all = linedPages(pages, (b) => decoded.lists.get(`${b[0]}`), api) as unknown as Record<string, (...a: unknown[]) => Promise<never>>;
  const to = (name: string) => async (...a: unknown[]) => {
    if (slow) await new Promise((done) => setTimeout(done, slow));
    return all[name]("p", "a", ...a);
  };
  const layout = (markup?: boolean) => to("fetchDocxPageLayout")(markup);
  return {
    layout, firstPages: (_: number, markup?: boolean) => layout(markup), layoutUpdate: () => Promise.reject(new Error("no updates")),
    page: to("fetchDocxPage"), typedLines: to("fetchDocxTypedLines"), step: to("stepDocx"), runFormat: to("readDocxRunFormat"),
    checkParagraph: to("check"), editParagraph: to("edit"), splitParagraph: to("split"), format: to("format"), revert: to("revert"), list: to("list"),
    deleteRange: to("range"), checkRange: to("checkRange"), pasteParagraphs: to("paste"), editTable: to("table"), replaceText: to("replace"),
  } as unknown as WordHost;
}

// ─── The view ───

const tick = (ms = 0) => vi.advanceTimersByTimeAsync(ms);
let wrapper: VueWrapper | null = null;
const input = () => wrapper!.find("[data-testid='word-type-input']").element as HTMLTextAreaElement;
const kept = () => (wrapper!.find("[data-testid='word-held-text']").exists() ? wrapper!.find("[data-testid='word-held-text']").element.textContent : null);
const saveButton = () => wrapper!.find("[data-testid='word-held-save']");

async function open(file: Doc) {
  wrapper?.unmount();
  await tick(60_000);
  [doc, version, before, until, agent.value, slow] = [file, 1, new Map(), 0, false, 0];
  const host = hostOf();
  const bare = { ...bareDocumentPort(`cells ${++files}.docx`), useBusy: () => ({ busy: agent }) };
  const port = { ...bare, host: () => host, groupMenu: (items: unknown) => items, extras: () => ({ marksFor: () => [], menuItems: () => [], history: noHistory }) } as unknown as WordPort;
  wrapper = mount(defineComponent({ setup: () => (provideWordPort(port), () => h(WordEditor, {} as never)) }), { attachTo: document.body });
  await tick(1000);
}
async function click(line: number, index: number) {
  const s = (wrapper!.findComponent(WordEditor).vm as unknown as { scale: number }).scale;
  const el = wrapper!.find(".wpv-page[data-page='0']").element as HTMLElement;
  const r = el.getBoundingClientRect();
  el.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, cancelable: true, button: 0, clientX: r.left + (72 + index * CHAR_W + 1) * s, clientY: r.top + (72 + 18 * line + 9) * s }));
  window.dispatchEvent(new MouseEvent("pointerup"));
  await tick(50);
}
const down = (key: string, mods: KeyboardEventInit = {}) => void input().dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...mods }));
/** The keys by name; anything else is typed, letter by letter. */
const KEYS: Record<string, () => unknown> = {
  "⇥": () => down("Tab"), "⇧⇥": () => down("Tab", { shiftKey: true }), "⌘Z": () => down("z", { metaKey: true }), "⇧⌘Z": () => down("z", { metaKey: true, shiftKey: true }),
  "⌘B": () => down("b", { metaKey: true }), "⌫": () => down("Backspace"), "⏎": () => down("Enter"), "↓": () => down("ArrowDown"), "←": () => down("ArrowLeft"),
  pause: () => tick(1000), "click Ba": () => click(3, 1),
};
async function press(keys: string) {
  for (const k of keys.split(" ")) {
    if (KEYS[k]) await KEYS[k]();
    else for (const data of Array.from(k)) input().dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data, bubbles: true, cancelable: true }));
    await tick(200);
  }
}
const KINDS = ["agent", "busy"] as const;
type Kind = (typeof KINDS)[number];
function take(kind: Kind, ms: number) {
  until = Date.now() + ms;
  if (kind === "agent") agent.value = true;
  setTimeout(() => (agent.value = false), ms);
}
const HAI = (): Doc => ({ before: [para("Đầu")], cells: [["Một", "Hai"], ["Ba", "Bốn"]].flatMap((r, i) => r.map((t, j) => blankCell(i, j, t))), after: [para("Cuối")] });
const AS_IT_WAS = ["Đầu", "Một", "Hai", "Ba", "Bốn", "Cuối"];

/** `keys` behind the click at `at`, with the file taken for `ms` (0: free): what the file says at the end, and what was offered. */
async function run(keys: string, { kind = "busy" as Kind, ms = 40_000, at = [1, 1] as [number, number], file = HAI } = {}) {
  await open(file());
  await click(...at);
  await tick(1000);
  const was = looks();
  if (ms) take(kind, ms);
  await press(keys);
  await tick(33_000);
  const offered = kept();
  if (ms > 30_000) expect(looks()).toEqual(was);
  await tick(20_000);
  const save = saveButton().exists();
  if (save) await saveButton().trigger("click");
  await tick(20_000);
  return { offered, save, file: looks() };
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  const store: Record<string, string> = {};
  vi.stubGlobal("localStorage", { getItem: (k: string) => store[k] ?? null, setItem: (k: string, v: string) => void (store[k] = v), removeItem: (k: string) => void delete store[k] });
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

/** The file `AS_IT_WAS` with other cells. */
const cells = (...c: string[]) => ["Đầu", ...c, "Cuối"];

describe.each(KINDS)("⌘Z behind Tab in a table, the file taken for 40 s (%s)", (kind) => {
  it.each<[string, string, string[]]>([
    ["Z ⇥ ⌘Z W", "MWột", cells("MWột", "Hai", "Ba", "Bốn")],
    ["Z ⇧⇥ ⌘Z W", "MWột", cells("MWột", "Hai", "Ba", "Bốn")],
    ["Z ⇥ ⇥ ⌘Z W", "MWột", cells("MWột", "Hai", "Ba", "Bốn")],
    ["Z ⇥ ⌘Z ⌫", "ột", cells("ột", "Hai", "Ba", "Bốn")],
    ["Z ⇥ ⌘Z ⇧⌘Z", "MZột", cells("MZột", "Hai", "Ba", "Bốn")],
    ["Z ⇥ ⌘Z ⇧⌘Z W", "MZWột", cells("MZWột", "Hai", "Ba", "Bốn")],
    ["Z ⇥ Q ⌘Z", "MZột", cells("MZột", "Hai", "Ba", "Bốn")],
    ["Z ⇥ Q ⌘Z W", "MZột\nW", cells("MZột", "HaiW", "Ba", "Bốn")],
    ["Z ⇥ Q ⌘Z ⌘Z W", "MWột", cells("MWột", "Hai", "Ba", "Bốn")],
    ["Z ⇥ Q ⌘Z ⇧⌘Z W", "MZột\nQW", cells("MZột", "QW", "Ba", "Bốn")],
    ["Z ⇥ Q ⇥ ⌘Z W", "MZột\nW", cells("MZột", "HaiW", "Ba", "Bốn")],
    ["Z ⇥ A pause B ⌘Z W", "MZột\nAW", cells("MZột", "AW", "Ba", "Bốn")],
    ["Z pause Y ⇥ ⌘Z W", "MZWột", cells("MZWột", "Hai", "Ba", "Bốn")],
    ["Z ⇥ ⌘B ⌘Z", "MZột", cells("MZột", "Hai", "Ba", "Bốn")],
    ["Z ⇥ ⌘B ⌘Z ⌘Z W", "MWột", cells("MWột", "Hai", "Ba", "Bốn")],
  ])("%s", async (keys, offered, file) => {
    expect(await run(keys, { ms: 0 })).toMatchObject({ offered: null, file });
    expect(await run(keys, { kind })).toEqual({ offered, save: true, file });
  });

  it.each(["Z ⇥ ⌘Z", "Z ⇧⇥ ⌘Z", "Z ⇥ ⇥ ⌘Z", "Z ⇥ Q ⌘Z ⌘Z", "Z ⇥ ⌘Z ⌘Z", "Z ⇥ ⌘Z W ⌘Z"])("%s: all is taken back, nothing is offered", async (keys) => {
    expect(await run(keys, { kind })).toEqual({ offered: null, save: false, file: AS_IT_WAS });
  });

  it.each(["Z ⇥ ⌘Z W", "Z ⇥ ⌘Z ⇧⌘Z W", "Z ⇥ Q ⌘Z W"])("%s: held for 6 s it is as in a free file", async (keys) => {
    const free = await run(keys, { ms: 0 });
    expect(await run(keys, { kind, ms: 6000 })).toEqual(free);
  });

  it("the caret is where the letter was: typing goes on there once the file is free", async () => {
    await run("Z ⇥ ⌘Z", { kind });
    await press("W");
    await tick(5000);
    expect(texts()).toEqual(cells("MWột", "Hai", "Ba", "Bốn"));
  });

  it("⌘Z, then a letter in another cell: only that one is offered, to be copied", async () => {
    const { offered, file } = await run("Z ⇥ ⌘Z ⇥ W", { kind });
    expect(offered).toBe("W");
    expect(file).toEqual(AS_IT_WAS);
  });

  it("Tab in the last cell: ⌘Z takes back the row that was not added, and the text stays", async () => {
    expect(await run("Z ⇥ ⌘Z", { kind, at: [4, 1] })).toEqual({ offered: "BZốn", save: true, file: cells("Một", "Hai", "Ba", "BZốn") });
    expect((await run("Z ⇥ ⌘Z ⌘Z", { kind, at: [4, 1] })).offered).toBeNull();
  });

  // The row is not there: counted from the last cell, the next Tab would lead to a cell nobody meant.
  it("Tab in the last cell, ⇧Tab and a letter: it has no certain place and can only be copied", async () => {
    expect(await run("Z ⇥ ⇧⇥ Q", { kind, at: [4, 1] })).toEqual({ offered: "BZốn\nQ", save: false, file: AS_IT_WAS });
    expect((await run("Z ⇥ Q ⇥ ⌘Z", { kind, at: [4, 1] })).offered).toBe("BZốn");
    // The third Tab leads out of that row, into another one.
    expect((await run("Z ⇥ Q ⇥ ⇥ ⌘Z", { kind, at: [4, 1] })).offered).toBe("BZốn\nQ");
  });

  it.each(["Z ⇥ Q ⇧⌘Z ⌫", "Z ⇥ Q ⌘B ⌫"])("%s: the Backspace takes the letter before it, though a key between them did nothing", async (keys) => {
    expect((await run(keys, { kind })).offered).toBe("MZột");
  });

  it("⌘B at a caret with no word is no step: ⌘Z takes back the text before it", async () => {
    expect((await run("Z ⇥ Q ⌘B ⌘Z", { kind })).offered).toBe("MZột");
    expect((await run("Z ⇥ ↓ ⌘B ⌘Z", { kind })).offered).toBeNull();
  });

  it("⇧Tab in the first cell keeps the selection: typing replaces the text", async () => {
    expect((await run("Z ⇥ ⇧⇥ ⇧⇥ W", { kind })).offered).toBe("W");
  });

  it.each(["Z ↓ ⌘Z W", "Z ⏎ ⌘Z W", "Z ← ⌘Z W"])("%s: without a Tab it is the same", async (keys) => {
    expect(await run(keys, { kind })).toEqual({ offered: "MWột", save: true, file: cells("MWột", "Hai", "Ba", "Bốn") });
  });
});

describe.each(KINDS)("⌘Z behind Tab in a list item, the file taken for 40 s (%s)", (kind) => {
  const file = (): Doc => ({ before: [para("Đầu"), { ...para("Mục"), level: 1 } as Para], cells: [], after: [para("Cuối")] });
  const at: [number, number] = [1, 1];
  it("the level is taken back, the text stays; the next ⌘Z takes the text", async () => {
    expect(await run("Z ⇧⇥ ⌘Z", { ms: 0, at, file })).toMatchObject({ offered: null, file: ["Đầu", "-- MZục", "Cuối"] });
    expect(await run("Z ⇧⇥ ⌘Z", { kind, at, file })).toEqual({ offered: "MZục", save: true, file: ["Đầu", "-- MZục", "Cuối"] });
    expect(await run("Z ⇧⇥ ⌘Z ⌘Z", { kind, at, file })).toEqual({ offered: null, save: false, file: ["Đầu", "-- Mục", "Cuối"] });
  });
  it("a letter behind it is taken back alone", async () => {
    expect((await run("Z ⇧⇥ Q ⌘Z", { kind, at, file })).offered).toBe("MZục");
    expect((await run("⇧⇥ Q ⌘Z", { kind, at, file })).offered).toBeNull();
  });
});

describe.each(KINDS)("⌘Z behind an action that was not carried out (%s)", (kind) => {
  it.each(["⏎ ⇥ ⌘Z", "⌘B click Ba ⌘Z"])("%s: nothing the file had before is taken back", async (keys) => {
    await open(HAI());
    await click(4, 1);
    await press("X");
    await tick(3000);
    const was = looks();
    expect(was[4]).toBe("BXốn");
    await click(1, 1);
    await tick(1000);
    take(kind, 40_000);
    await press(keys);
    await tick(80_000);
    expect(looks()).toEqual(was);
  });
});

describe("keys right behind each other, and the editor goes away before they are written", () => {
  /** What the file says at the end. */
  async function fast(keys: string[], goes: boolean) {
    await open(HAI());
    await click(1, 1);
    await tick(1000);
    slow = 80;
    for (const k of keys) {
      if (KEYS[k]) void KEYS[k]();
      else input().dispatchEvent(new InputEvent("beforeinput", { inputType: "insertText", data: k, bubbles: true, cancelable: true }));
      await tick(5);
    }
    if (goes) {
      wrapper!.unmount();
      wrapper = null;
    }
    await tick(20_000);
    return looks();
  }

  it.each<[string, string[]]>([
    ["Z ⌘Z ↓ Q", cells("Một", "HQai", "Ba", "Bốn")],
    ["Z ⌘Z ↓ ⌫", cells("Một", "ai", "Ba", "Bốn")],
    ["Z ⌘Z ⇥ ← W", cells("Một", "WHai", "Ba", "Bốn")],
    ["Z ⌘B ↓ ↓ Q", cells("*MZột*", "Hai", "BaQ", "Bốn")],
  ])("%s: each key acts where it does in an editor that stays", async (keys, file) => {
    expect(await fast(keys.split(" "), false)).toEqual(file);
    expect(await fast(keys.split(" "), true)).toEqual(file);
  });
});
