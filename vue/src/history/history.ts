/**
 * The place history view's contract with its host: the recorded writes that changed one place of
 * a file (a cell, a paragraph, a shape), newest first. The host reads them; the view only shows
 * them. Who wrote an entry is the host's to name (`HostActor`), so the view never knows which
 * agents or apps exist.
 */
import type { HostActor } from "../lib/hostAction";

/** What a write changed at a shape or paragraph, besides its text. */
export type PlaceChange = "text" | "added" | "moved" | "resized" | "fill" | (string & {});

/** One recorded write. */
export interface PlaceHistoryEntry {
  revisionId: string;
  /** RFC 3339 time of the write. */
  at: string;
  /** The host's writer kind, e.g. "owner", "agent" or "external" (the entry's `data-writer` hook). */
  writer: string;
  /** The writer's own label, if the host has one (the default actor's name for an agent). */
  source?: { label?: string } | null;
  /** The reason the writer gave. */
  reason?: string | null;
  oldText: string;
  newText: string;
  /** For a shape or paragraph: what changed. Without "text" or "added", the row lists these instead of old → new. */
  changes?: PlaceChange[];
  /** Set while the host can still undo this write (with `canUndo`, the row offers "Undo this change"). */
  undo?: unknown;
}

/** The box the view shows: the place's label, the read's state and the entries. */
export interface PlaceHistoryBox<E extends PlaceHistoryEntry = PlaceHistoryEntry> {
  /** The place's label, e.g. "B2" or "¶3". */
  a1: string;
  loading: boolean;
  failed: boolean;
  history: { entries: E[]; truncated: boolean } | null;
  /** An undo is running. */
  busy?: boolean;
  /** The last undo failed; `undoError` is shown on hover. */
  undoFailed?: boolean;
  undoError?: string;
}

/** Names the author of an entry. */
export type PlaceHistoryActor<E extends PlaceHistoryEntry = PlaceHistoryEntry> = (entry: E) => HostActor;
