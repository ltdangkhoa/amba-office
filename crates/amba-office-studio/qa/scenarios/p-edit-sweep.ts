/** The shared sweep, with the keys of the editors' notices that refuse an edit. */
import { editSweep } from "amba-office-qa/scenarios/p-edit-sweep";
import { sheetMessages } from "amba-office-vue/sheet";
import { slideMessages } from "amba-office-vue/slides";

const keys = [...Object.keys(slideMessages), ...Object.keys(sheetMessages)];
export default editSweep([...new Set(keys)].filter((k) => /^(slides_text_refused_|canvas_edit_)/.test(k)));
