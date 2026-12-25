/** Starts the scenario of a test run. The QA server adds it to the page; no build holds it. */
import { startQa } from "amba-office-qa/boot";
import { studioHost } from "./host";
import { SCENARIOS } from "./scenarios";

void startQa(studioHost, SCENARIOS);
