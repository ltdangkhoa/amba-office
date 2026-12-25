/**
 * Pictures in the Word page view:
 * - "Insert picture" on the bar opens the project's image picker; the picked PNG, JPEG or GIF goes in
 *   at the caret (`docx_insert_image`). ⌘V with an image on the clipboard inserts its bytes.
 * - A click on a picture selects it (on an inline picture's outer quarters it places the caret
 *   beside it instead): a frame with corner handles (`WordImageLayer`). Dragging a
 *   corner resizes it with the ratio kept (`docx_resize_image`, width in points), Delete or
 *   Backspace removes it (`docx_remove_image`), Escape or a click elsewhere lets go.
 *
 * A picture is addressed by its paragraph and its place among that paragraph's pictures
 * (`wordImages.ts`). Each action is one write run in the typing queue (`typing.exclusive`)
 * and one undo step: undo restores the revision snapshot, redo runs the write again.
 */
import { computed, getCurrentInstance, onBeforeUnmount, ref, shallowRef, watch } from "vue";
import type { FormatControl } from "../format-bar";
import type { WordTextKey } from "./wordMessages";
import type { DisplayList, Rect } from "amba-office-render";
import type { DocxFragmentInfo, DocxPageLayout } from "./types";
import { tell, type Aim } from "./caretAim";
import { GONE } from "./ownTrail";
import { OBJECT_CHAR } from "./pageText";
import type { useWordEditor, WordImageEdit } from "./useWordEditor";
import { paragraphTexts } from "./wordDoc";
import { atCaretEdge, imageFileOf, pictureAt, picturesOnPage, resizedBox, widthAtPointer, type Corner, type WordPicture } from "./wordImages";

/** Largest picture the host takes (bytes). */
export const MAX_IMAGE_BYTES = 20 * 1024 * 1024;

export interface WordImageOptions {
  editor: ReturnType<typeof useWordEditor>;
  /** Runs a write once typing is written (`useWordTyping.exclusive`). */
  exclusive: (job: () => Promise<unknown>, from?: Aim) => Promise<unknown>;
  layout: () => DocxPageLayout | null;
  lists: () => Map<number, DisplayList>;
  fragmentsOf: (page: number) => DocxFragmentInfo[];
  caretPosition: () => { paragraph: number | null; offset: number | null } | null;
  /** The painted page element (for pointer positions). */
  pageEl: (page: number) => HTMLElement | null;
  scale: () => number;
  /** Writes what was typed before a click moves things. */
  release: () => void;
  focusViewer: () => void;
  t: (key: WordTextKey) => string;
  /** The host has pictures to pick from. */
  pickable: boolean;
}

