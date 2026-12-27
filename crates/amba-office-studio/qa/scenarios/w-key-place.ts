/** The package's scenario, with the studio's names of the commands it waits for. */
import { wordKeyPlace } from "amba-office-qa/scenarios/w-key-place";
import { LAYOUT_CALLS } from "../layoutCalls";

export default wordKeyPlace({ layoutCommands: LAYOUT_CALLS.layoutCommands, pageCommands: ["word_page"] });
