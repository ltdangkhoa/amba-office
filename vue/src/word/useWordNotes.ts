/**
 * Inserting a footnote or endnote at the caret in the Word page view: the
 * right-click menu's "Insert footnote" / "Insert endnote", and ⌥⌘F / ⌥⌘D (Ctrl+Alt+F / D) as
 * in Word. The host writes the reference at the caret and the note (`docx_insert_note`, one
 * write and one undo step that takes both away); once the layout of the new version is
 * shown, the caret goes to the end of the note's paragraph (after its mark), so the user
 * types the note at once. Notes go in body text only (Word has none in headers, footers, text
 * boxes or other notes).
 *
 * Deleting a reference mark deletes its note, as in Word: Backspace or Delete over a label in
 * body text (refused by the text edit as a note) is written again as `docx_delete_note_refs`,
 * one write and one undo step that brings the reference and the note back.
 */
import { shallowRef, watch } from "vue";
import type { WordTextKey } from "./wordMessages";
import type { WordMenuItem } from "./port";
import type { DocxNoteDeleteResult, DocxNoteResult, DocxPageLayout } from "./types";
import { placed } from "./placedEdit";
import type { Aim, CaretAims } from "./caretAim";
import { caretAfterEdit, type useWordEditor } from "./useWordEditor";
import { storyAt } from "./storyTarget";
import { paragraphTexts } from "./wordDoc";
import { reworded } from "./writeChanges";

export type NoteKind = "footnote" | "endnote";

export interface WordNotesOptions {
  editor: ReturnType<typeof useWordEditor>;
  /** Runs a write once typing is written (`useWordTyping.exclusive`). */
  exclusive: (job: () => Promise<unknown>) => Promise<unknown>;
  layout: () => DocxPageLayout | null;
  caretPosition: () => { paragraph: number | null; offset: number | null } | null;
  focusViewer: () => void;
  /** Whose place the new note is (`caretAim`); without it the caret's. */
  aims?: CaretAims;
  t: (key: WordTextKey) => string;
}

/** The paragraph id and caret offset of note `note` of `part` in `l` (the end of its first paragraph), null when not laid out. */
export function noteCaret(l: DocxPageLayout | null, part: string, note: string): { paragraph: number; offset: number } | null {
  if (!l?.stories || l.storyBase === undefined) return null;
  const i = l.stories.findIndex((s) => s.part === part && s.note === note && s.index === 0);
  if (i < 0) return null;
  const paragraph = l.storyBase + i;
  return { paragraph, offset: Array.from(paragraphTexts(l).get(paragraph)?.text ?? "").length };
}

/** Whether `text` is `old` with one stretch taken out (nothing typed). */
export function isDeletion(old: string, text: string): boolean {
  const a = Array.from(old);
  const b = Array.from(text);
  if (b.length >= a.length) return false;
  let i = 0;
  while (i < b.length && a[i] === b[i]) i++;
  let j = 0;
  while (j < b.length - i && a[a.length - 1 - j] === b[b.length - 1 - j]) j++;
  return i + j === b.length;
}