export function useWordImage(o: WordImageOptions) {
  const ed = o.editor;
  const picking = ref(false);
  /** The selected picture's address; its frame is looked up in the painted pages. */
  const selected = ref<{ paragraph: number; index: number } | null>(null);
  /** The pages its address is of. */
  let selectedIn: DocxPageLayout | null = null;
  /** The frame while a corner is dragged (page points). */
  const preview = shallowRef<{ page: number; rect: Rect } | null>(null);

  const usable = computed(() => ed.editable.value && !ed.readOnly.value);
  const controls = computed<FormatControl[]>(() => !o.pickable ? [] : [
    { kind: "separator", id: "sep-image" },
    { kind: "button", id: "insertImage", icon: "mdi:image-plus-outline", label: o.t("wimg_insert"), disabled: !usable.value },
  ]);

  const picturesOf = (page: number) => picturesOnPage(o.lists().get(page), o.fragmentsOf(page), page);
  const textOfPara = (p: number) => (o.layout() ? (paragraphTexts(o.layout()!).get(p)?.text ?? "") : "");

  /** The selected picture as painted now, with its page (null when it is not on a loaded page). */
  function current(): WordPicture | null {
    const s = selected.value;
    if (!s) return null;
    for (const page of o.lists().keys()) {
      const hit = picturesOf(page).find((p) => p.paragraph === s.paragraph && p.index === s.index);
      if (hit) return hit;
    }
    return null;
  }
  /** The selected picture when it is on `page`. */
  const selectedOn = (page: number): WordPicture | null => {
    const c = current();
    return c && c.page === page ? c : null;
  };

  // A new layout: the selection goes with its picture, or is dropped when that is gone.
  watch(
    () => o.lists(),
    () => {
      const l = o.layout();
      if (selected.value && l !== selectedIn) {
        const now = followed(selected.value, selectedIn);
        if (now) [selected.value, selectedIn] = [now, l];
        else if (l && !l.partial && ed.layoutCurrent()) selected.value = null;
      }
      if (selected.value && !current()) selected.value = null;
    },
  );

  function blocked(): boolean {
    if (!ed.editable.value) return true;
    if (ed.readOnly.value) {
      ed.notify("canvas_edit_busy_notice", true);
      return true;
    }
    return false;
  }

  /** Opens the picker ("Insert picture"). */
  function openPicker() {
    if (blocked()) return;
    picking.value = true;
  }

  /** Writes a picture at the caret and selects it once painted; false when refused. */
  async function insert(source: { path?: string; bytes?: number[] }, from?: Aim): Promise<boolean> {
    if (blocked()) return false;
    let ok = false;
    await o.exclusive(async () => {
      const pos = o.caretPosition();
      if (!pos || pos.paragraph === null || pos.offset === null) {
        ed.notify("wimg_need_caret", true);
        return;
      }
      const edit: WordImageEdit = { op: "insert", paragraph: pos.paragraph, expected: textOfPara(pos.paragraph), offset: pos.offset, ...source };
      const res = await ed.writeImage(edit);
      if (!res) return;
      ok = true;
      if (res.revisionId) ed.push({ kind: "image", edit, revisionId: res.revisionId });
      // Not selected: the caret is in the paragraph after it, and Backspace there must not remove it.
      selected.value = null;
    }, from);
    return ok;
  }

  /** The picker's pick: a project image path. */
  function pick(path: string): Promise<boolean> {
    picking.value = false;
    o.focusViewer();
    return insert({ path });
  }

  /** ⌘V with an image on the clipboard: its bytes go in at the caret. */
  async function paste(file: File): Promise<boolean> {
    if (file.size > MAX_IMAGE_BYTES) {
      ed.notify("wimg_too_big", true);
      return false;
    }
    if (!/^image\/(png|jpe?g|gif)$/i.test(file.type)) {
      ed.notify("wimg_format", true);
      return false;
    }
    const aim = ed.aims.now();
    const bytes = Array.from(new Uint8Array(await file.arrayBuffer()));
    return insert({ bytes }, aim);
  }

  /** The paste event's image, when it has one (the caller then skips the text). */
  function handlePaste(e: ClipboardEvent): boolean {
    const f = imageFileOf(e.clipboardData);
    if (!f || !ed.editable.value) return false;
    e.preventDefault();
    // Refused before the picture is read: the keys behind it come at once.
    if (!blocked()) void paste(f);
    return true;
  }

  function clear() {
    selected.value = null;
  }

  /** A press on page `page` at page point (x, y): selects the picture under it; false when none is there. */
  function pointerDown(e: PointerEvent, page: number): boolean {
    const el = o.pageEl(page);
    if (!el || e.button !== 0) return false;
    const r = el.getBoundingClientRect();
    const x = (e.clientX - r.left) / o.scale();
    const hit = pictureAt(picturesOf(page), x, (e.clientY - r.top) / o.scale());
    // The sides of an inline picture take the caret, as the gap between two letters does.
    if (!hit || atCaretEdge(hit, o.fragmentsOf(page), x)) {
      clear();
      return false;
    }
    o.release();
    e.preventDefault();
    o.focusViewer();
    selected.value = { paragraph: hit.paragraph, index: hit.index };
    selectedIn = o.layout();
    return true;
  }

  /** Picture `pic` of the pages `was` in the pages shown now; null when it is not told (`caretAim`). */
  function followed(pic: { paragraph: number; index: number }, was: DocxPageLayout | null) {
    const l = o.layout();
    if (!l || !was || l === was) return l && pic;
    const before = paragraphTexts(was).get(pic.paragraph)?.text ?? "";
    const at = Array.from(before).flatMap((c, i) => (c === OBJECT_CHAR ? [i] : []))[pic.index] ?? 0;
    const now = tell(ed, l, { l: was, paragraph: pic.paragraph, offset: at, page: 0 }, null);
    if (!now || now === GONE) return null;
    if (paragraphTexts(l).get(now.paragraph)?.text === before) return { paragraph: now.paragraph, index: pic.index };
    const text = Array.from(paragraphTexts(l).get(now.paragraph)?.text ?? "");
    return text[now.offset] === OBJECT_CHAR ? { paragraph: now.paragraph, index: text.slice(0, now.offset).filter((c) => c === OBJECT_CHAR).length } : null;
  }

  /** Writes the new width of picture `pic` of the pages `was` (one undo step). */
  async function resize(pic: WordPicture, widthPt: number, was = o.layout()): Promise<boolean> {
    if (blocked() || Math.abs(widthPt - pic.rect.w) < 1) return false;
    let ok = false;
    await o.exclusive(async () => {
      const at = followed(pic, was);
      if (!at) return ed.notify("word_edit_refused_caret", true);
      const edit: WordImageEdit = { op: "resize", paragraph: at.paragraph, expected: textOfPara(at.paragraph), index: at.index, widthPt: Math.round(widthPt * 10) / 10 };
      const res = await ed.writeImage(edit);
      if (!res) return;
      ok = true;
      if (res.revisionId) ed.push({ kind: "image", edit, revisionId: res.revisionId });
    });
    return ok;
  }

  let stopDrag: (() => void) | null = null;
  /** A press on a corner handle of the selected picture: the drag shows the frame, the release writes it. */
  function startResize(e: PointerEvent, corner: Corner) {
    const pic = current();
    const was = o.layout();
    const el = pic && o.pageEl(pic.page);
    if (!pic || !el || e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    o.release();
    const widthOf = (ev: PointerEvent) => widthAtPointer(pic.rect, corner, (ev.clientX - el.getBoundingClientRect().left) / o.scale());
    const onMove = (ev: PointerEvent) => (preview.value = { page: pic.page, rect: resizedBox(pic.rect, corner, widthOf(ev)) });
    const onUp = (ev: PointerEvent) => {
      stop();
      preview.value = null;
      void resize(pic, widthOf(ev), was);
    };
    const stop = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      stopDrag = null;
    };
    stopDrag = stop;
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp, { once: true });
  }

  /** Removes the selected picture (one undo step). */
  async function removeSelected(): Promise<boolean> {
    const pic = current();
    const was = o.layout();
    if (!pic || blocked()) return false;
    let ok = false;
    await o.exclusive(async () => {
      const at = followed(pic, was);
      if (!at) return ed.notify("word_edit_refused_caret", true);
      const edit: WordImageEdit = { op: "remove", paragraph: at.paragraph, expected: textOfPara(at.paragraph), index: at.index };
      const res = await ed.writeImage(edit);
      if (!res) return;
      ok = true;
      selected.value = null;
      if (res.revisionId) ed.push({ kind: "image", edit, revisionId: res.revisionId });
    });
    return ok;
  }

  /** Keys while a picture is selected; true when handled (the default is then prevented). */
  function handleKey(e: KeyboardEvent): boolean {
    if (!selected.value || e.isComposing) return false;
    if (e.key === "Delete" || e.key === "Backspace") {
      e.preventDefault();
      void removeSelected();
      return true;
    }
    if (e.key === "Escape") {
      e.preventDefault();
      clear();
      return true;
    }
    if (!["Meta", "Control", "Alt", "Shift"].includes(e.key) && !e.metaKey && !e.ctrlKey) clear();
    return false;
  }

  /** A control of the bar was picked. */
  function run(id: string): boolean {
    if (id !== "insertImage") return false;
    openPicker();
    return true;
  }

  if (getCurrentInstance()) onBeforeUnmount(() => stopDrag?.());

  return { controls, picking, selected, preview, picturesOf, selectedOn, pointerDown, startResize, removeSelected, handleKey, handlePaste, openPicker, pick, insert, paste, run, clear };
}
