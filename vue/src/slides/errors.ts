/** What a write of the slide view was rejected with, as the view reads it. */
import type { SlideEditError, SlideTextError } from "./types";

const failed = (e: unknown): { kind: "failed"; message: string } => ({ kind: "failed", message: e instanceof Error ? e.message : String(e) });

export function slideEditErrorOf(e: unknown): SlideEditError {
  return e && typeof e === "object" && "kind" in e ? (e as SlideEditError) : failed(e);
}

export function slideTextErrorOf(e: unknown): SlideTextError {
  return e && typeof e === "object" && "kind" in e ? (e as SlideTextError) : failed(e);
}
