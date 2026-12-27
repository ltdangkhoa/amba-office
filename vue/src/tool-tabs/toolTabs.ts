/**
 * The model of a toolbar with tabs, the same for sheets, Word pages and slides: an editor names its tabs and
 * the commands in them, a host changes that with a `ToolbarSetup`. `OfficeToolTabs` draws the result.
 */
import { tidySeparators, type FormatControl } from "../format-bar";

/** A control with an id of its own: everything but a separator. */
export type ToolCommand = Exclude<FormatControl, { kind: "separator" }>;

export interface ToolTab {
  id: string;
  label: string;
  controls: FormatControl[];
  /** Text of the [?] right of the tabs while this tab is open; the toolbar's own `help` follows it. */
  help?: string;
  /** Comes and goes with what is selected (a table). It is never opened by itself. */
  context?: boolean;
}

/** The place right of the tabs, shown with every tab. It never folds. */
export const TOOLBAR_END = "end";

export interface ToolPlace {
  /** The id of a tab, or `"end"`: right of the tabs, always shown. */
  tab: string;
  /** In front of this command; without it at the tab's end. */
  before?: string;
}

/** What a host changes in an editor's toolbar. Commands go by their ids. */
export interface ToolbarSetup {
  hide?: string[];
  move?: Record<string, ToolPlace>;
  /** Commands of the host's own; `run` gets the picked value of a menu, a colour or a list. */
  add?: Array<ToolPlace & { control: ToolCommand; run?: (value?: string) => void }>;
}

const isCommand = (c: FormatControl): c is ToolCommand => c.kind !== "separator";

/** One list of controls from groups, with a separator between them. */
export function grouped(tab: string, groups: ToolCommand[][]): FormatControl[] {
  return groups.filter((g) => g.length).flatMap((g, i) => (i ? [{ kind: "separator" as const, id: `sep-${tab}-${i}` }, ...g] : g));
}

function put(controls: FormatControl[], c: ToolCommand, place: ToolPlace) {
  const at = place.before === undefined ? -1 : controls.findIndex((x) => x.id === place.before);
  if (at >= 0) return void controls.splice(at, 0, c);
  const own = `sep-own-${place.tab}`;
  if (place.tab !== TOOLBAR_END && !controls.some((x) => x.id === own)) controls.push({ kind: "separator", id: own });
  controls.push(c);
}

/** The toolbar as `setup` wants it. A tab without commands is left out; a command for a tab that is not there now is, too. */
export function arrange(tabs: ToolTab[], end: ToolCommand[], setup: ToolbarSetup = {}): { tabs: ToolTab[]; end: ToolCommand[] } {
  const gone = new Set([...(setup.hide ?? []), ...Object.keys(setup.move ?? {})]);
  const hidden = new Set(setup.hide);
  const lists = new Map<string, FormatControl[]>([...tabs.map((t) => [t.id, t.controls] as const), [TOOLBAR_END, end] as const].map(([id, l]) => [id, l.filter((c) => !isCommand(c) || !gone.has(c.id))]));
  const known = new Map([...tabs.flatMap((t) => t.controls), ...end].filter(isCommand).map((c) => [c.id, c]));
  for (const [id, place] of Object.entries(setup.move ?? {})) {
    const [c, list] = [known.get(id), lists.get(place.tab)];
    if (c && list && !hidden.has(id)) put(list, c, place);
  }
  for (const a of setup.add ?? []) {
    const list = lists.get(a.tab);
    if (list && !hidden.has(a.control.id)) put(list, a.control, a);
  }
  return {
    tabs: tabs.map((t) => ({ ...t, controls: tidySeparators(lists.get(t.id)!) })).filter((t) => t.controls.length),
    end: lists.get(TOOLBAR_END)!.filter(isCommand),
  };
}