export function useWordNotes(o: WordNotesOptions) {
  const ed = o.editor;
  const mac = typeof navigator !== "undefined" && /mac/i.test(navigator.platform || navigator.userAgent || "");

  /** The note just written: the caret goes into it once the layout of `version` is shown, unless the
   * user put it elsewhere since. */
  const pending = shallowRef<{ part: string; note: string; version: string; aim?: Aim } | null>(null);
  function tryEnter() {
    const p = pending.value;
    const l = o.layout();
    // Someone else may have written before its pages came: theirs show it as well.
    if (!p || !l || (l.fileVersion !== p.version && !(o.aims && ed.layoutCurrent()))) return;
    pending.value = null;
    const at = noteCaret(l, p.part, p.note);
    if (!at || (l.fileVersion !== p.version && at.offset)) return;
    const caret = { ...at, version: l.fileVersion };
    if (o.aims) o.aims.put(caret, p.aim);
    else ed.pendingCaret.value = caret;
    if (o.aims?.current(p.aim) ?? true) o.focusViewer();
  }
  watch(() => o.layout(), tryEnter);

  const usable = () => ed.editable.value && !ed.readOnly.value;

  /** Inserts a note of `kind` at the caret; false when refused. */
  async function insert(kind: NoteKind): Promise<boolean> {
    if (!ed.editable.value) return false;
    if (ed.readOnly.value) {
      ed.notify("canvas_edit_busy_notice", true);
      return false;
    }
    let ok = false;
    await o.exclusive(async () => {
      const pos = o.caretPosition();
      const l = o.layout();
      if (!pos || pos.paragraph === null || pos.offset === null || !l) {
        ed.notify("wimg_need_caret", true);
        return;
      }
      if (storyAt(l, pos.paragraph)) {
        ed.notify("wnote_need_body", true);
        return;
      }
      const para = pos.paragraph;
      const offset = pos.offset;
      const expected = paragraphTexts(l).get(para)?.text ?? "";
      const write = () => ed.writeOwner<DocxNoteResult>(placed([para], (host, base) => host.insertNote(para, offset, expected, kind, base)), () => null, false, false, undefined, () => [reworded(para), { kind: "beside" }]);
      const res = await write();
      if (!res) return;
      ok = true;
      if (res.revisionId) ed.push({ kind: "owner", again: write, revisionId: res.revisionId, at: { paragraph: para, offset } });
      pending.value = { part: res.part, note: res.note, version: res.fileVersion, aim: o.aims?.who() };
      tryEnter();
    });
    return ok;
  }

  /** A deletion over a note reference in body text, refused by the text edit: written again as
   * the deletion of the references with their notes (Word's behaviour), one undo step. */
  let deleting: string | null = null;
  function deleteRefs(paragraph: number, expected: string, text: string): boolean {
    if (storyAt(o.layout(), paragraph) || !isDeletion(expected, text)) return false;
    // The typing session may try the same text once more before it is dropped: taken once.
    const key = `${paragraph}\n${expected}\n${text}`;
    if (deleting === key) return true;
    deleting = key;
    void o.exclusive(async () => {
      deleting = null;
      const write = () =>
        ed.writeOwner<DocxNoteDeleteResult>(
          placed([paragraph], (host, base) => host.deleteNoteRefs(paragraph, expected, text, base)),
          (r) => ({ paragraph, offset: r.caret }),
          false,
          false,
          undefined,
          () => [reworded(paragraph), { kind: "beside" }],
        );
      const res = await write();
      if (res?.revisionId) ed.push({ kind: "owner", again: write, revisionId: res.revisionId, at: { paragraph, offset: caretAfterEdit(text, expected) } });
    });
    return true;
  }
  ed.onNoteRefused(deleteRefs);

  /** ⌥⌘F / ⌥⌘D (Ctrl+Alt+F / D): a footnote or an endnote at the caret; true when the key was taken. */
  function handleKey(e: KeyboardEvent): boolean {
    const mod = mac ? e.metaKey : e.ctrlKey;
    if (!mod || !e.altKey || e.shiftKey) return false;
    const kind: NoteKind | null = e.code === "KeyF" ? "footnote" : e.code === "KeyD" ? "endnote" : null;
    if (!kind || !ed.editable.value) return false;
    e.preventDefault();
    void insert(kind);
    return true;
  }

  /** The right-click menu's items. */
  function menuItems(): WordMenuItem[] {
    if (!ed.editable.value) return [];
    const keys = mac ? "⌥⌘" : "Ctrl+Alt+";
    return [
      { id: "insert-footnote", label: o.t("wnote_insert_footnote"), icon: "mdi:format-superscript", shortcut: `${keys}F`, disabled: !usable(), separatorBefore: true, run: () => void insert("footnote") },
      { id: "insert-endnote", label: o.t("wnote_insert_endnote"), icon: "mdi:note-text-outline", shortcut: `${keys}D`, disabled: !usable(), run: () => void insert("endnote") },
    ];
  }

  return { insert, handleKey, menuItems };
}
