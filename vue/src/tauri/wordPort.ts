/** What the Word editor asks of the studio about one open document. */
import { groupCellMenu } from "amba-office-vue";
import { cellMenuLabels } from "amba-office-vue/sheet";
import type { WordPort, WordTextKey } from "amba-office-vue/word";
import { computed, ref } from "vue";
import { documentErrorText, isStudioError, locale, sheetT, wordT } from "../i18n";
import { isHeld, showWord } from "./devHook";
import { useDocumentClosing } from "./documentClosing";
import { dialog, ZoomCluster } from "./documentParts";
import { elsewhereText } from "./elsewhere";
import { say, type OpenFile } from "./files";
import { useUnsentComments } from "./unsentComments";
import { wordHost } from "./wordHost";

const KEYS = { markup: "studio_word_markup", comments: "studio_word_comments", copiedList: "studio_word_copied_list" };
const setting: WordPort["setting"] = {
  load(name) {
    try {
      return localStorage.getItem(KEYS[name]);
    } catch {
      return null;
    }
  },
  save(name, value) {
    try {
      localStorage.setItem(KEYS[name], value);
    } catch {
      // No storage: it holds for this view only.
    }
  },
};

/** Call it in the setup of the pane around the editor. `kept`: whether that shows a text the file refused. */
export function useWordPort(file: OpenFile, kept: () => boolean, errorText = documentErrorText): WordPort<WordTextKey> {
  const { unsent, waits } = useUnsentComments((value) => say("text_dropped", { value, place: file.name }, true));
  const { closing, watchWrites } = useDocumentClosing(file, { keepsRefused: true, kept, waits });
  const host = wordHost(file.id, watchWrites);
  return {
    // An own write does not change `outside`: the editor lays those out itself.
    file: { key: () => file.id, has: () => true, name: () => file.name, version: () => file.outside },
    host: () => host,
    errorText,
    isStale: (e) => isStudioError(e) && e.kind === "conflict",
    t: (key, params) => elsewhereText(file, key) ?? wordT(key, params),
    locale: () => locale.value,
    // One person, one app: nobody else writes through the studio.
    useBusy: () => ({
      busy: computed(
        () =>
          isHeld(file.id) ||
          false,
      ),
    }),
    closing,
    unsent: () => unsent,
    setting,
    groupMenu: (items) => groupCellMenu(items, cellMenuLabels((key) => sheetT(key))),
    // The studio asks for no place.
    useHighlightDismiss: () => {},
    dialog,
    PicturePicker: null,
    ZoomCluster,
    barEnd: null,
    extras: () => ({ marksFor: () => [], menuItems: () => [], history: { view: ref(null), close: () => {}, undo: () => {} } }),
    debug: import.meta.env.DEV ? showWord : undefined,
  };
}
