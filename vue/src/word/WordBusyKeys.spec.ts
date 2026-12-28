// A key pressed while the file is being written is kept and goes on when that is done, in the order of the keys: formats,
// lists, Tab, Enter, delete, paste, undo. Both ways a file is busy: `agent`, another writer the host knows of, and `busy`,
// a write answered "busy". Through the mounted editor with a fake host: `disk` is the file, each letter with its format.
import { mount, type VueWrapper } from "@vue/test-utils";
import type { DisplayList } from "amba-office-render";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { defineComponent, h, ref } from "vue";
import { bareDocumentPort, noHistory } from "../document/port.testkit";

const decoded = vi.hoisted(() => ({ lists: new Map<string, DisplayList>() }));
vi.mock("amba-office-render", async (orig) => ({ ...(await orig<typeof import("amba-office-render")>()), decodeDisplayList: (bytes: Uint8Array) => decoded.lists.get(`${bytes[0]}`)! }));

import { provideWordPort, WordEditor, type WordHost, type WordPort } from "./index";
import { changedSpan } from "./textChange";
import type { Session } from "./typingSession";
import { CHAR_W, fakeContext, fakeDocument } from "./word.testkit";
import { linedPages } from "./wordLines.testkit";

const ipc = { layout: vi.fn(), page: vi.fn(), typed: vi.fn(), edit: vi.fn(), check: vi.fn(), split: vi.fn(), merge: vi.fn(), format: vi.fn(), revert: vi.fn(), read: vi.fn(), list: vi.fn(), range: vi.fn(), checkRange: vi.fn(), paste: vi.fn(), pageBreak: vi.fn() };
type Api = Record<string, (...a: unknown[]) => Promise<never>>;

/** The host over `ipc`, whose functions get project and path first. */
function hostOf(): WordHost {
  const api = linedPages({ layout: ipc.layout, page: ipc.page, typed: ipc.typed }, (b) => decoded.lists.get(`${b[0]}`), {
    edit: ipc.edit, check: ipc.check, split: ipc.split, merge: ipc.merge, format: ipc.format, revert: ipc.revert, readDocxRunFormat: ipc.read, list: ipc.list, range: ipc.range, checkRange: ipc.checkRange, paste: ipc.paste, pageBreak: ipc.pageBreak,
  }) as unknown as Api;
  const layout = (markup?: boolean) => api.fetchDocxPageLayout("p", "a", markup);
  const to = (name: string) => (...a: unknown[]) => api[name]("p", "a", ...a);
  return {
    layout, firstPages: (_: number, markup?: boolean) => layout(markup), layoutUpdate: () => Promise.reject(new Error("no updates")),
    page: to("fetchDocxPage"), typedLines: to("fetchDocxTypedLines"), step: to("stepDocx"), runFormat: to("readDocxRunFormat"),
    checkParagraph: to("check"), editParagraph: to("edit"), splitParagraph: to("split"), mergeParagraphs: to("merge"), format: to("format"), revert: to("revert"),
    list: to("list"), deleteRange: to("range"), checkRange: to("checkRange"), pasteParagraphs: to("paste"), insertPageBreak: to("pageBreak"),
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
  /** Its list level; none: no list. */
  level?: number;
}
const plain = (text: string): Para => ({ text, as: Array.from(text, () => ({})) });
let disk: Para[] = [];
let version = 1;
let busy = false;
/** The host says that another writer has the file. */
const agent = ref(false);
let before = new Map<string, Para[]>();
const now = () => `${version}:100`;
const copy = () => disk.map((p) => ({ text: p.text, mark: p.mark, level: p.level, as: p.as.map((f) => ({ ...f })) }));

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
  if (busy || agent.value) throw { kind: "busy", message: "busy" };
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
  return { ...p, text, as: [...p.as.slice(0, from), ...Array.from({ length: to - from }, () => ({ ...like })), ...p.as.slice(oldTo)] };
}

const tick = (ms = 0) => vi.advanceTimersByTimeAsync(ms);

// ─── The view ───

