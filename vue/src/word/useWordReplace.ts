/**
 * Replace in the Word find bar. "Replace" writes the current match and moves on to the
 * next; "Replace all" writes every match of the body as ONE edit (`docx_replace_text`),
 * so one ⌘Z takes them all back. Each match goes through the paragraph text edit on the host:
 * a match inside one run keeps its format, one across runs takes its first character's.
 * Matches the edit refuses (tracked changes, fields, hyperlinks, notes) are skipped and
 * counted, and so are those outside the body (headers, footers, notes, text boxes) for
 * "Replace all": one edit is one story of the file.
 */
import { ref } from "vue";
import type { WordTextKey } from "./wordMessages";
import type { DocxPageLayout, DocxParaTarget, DocxReplaceParagraph, DocxReplaceResult } from "./types";
import { findAllText } from "../text/quote";
import { replacedText } from "./writeChanges";
import type { useWordEditor } from "./useWordEditor";
import type { useWordFind } from "./useWordFind";
import { addressOf, storyKey } from "./storyTarget";
import { paragraphTexts, type DocHit } from "./wordDoc";

export interface WordReplaceOptions {
  editor: ReturnType<typeof useWordEditor>;
  /** Runs a write once typing is written (`useWordTyping.exclusive`). */
  exclusive: (job: () => Promise<unknown>) => Promise<unknown>;
  layout: () => DocxPageLayout | null;
  find: ReturnType<typeof useWordFind>;
}

/** What one replace call sends: per paragraph its text and the hits' ranges, and the story's target. */
export interface ReplaceCall {
  paragraphs: DocxReplaceParagraph[];
  target?: DocxParaTarget;
}

/** The call for `hits`, all of one story of `layout`; hits of a paragraph the layout lacks are left out. */
export function replaceCall(layout: DocxPageLayout, hits: DocHit[]): ReplaceCall {
  const texts = paragraphTexts(layout);
  const byPara = new Map<number, DocxReplaceParagraph>();
  let target: DocxParaTarget | undefined;
  for (const h of hits) {
    const text = texts.get(h.paragraph)?.text;
    if (text === undefined) continue;
    const a = addressOf(layout, h.paragraph);
    target = a.target;
    const p = byPara.get(a.paragraph) ?? { paragraph: a.paragraph, expected: text, ranges: [] };
    p.ranges.push([h.start, h.end]);
    byPara.set(a.paragraph, p);
  }
  return { paragraphs: [...byPara.values()], ...(target ? { target } : {}) };
}

/** The notice of a replace: how many were replaced, and skipped. */
export function replaceNotice(r: Pick<DocxReplaceResult, "replaced" | "skippedTracked" | "skippedOther">): { key: WordTextKey; params: Record<string, string>; warn: boolean } {
  const params = { n: String(r.replaced), tracked: String(r.skippedTracked), other: String(r.skippedOther) };
  const key: WordTextKey =
    r.skippedTracked && r.skippedOther ? "word_replace_done_both" : r.skippedTracked ? "word_replace_done_tracked" : r.skippedOther ? "word_replace_done_other" : "word_replace_done";
  return { key, params, warn: r.replaced === 0 || r.skippedTracked + r.skippedOther > 0 };
}

export function useWordReplace(o: WordReplaceOptions) {
  const ed = o.editor;
  const find = o.find;
  /** The Replace row is shown. */
  const open = ref(false);
  const text = ref("");
  const busy = ref(false);

  const usable = () => ed.editable.value && !ed.locked.value;

  function show(e: WordTextKey, warn = true) {
    ed.notify(e, warn);
  }

  /** Writes `call` as one edit and records it as one undo step. */
  async function write(call: ReplaceCall, replacement: string): Promise<DocxReplaceResult | null> {
    const hits = call.paragraphs.reduce((n, p) => n + p.ranges.length, 0);
    const once = () =>
      ed.writeOwner<DocxReplaceResult>(
        (host, base) => host.replaceText(call.paragraphs, replacement, base, call.target),
        () => null,
        false,
        false,
        undefined,
        (r, pages) => (r.replaced ? replacedText(pages, call.paragraphs, replacement, r.replaced === hits && !r.skippedTracked && !r.skippedOther, call.target) : []),
      );
    const res = await once();
    if (res?.revisionId) ed.push({ kind: "owner", again: once, revisionId: res.revisionId });
    return res;
  }

  async function guarded(job: () => Promise<void>) {
    if (!usable() || busy.value) return;
    if (ed.readOnly.value) {
      show("canvas_edit_busy_notice");
      return;
    }
    busy.value = true;
    const was = o.layout();
    try {
      // The matches are looked up when the turn comes: not in text someone else wrote since.
      await o.exclusive(async () => (ed.onlyOwn(was, o.layout()) ? job() : show("canvas_edit_conflict")));
    } finally {
      busy.value = false;
    }
  }

  /** Replaces the current match, then the next one is current. */
  function one(): Promise<void> {
    return guarded(async () => {
      const l = o.layout();
      const i = find.index.value;
      const hit = find.hits.value[i];
      if (!l || !hit) return;
      const replacement = text.value;
      const res = await write(replaceCall(l, [hit]), replacement);
      if (!res) return;
      if (!res.replaced) {
        const n = replaceNotice(res);
        ed.notify(n.key, n.warn, n.params);
        find.next();
        return;
      }
      // The next match takes this one's place, unless the new text matches again.
      find.hold(findAllText(replacement, find.query.value.trim(), find.options()).length ? i + 1 : i);
    });
  }

  /** Replaces every match of the body as one edit. */
  function all(): Promise<void> {
    return guarded(async () => {
      const l = o.layout();
      const hits = find.hits.value;
      if (!l || !hits.length) return;
      const body = hits.filter((h) => storyKey(l, h.paragraph) === "");
      const outside = hits.length - body.length;
      const res = body.length ? await write(replaceCall(l, body), text.value) : { replaced: 0, skippedTracked: 0, skippedOther: 0 };
      if (!res) return;
      const n = replaceNotice({ ...res, skippedOther: res.skippedOther + outside });
      ed.notify(n.key, n.warn, n.params);
    });
  }

  return { open, text, busy, usable, one, all };
}
