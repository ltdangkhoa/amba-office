/** "Export PDF" of the slide view: asked for in the toolbar and in the place menu. */
import { ref, watch } from "vue";
import type { SlidePort } from "./port";

export function useSlidePdf(o: { setting: SlidePort["setting"]; exporting: () => boolean; send: (opts: { notes: boolean }) => void }) {
  /** With the speaker notes; the host remembers it. */
  const notes = ref(o.setting.load("pdfNotes") === "1");
  watch(notes, (v) => o.setting.save("pdfNotes", v ? "1" : "0"));
  function run() {
    if (!o.exporting()) o.send({ notes: notes.value });
  }
  return { notes, run };
}
