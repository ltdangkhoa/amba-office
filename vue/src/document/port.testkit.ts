/** Test kit: what the Word and slide ports have in common, answered by a host that brings nothing of its own. */
import { h, ref } from "vue";
import type { DocumentClosing } from "./host";

const closing: DocumentClosing = {
  held: () => null,
  lastWrites: async (job) => void (await job.run()),
  onWindowClose: () => {},
  typedBy: () => {},
  leaving: () => null,
  isOther: () => false,
  offerKept: () => {},
};
const nothing = () => h("span");

/** The port of the file `name`, without its host, texts and extras. */
export const bareDocumentPort = (name: string) => ({
  file: { key: () => name, has: () => true, name: () => name, version: () => undefined },
  errorText: String,
  isStale: () => false,
  t: (key: string) => key,
  useBusy: () => ({ busy: ref(false) }),
  closing,
  setting: { load: () => null, save: () => {} },
  useHighlightDismiss: () => {},
  dialog: { Dialog: nothing, DialogContent: nothing, DialogTitle: nothing, DialogDescription: nothing },
  PicturePicker: null,
  ZoomCluster: nothing,
  barEnd: null,
});
export const noHistory = { view: ref(null), close: () => {}, undo: () => {} };
