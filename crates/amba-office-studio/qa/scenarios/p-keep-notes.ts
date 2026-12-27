/** The package's scenario in the studio: the other writer uses the plugin's own commands. */
import { slideKeepNotes } from "amba-office-qa/scenarios/p-keep-notes";
import { deckWriter } from "../others";

export default slideKeepNotes(deckWriter);
