/** The package's scenario in the studio: a picture goes to the plugin's own command, past the page. */
import { pptEditSave } from "amba-office-qa/scenarios/p-ppt-edit-save";
import { deckCommands } from "amba-office-vue/tauri/internal";
import { idOf } from "../host";

export default pptEditSave(async (f, slide, _image, base) => deckCommands.insertPicture(await idOf(f.path), slide, null, new Uint8Array([0]), base));
