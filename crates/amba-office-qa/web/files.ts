/**
 * File-level QA helpers: a place with synthetic fixtures and the way in and out of a file (the
 * host's), the bytes and XML parts of a written file (`qa_file_bytes`, `qa_zip_part`) and the
 * Office verifier (`qa_office_check`).
 */
import { invoke } from "@tauri-apps/api/core";
import type { Harness } from "./harness";
import { host, type QaFixture, type QaPlace } from "./host";

/**
 * A place with fixture `kind` at each `rel` (e.g. `desk/Deck.pptx`), ready to open them from.
 * With a step filter, a fixture that names its steps is made only when one of them is chosen.
 */
export function projectWith<P extends QaPlace = QaPlace>(h: Harness, name: string, fixtures: QaFixture[]): Promise<P> {
  return host().projectWith(
    h,
    name,
    fixtures.filter(([, , steps]) => h.wants(steps)),
  ) as Promise<P>;
}

/** Opens `rel` the way a person does. */
export function openFromTree(rel: string): Promise<void> {
  return host().openFile(rel);
}

/** Closes the file `rel` the way a person does; resolves once its viewer has left the page. */
export function closeFile(rel: string, timeout = 120_000): Promise<void> {
  return host().closeFile(rel, timeout);
}

/** Closes every open file, the one in front first. */
export function closeAll(timeout = 120_000): Promise<string[]> {
  return host().closeAll(timeout);
}

export async function fileBytes(abs: string): Promise<Uint8Array> {
  const buf = await invoke<ArrayBuffer>("qa_file_bytes", { path: abs });
  return new Uint8Array(buf);
}

/** True when `abs` exists in the work folder. */
export async function fileExists(abs: string): Promise<boolean> {
  return invoke("qa_file_bytes", { path: abs }).then(
    () => true,
    () => false,
  );
}

export function sameBytes(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}

/** A part of the Office package `abs` as text (null when absent). */
export function zipPart(abs: string, part: string): Promise<string | null> {
  return invoke<string | null>("qa_zip_part", { path: abs, part });
}

/** The part names of the Office package `abs`, read from the zip's central directory (binary parts included). */
export async function zipNames(abs: string): Promise<string[]> {
  const b = await fileBytes(abs);
  const v = new DataView(b.buffer, b.byteOffset, b.byteLength);
  let eocd = -1;
  for (let i = b.length - 22; i >= Math.max(0, b.length - 70_000); i--) {
    if (v.getUint32(i, true) === 0x06054b50) {
      eocd = i;
      break;
    }
  }
  if (eocd < 0) throw new Error(`${abs} is not a zip`);
  const n = v.getUint16(eocd + 10, true);
  let at = v.getUint32(eocd + 16, true);
  const names: string[] = [];
  for (let k = 0; k < n && v.getUint32(at, true) === 0x02014b50; k++) {
    const nameLen = v.getUint16(at + 28, true);
    names.push(new TextDecoder().decode(b.subarray(at + 46, at + 46 + nameLen)));
    at += 46 + nameLen + v.getUint16(at + 30, true) + v.getUint16(at + 32, true);
  }
  return names;
}

export function count(text: string, re: RegExp): number {
  return (text.match(new RegExp(re.source, re.flags.includes("g") ? re.flags : `${re.flags}g`)) ?? []).length;
}

export interface VerifierResult {
  problems: string[];
  notes: string[];
}

/** The Office verifier on the file on disk (well-formed parts, relationships, reader checks). */
export function officeVerify(abs: string): Promise<VerifierResult> {
  return invoke<VerifierResult>("qa_office_check", { path: abs, cells: [] });
}

export function base64Bytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

/** About `w`×`h` points (±2). */
export const sizeIs = (s: [number, number] | undefined, w: number, h: number) => !!s && Math.abs(s[0] - w) <= 2 && Math.abs(s[1] - h) <= 2;

/** Text with all whitespace removed, for matching across pdf.js item splits. */
export const squash = (t: string) => t.replace(/\s+/g, "");
