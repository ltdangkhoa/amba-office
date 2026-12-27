/** The package's scenario in the studio: the other writer uses the plugin's own commands. */
import { wordCaretFollow } from "amba-office-qa/scenarios/w-caret-follow";
import { wordWriter } from "../others";

export default wordCaretFollow(wordWriter);
