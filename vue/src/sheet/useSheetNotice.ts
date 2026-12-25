/** The grid's short notice over the cells (a copy, a conflict, a refused write); it clears itself. */
import { languageOf, type OfficeLocale } from "amba-office-render";
import { ref } from "vue";

export interface SheetNoticeOptions {
  /** The text that says a write is under way: it is said once, and never in place of an error. */
  busy?: () => string;
  /** The locale that capitalises a notice made of a sheet's name alone. */
  locale?: () => OfficeLocale;
}

/** How long a sheet's name stands alone. */
const ALONE_MS = 3000;

export function useSheetNotice(o: SheetNoticeOptions = {}) {
  const notice = ref<string | null>(null);
  const noticeTone = ref<"ok" | "warn">("ok");
  /** The notice names a sheet at its end: it is cut to one line. */
  const noticeSheet = ref(false);
  /** The notice shown says that something failed: the busy text does not cover it. */
  let failed = false;
  let timer: ReturnType<typeof setTimeout> | null = null;
  /** Shown in this turn: a sheet noted now belongs to it. */
  let fresh = false;
  /** A sheet noted in this turn, for the notice that follows. */
  let noted: string | null = null;

  /** `error` false: a warning that "a write is under way" may take the place of. */
  function showNotice(text: string, tone: "ok" | "warn" = "ok", ms = 2000, error = tone === "warn") {
    // One refused action after the other is one notice, and an error that is being read stays.
    if (notice.value !== null && text === o.busy?.() && (failed || notice.value === text)) return;
    failed = error;
    notice.value = text;
    noticeTone.value = tone;
    noticeSheet.value = false;
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => (notice.value = null), ms);
    fresh = true;
    queueMicrotask(() => (fresh = false));
    if (noted !== null) add(noted);
  }

  function add(where: string) {
    noted = null;
    if (noticeSheet.value) return;
    notice.value += ` · ${where}`;
    noticeSheet.value = true;
  }

  /**
   * Names the sheet a write went to (`where`, for example "on sheet Jan"): at the end of the
   * write's notice when that is shown in the same turn, else as a notice of its own. An error that
   * is being read stays.
   */
  function noteSheet(where: string) {
    if (fresh) return add(where);
    if (noted !== null) return;
    noted = where;
    queueMicrotask(() => {
      if (noted === null) return;
      noted = null;
      if (notice.value !== null && noticeTone.value === "warn") return;
      const [first = "", ...rest] = where;
      showNotice(first.toLocaleUpperCase(o.locale && languageOf(o.locale())) + rest.join(""), "ok", ALONE_MS);
      noticeSheet.value = true;
    });
  }

  return { notice, noticeTone, noticeSheet, showNotice, noteSheet };
}