interface Vm {
  scale: number;
  editor: { notice: { value: { text: string } | null } };
  typing: { session: { value: Session | null } };
}
let locked = false;
const kept = new Map<string, string>();
let wrapper: VueWrapper | null = null;
const vm = () => wrapper!.findComponent(WordEditor).vm as unknown as Vm;
const input = () => wrapper!.find("[data-testid='word-type-input']").element as HTMLTextAreaElement;

async function open() {
  const host = hostOf();
  const bare = { ...bareDocumentPort(`report ${++files}.docx`), useBusy: () => ({ busy: agent }), setting: { load: (k: string) => kept.get(k) ?? null, save: (k: string, v: string) => void kept.set(k, v) } };
  let typing: Parameters<typeof bare.closing.typedBy>[0] | null = null;
  const closing = { ...bare.closing, typedBy: (t: typeof typing) => void (typing = t), leaving: () => typing?.leaving() ?? null };
  const port = { ...bare, closing, host: () => host, groupMenu: (items: unknown) => items, extras: () => ({ marksFor: () => [], menuItems: () => [], history: noHistory }) } as unknown as WordPort;
  wrapper = mount(defineComponent({ setup: () => (provideWordPort(port), () => h(WordEditor, { readOnly: locked } as never)) }), { attachTo: document.body });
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
  [version, busy, agent.value, locked, pace] = [1, false, false, false, 0];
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
      if (change.list) disk[r.from].level = change.list === "none" ? undefined : 0;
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
  ipc.list.mockImplementation(async (_p: string, _f: string, r: { from: number; fromText: string; to: number }, action: string, base: string) =>
    write(base, r.from, r.fromText, () => {
      for (const p of disk.slice(r.from, r.to + 1)) p.level = action === "indent" ? (p.level ?? 0) + 1 : action === "outdent" ? (p.level ?? 1) - 1 : action === "clear" ? undefined : 0;
    }));
  type Span = { from: number; fromText: string; fromOffset: number; to: number; toOffset: number };
  const cut = (r: Span, lines: string[]) => {
    const [a, b] = [disk[r.from], disk[r.to]];
    const made = lines.map(plain);
    const [head, tail] = [Array.from(a.text).slice(0, r.fromOffset).join(""), Array.from(b.text).slice(r.toOffset).join("")];
    made[0] = { ...a, text: head + made[0].text, as: [...a.as.slice(0, r.fromOffset), ...made[0].as] };
    const last = made[made.length - 1];
    made[made.length - 1] = { ...last, text: last.text + tail, as: [...last.as, ...b.as.slice(r.toOffset)] };
    disk.splice(r.from, r.to - r.from + 1, ...made);
  };
  ipc.pageBreak.mockImplementation(async (_p: string, _f: string, at: number, expected: string, offset: number, base: string) => ({
    ...write(base, at, expected, () => cut({ from: at, fromText: expected, fromOffset: offset, to: at, toOffset: offset }, ["", ""])), caretParagraph: at + 1,
  }));
  ipc.checkRange.mockResolvedValue({});
  ipc.range.mockImplementation(async (_p: string, _f: string, r: Span, base: string) => {
    const done = write(base, r.from, r.fromText, () => cut(r, [""]));
    return { ...done, paragraph: r.from, text: disk[r.from].text, junction: r.fromOffset };
  });
  ipc.paste.mockImplementation(async (_p: string, _f: string, r: Span, lines: { text: string }[][], base: string) => ({
    ...write(base, r.from, r.fromText, () => cut(r, lines.map((l) => l.map((t) => t.text).join("")))), paragraphs: lines.length,
  }));
  ipc.read.mockImplementation(async (_p: string, _f: string, r: { from: number; fromOffset: number; toOffset: number }) => {
    const f = disk[r.from]?.as[Math.max(0, r.fromOffset - (r.fromOffset === r.toOffset ? 1 : 0))] ?? {};
    return { font: "Carlito", size: 11, bold: !!f.bold, italic: !!f.italic, underline: false, strike: false, color: "auto", highlight: "none", align: "left", line: 1, spaceBefore: 0, spaceAfter: 0, indentLeft: 0, style: "Normal", list: disk[r.from]?.level === undefined ? "none" : "bullet", listLevel: disk[r.from]?.level ?? null, styles: [], canBullet: true, canNumber: true };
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


const all = () => disk.map((p, i) => (p.level === undefined ? "" : `${"-".repeat(p.level + 1)} `) + shown(i));
const undo = () => cmd("z");
const redo = () => key("z", { metaKey: true, shiftKey: true });
/** Selects `n` letters from `index` of `line`. */
async function select(line: number, index: number, n: number) {
  await click(line, index);
  for (let i = 0; i < n; i++) await key("ArrowRight", { shiftKey: true });
}
function paste(text: string) {
  const e = new Event("paste", { bubbles: true, cancelable: true });
  Object.assign(e, { clipboardData: { getData: (t: string) => (t === "text/plain" ? text : ""), items: [], files: [], types: ["text/plain"] } });
  input().dispatchEvent(e);
  return tick(pace);
}
const line = () => wrapper!.find("[data-testid='word-agent-wait']");
const notice = () => vm().editor.notice.value?.text ?? null;
const taken = { agent: () => (agent.value = true), busy: () => (busy = true) };
const free = () => void ([busy, agent.value] = [false, false]);
const KINDS = ["agent", "busy"] as const;

describe.each(KINDS)("Word page view: keys while the file is being written (%s)", (kind) => {
  const take = () => taken[kind]();
  /** The keys of `job` while the file is taken, which is free again `ms` later. */
  async function during(job: () => Promise<unknown>, ms = 1500) {
    take();
    await job();
    await tick(ms);
    const was = all();
    free();
    await tick(15_000);
    return was;
  }

  beforeEach(() => open());

  it("\u2318B over a word, then letters over it", async () => {
    await select(1, 0, 5);
    const was = await during(async () => (await cmd("b"), await key("ArrowRight"), await type("xy")));
    expect(was).toEqual(["Phần 1", "Doanh thu ", "Đoạn cuối"]);
    expect(all()[1]).toBe("[bold Doanhxy] thu ");
    expect(notice()).toBeNull();
  });

  it("\u2318B and \u2318I over a word: both, one undo step each", async () => {
    await select(1, 0, 5);
    await during(async () => (await cmd("b"), await cmd("i")));
    expect(all()[1]).toBe("[bold+italic Doanh] thu ");
    await undo();
    await tick(1000);
    expect(all()[1]).toBe("[bold Doanh] thu ");
    await undo();
    await tick(1000);
    expect(all()[1]).toBe("Doanh thu ");
  });

  it("letters, \u2318B, letters, Enter, letters: each as it was typed", async () => {
    await click(1, 10);
    await during(async () => {
      await type("a");
      await cmd("b");
      await type("mot");
      await key("Enter");
      await type("hai");
    });
    expect(all()).toEqual(["Phần 1", "Doanh thu a[bold mot]", "[bold hai]", "Đoạn cuối"]);
  });

  it("a list button, then letters", async () => {
    await click(1, 10);
    await during(async () => ((vm() as unknown as { fmt: { run: (id: string) => Promise<boolean> } }).fmt.run("bullets"), await tick(), await type("x")));
    expect(all()).toEqual(["Phần 1", "- Doanh thu x", "Đoạn cuối"]);
  });

  it("Tab and \u21e7Tab in a list, then letters", async () => {
    disk[1].level = 0;
    await click(1, 0);
    await tick(1000);
    await during(async () => (await key("Tab"), await key("Tab"), await key("Tab", { shiftKey: true }), await type("x")));
    expect(all()).toEqual(["Phần 1", "-- xDoanh thu ", "Đoạn cuối"]);
  });

  it("Tab in a list right after the click, before its format is told, for a long time", async () => {
    disk[1].level = 0;
    const real = ipc.read.getMockImplementation()!;
    ipc.read.mockImplementation(async (...a: unknown[]) => {
      if (busy || agent.value) throw { kind: "busy", message: "busy" };
      return real(...a);
    });
    await click(0, 1);
    take();
    await click(1, 0);
    await key("Tab");
    await type("x");
    await tick(8000);
    free();
    await tick(15_000);
    expect(all()).toEqual(["Phần 1", "-- xDoanh thu ", "Đoạn cuối"]);
  });

  it("Enter in a paragraph, then letters", async () => {
    await click(1, 5);
    await during(async () => (await key("Enter"), await type("x")));
    expect(all()).toEqual(["Phần 1", "Doanh", "x thu ", "Đoạn cuối"]);
  });

  it("Enter on an empty list item ends the list, then letters", async () => {
    disk.splice(1, 1, { ...plain(""), level: 0 });
    version++;
    wrapper!.unmount();
    await open();
    await click(1, 0);
    await tick(1000);
    await during(async () => (await key("Enter"), await type("x")));
    expect(all()).toEqual(["Phần 1", "x", "Đoạn cuối"]);
  });

  it.each([["Backspace"], ["Delete"]])("%s over a selection, then letters", async (k) => {
    await select(1, 0, 5);
    await during(async () => (await key(k), await type("x")));
    expect(all()[1]).toBe("x thu ");
  });

  it("Delete over paragraphs, then letters", async () => {
    await click(0, 4);
    for (let i = 0; i < 8; i++) await key("ArrowRight", { shiftKey: true });
    await during(async () => (await key("Delete"), await type("x")));
    expect(all()).toEqual(["Phầnx thu ", "Đoạn cuối"]);
  });

  it("a paste of one line and one of two, then letters", async () => {
    await click(1, 5);
    await during(async () => (await paste("A"), await paste("B\nC"), await type("x")));
    expect(all()).toEqual(["Phần 1", "DoanhAB", "Cx thu ", "Đoạn cuối"]);
  });

  it("\u2318Enter, then letters", async () => {
    await click(1, 5);
    await during(async () => (await key("Enter", { metaKey: true }), await type("x")));
    expect(all()).toEqual(["Phần 1", "Doanh", "x thu ", "Đoạn cuối"]);
  });

  it("\u2318Z and \u21e7\u2318Z", async () => {
    await select(1, 0, 5);
    await cmd("b");
    await tick(1000);
    await cmd("i");
    await tick(1000);
    expect(all()[1]).toBe("[bold+italic Doanh] thu ");
    await during(undo);
    expect(all()[1]).toBe("[bold Doanh] thu ");
    await during(async () => (await undo(), await redo(), await redo()));
    expect(all()[1]).toBe("[bold+italic Doanh] thu ");
    expect(notice()).not.toBe("canvas_edit_busy_notice");
  });

  it("\u2318B, \u2318Z: the format is taken back, not the step before it", async () => {
    await select(1, 0, 5);
    await cmd("i");
    await tick(1000);
    await during(async () => (await cmd("b"), await undo()));
    expect(all()[1]).toBe("[italic Doanh] thu ");
  });

  it("\u2318Z with only letters waiting takes them back, and the file keeps its steps", async () => {
    await select(1, 0, 5);
    await cmd("i");
    await tick(1000);
    await click(2, 0);
    await during(async () => (await type("xy"), await tick(300), await undo()));
    expect(all()).toEqual(["Phần 1", "[italic Doanh] thu ", "Đoạn cuối"]);
  });

  it("the undo button is grey until something is typed, lit while it waits for the file, and grey again with nothing left", async () => {
    const lit = () => ["fb-undo", "fb-redo"].map((id) => !(wrapper!.find(`[data-testid='${id}']`).element as HTMLButtonElement).disabled);
    expect(lit()).toEqual([false, false]);
    await click(1, 5);
    await tick(1000);
    expect(lit()).toEqual([false, false]);
    take();
    await key("Enter");
    await tick(300);
    expect(lit()[0]).toBe(true);
    free();
    await tick(15_000);
    expect(lit()).toEqual([true, false]);
    await undo();
    await tick(2000);
    expect(lit()).toEqual([false, true]);
  });

  it("typing changes no command of the toolbar with every key", async () => {
    await click(1, 5);
    const changes: string[] = [];
    const seen = new MutationObserver((all) => changes.push(...all.map((m) => (m.target as HTMLElement).dataset.testid ?? "")));
    seen.observe(wrapper!.find("[data-testid='office-tool-tabs']").element, { attributes: true, attributeFilter: ["disabled"], subtree: true });
    for (let i = 0; i < 20; i++) {
      await type("a");
      await tick(i % 4 ? 80 : 1000);
    }
    await tick(2000);
    seen.disconnect();
    // Undo has something to take back from the first key on.
    expect(changes).toEqual(["fb-undo"]);
  });

  it("the page says after half a second that something waits, and that is gone with the wait", async () => {
    await select(1, 0, 5);
    take();
    await cmd("b");
    await tick(300);
    expect(line().exists()).toBe(false);
    expect(notice()).toBeNull();
    await tick(400);
    expect(line().attributes("data-state")).toBe("waiting");
    expect(notice()).toBeNull();
    free();
    await tick(2000);
    expect(line().exists()).toBe(false);
    expect(all()[1]).toBe("[bold Doanh] thu ");
  });

  it("someone else writes elsewhere meanwhile: the change goes to its word", async () => {
    await select(1, 0, 5);
    take();
    await cmd("b");
    await tick(1000);
    disk.unshift(plain("Mới"));
    version++;
    free();
    await tick(15_000);
    expect(all()).toEqual(["Mới", "Phần 1", "[bold Doanh] thu ", "Đoạn cuối"]);
  });

  it("someone else changes the word meanwhile: the format is dropped and said, the letters are kept", async () => {
    await select(1, 0, 5);
    take();
    await cmd("b");
    await type("xy");
    await tick(1000);
    disk[1] = plain("Chi phí ");
    version++;
    free();
    await tick(2000);
    expect(notice()).toBe("canvas_edit_conflict");
    await tick(15_000);
    expect(all()).toEqual(["Phần 1", "Chi phí ", "Đoạn cuối"]);
    expect(vm().typing.session.value?.held).toBeTruthy();
    expect(vm().typing.session.value?.text).toContain("xy");
  });

  it("the file stays taken: the format ends with the reason, the letters behind it stay in the bar", async () => {
    await click(1, 10);
    take();
    (vm() as unknown as { fmt: { run: (id: string) => Promise<boolean> } }).fmt.run("bullets");
    await tick();
    await type("xy");
    await tick(35_000);
    expect(vm().typing.session.value?.held).toBeTruthy();
    expect(vm().typing.session.value?.text).toContain("xy");
    expect(all()).toEqual(["Phần 1", "Doanh thu ", "Đoạn cuối"]);
  });
});

describe("Word page view: a locked file", () => {
  it("refuses \u2318B at once and keeps nothing for later", async () => {
    locked = true;
    await open();
    await select(1, 0, 5);
    await cmd("b");
    await key("Tab");
    await undo();
    expect(notice()).not.toBeNull();
    locked = false;
    await tick(15_000);
    expect(ipc.format).not.toHaveBeenCalled();
    expect(all()).toEqual(["Phần 1", "Doanh thu ", "Đoạn cuối"]);
  });
});

describe("Word page view: cut and pasted back", () => {
  const doubleClick = async (line: number, index: number) => {
    const s = vm().scale;
    const el = wrapper!.find(".wpv-page[data-page='0']").element as HTMLElement;
    const r = el.getBoundingClientRect();
    el.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true, cancelable: true, button: 0, detail: 2, clientX: r.left + (72 + index * CHAR_W + 1) * s, clientY: r.top + (72 + 18 * line + 9) * s }));
    window.dispatchEvent(new MouseEvent("pointerup"));
    await tick(150);
  };
  let clip = "";
  beforeEach(async () => {
    vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText: async (t: string) => void (clip = t) } });
    await open();
  });

  it("a word of a double click: what is gone is what is copied, and it comes back", async () => {
    await click(1, 1);
    await doubleClick(1, 1);
    await cmd("x");
    await tick(2000);
    expect(clip).toBe("Doanh");
    expect(all()[1]).toBe(" thu ");
    await paste(clip);
    await tick(2000);
    expect(all()).toEqual(["Phần 1", "Doanh thu ", "Đoạn cuối"]);
  });

  it("text to the start of the next paragraph, with the blank and the end of its own", async () => {
    await select(1, 5, 6);
    await cmd("x");
    await tick(2000);
    expect(clip).toBe(" thu \n");
    expect(all()).toEqual(["Phần 1", "DoanhĐoạn cuối"]);
    await paste(clip);
    await tick(2000);
    expect(all()).toEqual(["Phần 1", "Doanh thu ", "Đoạn cuối"]);
  });
});
