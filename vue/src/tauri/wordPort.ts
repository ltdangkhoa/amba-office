/** What the Word editor asks about one open document. */
import { groupCellMenu } from "../context-menu";
import { cellMenuLabels } from "../sheet/useSheetStructure";
import { wordText, type WordPort, type WordTextKey } from "../word";
import { computed, ref } from "vue";
import { commands } from "./commands";
import { useDocumentClosing } from "./documentClosing";
import { dialog, zoomCluster } from "./documentParts";
import { elsewhereText } from "./elsewhere";
import type { Office } from "./office";
import { usePictures } from "./pictures";
import { localSetting } from "./settings";
import { sheetWords } from "./sheetWords";
import { useUnsentComments } from "./unsentComments";
import { wordHost } from "./wordHost";
import { isOfficeError } from "./words";

const KEYS = { markup: "markup", comments: "comments", copiedList: "copied_list" };
const settingsOf = (settings: string): WordPort["setting"] => ({
  load: (name) => localSetting.load(`${settings}_word_${KEYS[name]}`),
  save: (name, value) => localSetting.save(`${settings}_word_${KEYS[name]}`, value),
});

/** Call it in the setup of the pane around the editor. `kept`: whether that shows a text the file refused. */
export function useWordPort(office: Office, kept: () => boolean, errorText = office.documentErrorText): WordPort<WordTextKey> {
  const { file, locale, say, debug } = office;
  const sheetT = sheetWords(office);
  const { unsent, waits } = useUnsentComments(office.signature, (value) => say("text_dropped", { value, place: file.name }, true));
  const { closing, watchWrites } = useDocumentClosing(office, { keepsRefused: true, kept, waits });
  const pictures = usePictures(commands.pickPicture, office.sayError);
  const host = wordHost(office, watchWrites, pictures.bytesOf);
  return {
    // An own write does not change `outside`: the editor lays those out itself.
    file: { key: () => file.id, has: () => true, name: () => file.name, version: () => file.outside },
    host: () => host,
    errorText,
    isStale: (e) => isOfficeError(e) && e.kind === "conflict",
    t: (key, params) => elsewhereText(office, key) ?? wordText(key, params, office.texts.value.word),
    locale: () => locale.value,
    // One person, one app: nobody else writes through it.
    useBusy: () => ({ busy: computed(() => !!debug?.held?.(file.id)) }),
    closing,
    unsent: () => unsent,
    setting: settingsOf(office.settings),
    groupMenu: (items) => groupCellMenu(items, cellMenuLabels((key) => sheetT(key))),
    // Nothing here asks for a place.
    useHighlightDismiss: () => {},
    dialog,
    PicturePicker: pictures.PicturePicker,
    ZoomCluster: zoomCluster(office),
    barEnd: null,
    toolbar: () => office.toolbar("word"),
    viewer: office.viewer,
    extras: () => ({ marksFor: () => [], menuItems: () => [], history: { view: ref(null), close: () => {}, undo: () => {} } }),
    debug: debug?.word,
  };
}
