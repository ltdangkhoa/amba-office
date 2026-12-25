/** A QA scenario and the table a host starts them from. */
import type { Harness } from "./harness";

export interface Scenario {
  ref: string;
  title: string;
  run: (h: Harness) => Promise<void>;
}

/** Scenarios by name, each loaded when it is run. */
export type ScenarioTable = Record<string, () => Promise<{ default: Scenario }>>;
