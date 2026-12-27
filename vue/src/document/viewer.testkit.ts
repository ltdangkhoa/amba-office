/** Test kit: a person who presses, types and does everything an editor could take for an edit. */
import type { OfficeView } from "./viewer";

const NAMED = ["Enter", "F2", "Delete", "Backspace", "Tab", "Escape", "Insert", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End", "PageUp", "PageDown", "ContextMenu", "F4", "F9", "F10", "F11", " "];
const SIGNS = Array.from("abcdefghijklmnopqrstuvwxyz0123456789=+-_`~;:'\"[]/.,$%^&*()!@#");
const HELD = [{}, { shiftKey: true }, { metaKey: true }, { ctrlKey: true }, { altKey: true }, { metaKey: true, shiftKey: true }, { ctrlKey: true, shiftKey: true }, { metaKey: true, altKey: true }, { ctrlKey: true, altKey: true }];

const codeOf = (key: string) => (/^[a-z]$/.test(key) ? `Key${key.toUpperCase()}` : /^\d$/.test(key) ? `Digit${key}` : key === " " ? "Space" : key);
const event = (type: string, more: object) => Object.assign(new Event(type, { bubbles: true, cancelable: true }), more);
const transfer = { getData: (kind: string) => (kind === "text/plain" || kind === "text" ? "a\tb" : ""), setData: () => {}, items: [], files: [], types: ["text/plain"], dropEffect: "none" };

/** Every key, alone and with the keys that make a command of it, where the focus is inside `root`. `settle` runs after each group. */
export async function pressEverything(root: Element, settle: () => Promise<unknown>) {
  const at = () => (root.contains(document.activeElement) ? document.activeElement! : root);
  for (const held of HELD) {
    for (const key of [...SIGNS, ...NAMED]) {
      at().dispatchEvent(new KeyboardEvent("keydown", { key: "shiftKey" in held ? key.toUpperCase().replace(/^([A-Z]{2,}.*)$/, key) : key, code: codeOf(key), bubbles: true, cancelable: true, ...held }));
      at().dispatchEvent(new KeyboardEvent("keyup", { key, code: codeOf(key), bubbles: true, ...held }));
    }
    await settle();
  }
}

/** Text typed, composed, cut, pasted and dropped where the focus is inside `root`. */
export async function typeEverything(root: Element, settle: () => Promise<unknown>) {
  const at = () => (root.contains(document.activeElement) ? document.activeElement! : root);
  for (const inputType of ["insertText", "insertParagraph", "insertLineBreak", "insertFromPaste", "deleteContentBackward", "deleteByCut", "formatBold", "historyUndo"]) {
    at().dispatchEvent(new InputEvent("beforeinput", { inputType, data: "x", bubbles: true, cancelable: true }));
    at().dispatchEvent(new InputEvent("input", { inputType, data: "x", bubbles: true }));
  }
  at().dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
  at().dispatchEvent(new CompositionEvent("compositionend", { data: "xin", bubbles: true }));
  for (const type of ["cut", "paste"]) at().dispatchEvent(event(type, { clipboardData: transfer }));
  for (const type of ["dragenter", "dragover", "drop"]) at().dispatchEvent(event(type, { dataTransfer: transfer }));
  await settle();
}

interface Item {
  id: string;
  children?: Item[];
  run(): void;
}
/** Runs every entry of the menus and returns their ids. */
export async function runEverything(menus: { items?: Item[] }[], settle: () => Promise<unknown>): Promise<string[]> {
  const all = (items: Item[]): Item[] => items.flatMap((i) => [...(i.children?.length ? [] : [i]), ...all(i.children ?? [])]);
  const items = menus.flatMap((m) => all(m.items ?? []));
  for (const item of items) {
    item.run();
    await settle();
  }
  return [...new Set(items.map((i) => i.id))];
}

/** What a handle says, as plain values. */
export const said = ({ kind, zoom, parts, find }: OfficeView) => ({
  kind, percent: zoom.percent, fitted: zoom.fitted, count: parts.count, current: parts.current, names: [...parts.names],
  query: find.query, found: find.count, more: find.more, at: find.current, options: find.options,
});

/** A clipboard that takes text as `writeText` does; `restore` puts the page's own back. */
export function useClipboard(writeText: (text: string) => Promise<void>): { restore: () => void } {
  const was = Object.getOwnPropertyDescriptor(navigator, "clipboard");
  Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText, readText: async () => "a\tb" } });
  return { restore: () => (was ? Object.defineProperty(navigator, "clipboard", was) : Reflect.deleteProperty(navigator, "clipboard")) };
}
