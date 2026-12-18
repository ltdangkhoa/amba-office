/**
 * The host action port: what a host adds to a package view without the view knowing what it
 * does. The view draws each action generically (a link or a button with the label and icon) and
 * calls `run` with the thing it is showing, such as the note under the pointer. Names, wording and
 * behaviour stay in the host; the package never names an assistant or an app.
 */
export interface HostAction<T = void> {
  /** Stable id. The view's test hook ends with it, e.g. `canvas-note-<id>` on a note's popover. */
  id: string;
  /** The visible label, in the host's language. */
  label: string;
  /** An Iconify name drawn before the label, e.g. `mdi:history`. */
  icon?: string;
  /** Hover text. */
  title?: string;
  disabled?: boolean;
  run(subject: T): void;
}

/** Who an entry is by: the host's person, an agent, or another kind the host names. */
export type HostActorKind = "user" | "agent" | (string & {});

/** How the host names the author of a history entry. */
export interface HostActor {
  kind: HostActorKind;
  /** The display name, e.g. "You" or the agent's name. */
  name: string;
  /** A short chip after the name, e.g. the product an agent belongs to. */
  badge?: string;
  /** The reason the author gave, shown under the name. */
  reason?: string | null;
}
