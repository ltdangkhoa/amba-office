/**
 * Tile decoding off the main thread for {@link GridViewer}: a small pool of module workers
 * (`tileWorker.ts`) that decode tile bytes into struct-of-arrays data (`decodeTileSoAData`)
 * and post it back with its buffers transferred, so the main thread only wraps it
 * (`new TileSoA`) and builds the cells a frame paints.
 *
 * - One job per worker at a time; the rest wait in a queue on the main thread, so a job whose
 *   tile scrolled away (its signal aborted) is dropped before any worker sees it. A job
 *   already in a worker finishes there (the worker stays busy) and its answer is ignored.
 * - The bytes are copied before they are transferred: the host's buffer stays usable.
 * - Falls back to decoding on the main thread (`decodeTile`, as without workers) when a
 *   worker cannot be created (no `Worker`, a CSP without `worker-src 'self'`), fails to load,
 *   errors, or does not answer its boot within `bootMs`. Jobs waiting then are decoded at once.
 */
import { decodeTile, decodeTileSoAData, TileSoA, tileSoATransfer, type Tile, type TileSoAData } from "./tileCodec.js";

/** What the pool needs of a `Worker` (tests pass a fake). */
export interface TileWorkerLike {
  postMessage(message: unknown, transfer?: Transferable[]): void;
  addEventListener(type: "message" | "error" | "messageerror", listener: (e: { data?: unknown }) => void): void;
  terminate(): void;
}

/** Creates one decode worker running `tileWorker.js` (or a host's copy of it). */
export type TileWorkerFactory = () => TileWorkerLike;

/** Main thread → worker. */
export interface TileJobMessage {
  id: number;
  bytes: ArrayBuffer;
}

/** Worker → main thread: `{ ready: true }` once on start, then one answer per job. */
export type TileJobAnswer = { ready: true } | { id: number; data: TileSoAData } | { id: number; error: string };

/** The worker's side of a job: decode and name the buffers to transfer. */
export function runTileJob(m: TileJobMessage): { answer: TileJobAnswer; transfer: ArrayBuffer[] } {
  try {
    const data = decodeTileSoAData(m.bytes);
    return { answer: { id: m.id, data }, transfer: tileSoATransfer(data) };
  } catch (e) {
    return { answer: { id: m.id, error: e instanceof Error ? e.message : String(e) }, transfer: [] };
  }
}

/** Decodes tile bytes for the tile store; see {@link TileDecodePool}. */
export interface TileDecoder {
  decode(bytes: ArrayBuffer | Uint8Array, signal?: AbortSignal): Promise<Tile | TileSoA>;
  destroy(): void;
}

export interface TileDecodePoolOptions {
  /** Workers, default 1. */
  size?: number;
  /** A worker that has not said it is ready this long after its first job is given up. Default 2000. */
  bootMs?: number;
}

interface Job {
  id: number;
  /** The host's bytes (decoded here on a fallback) and the copy transferred to a worker. */
  source: Uint8Array;
  bytes: Uint8Array;
  resolve(t: Tile | TileSoA): void;
  reject(e: unknown): void;
  signal?: AbortSignal;
  onAbort?: () => void;
  /** Aborted while in a worker: settled already, its answer only frees the worker. */
  dropped?: boolean;
}

interface Slot {
  worker: TileWorkerLike;
  job: Job | null;
  ready: boolean;
  boot: ReturnType<typeof setTimeout> | null;
}

const abortError = () => (typeof DOMException === "function" ? new DOMException("tile decode aborted", "AbortError") : new Error("tile decode aborted"));

export class TileDecodePool implements TileDecoder {
  private readonly slots: Slot[] = [];
  private readonly queue: Job[] = [];
  private seq = 0;
  private broken = false;
  private destroyed = false;
  private readonly size: number;
  private readonly bootMs: number;
  /** Jobs decoded by workers and on the main thread (tests, perf). */
  readonly stats = { worker: 0, fallback: 0 };

  constructor(
    private readonly factory: TileWorkerFactory | null,
    opts: TileDecodePoolOptions = {},
  ) {
    this.size = Math.max(1, Math.floor(opts.size ?? 1));
    this.bootMs = opts.bootMs ?? 2000;
    if (!factory) this.broken = true;
  }

  /** Whether decoding runs in workers (false once it fell back to the main thread). */
  get usingWorkers(): boolean {
    return !this.broken && !this.destroyed;
  }

  decode(bytes: ArrayBuffer | Uint8Array, signal?: AbortSignal): Promise<Tile | TileSoA> {
    if (signal?.aborted) return Promise.reject(abortError());
    if (this.broken || this.destroyed) return this.mainThread(bytes);
    return new Promise<Tile | TileSoA>((resolve, reject) => {
      // A copy: transferring the host's own buffer would detach it.
      const src = ArrayBuffer.isView(bytes) ? new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength) : new Uint8Array(bytes);
      const job: Job = { id: ++this.seq, source: src, bytes: src.slice(), resolve, reject, signal };
      if (signal) {
        job.onAbort = () => this.cancel(job);
        signal.addEventListener("abort", job.onAbort, { once: true });
      }
      this.queue.push(job);
      this.pump();
    });
  }

  /** Terminates the workers; jobs waiting are rejected. */
  destroy(): void {
    if (this.destroyed) return;
    this.destroyed = true;
    for (const s of this.slots.splice(0)) {
      if (s.boot !== null) clearTimeout(s.boot);
      s.worker.terminate();
      if (s.job && !s.job.dropped) this.settle(s.job, null, abortError());
    }
    for (const j of this.queue.splice(0)) this.settle(j, null, abortError());
  }

  private mainThread(bytes: ArrayBuffer | Uint8Array): Promise<Tile> {
    this.stats.fallback++;
    try {
      return Promise.resolve(decodeTile(bytes));
    } catch (e) {
      return Promise.reject(e);
    }
  }

  private cancel(job: Job): void {
    const q = this.queue.indexOf(job);
    if (q >= 0) this.queue.splice(q, 1);
    // A job in a worker runs on: the worker stays busy until it answers.
    if (this.slots.some((s) => s.job === job)) job.dropped = true;
    this.settle(job, null, abortError());
  }

  private settle(job: Job, tile: Tile | TileSoA | null, error?: unknown): void {
    if (job.onAbort) job.signal?.removeEventListener("abort", job.onAbort);
    job.onAbort = undefined;
    if (tile) job.resolve(tile);
    else job.reject(error);
  }

  private pump(): void {
    if (this.broken || this.destroyed) return;
    while (this.queue.length) {
      let slot = this.slots.find((s) => s.job === null);
      if (!slot && this.slots.length < this.size) slot = this.spawn() ?? undefined;
      if (this.broken) return;
      if (!slot) return;
      const job = this.queue.shift()!;
      slot.job = job;
      const msg: TileJobMessage = { id: job.id, bytes: job.bytes.buffer as ArrayBuffer };
      try {
        slot.worker.postMessage(msg, [msg.bytes]);
      } catch {
        // Nothing was transferred if posting threw: decode here instead.
        slot.job = null;
        this.queue.unshift(job);
        this.fail();
        return;
      }
      if (!slot.ready && slot.boot === null) slot.boot = setTimeout(() => this.fail(), this.bootMs);
    }
  }

  private spawn(): Slot | null {
    let worker: TileWorkerLike;
    try {
      worker = this.factory!();
    } catch {
      this.fail();
      return null;
    }
    const slot: Slot = { worker, job: null, ready: false, boot: null };
    worker.addEventListener("message", (e) => this.answer(slot, e.data as TileJobAnswer));
    worker.addEventListener("error", () => this.fail());
    worker.addEventListener("messageerror", () => this.fail());
    this.slots.push(slot);
    return slot;
  }

  private answer(slot: Slot, m: TileJobAnswer): void {
    if (this.destroyed || !m) return;
    if ("ready" in m) {
      slot.ready = true;
      if (slot.boot !== null) clearTimeout(slot.boot);
      slot.boot = null;
      return;
    }
    const job = slot.job;
    if (!job || job.id !== m.id) return;
    slot.job = null;
    // A dropped job was settled when it was aborted.
    if (!job.dropped) {
      if ("data" in m) {
        this.stats.worker++;
        this.settle(job, new TileSoA(m.data));
      } else this.settle(job, null, new Error(m.error));
    }
    this.pump();
  }

  /** Workers are not usable here: stop them and decode every job left on the main thread. */
  private fail(): void {
    if (this.broken || this.destroyed) return;
    this.broken = true;
    const left: Job[] = [];
    for (const s of this.slots.splice(0)) {
      if (s.boot !== null) clearTimeout(s.boot);
      try {
        s.worker.terminate();
      } catch {
        /* already gone */
      }
      // Its copy went to the worker; the host's bytes are decoded instead.
      if (s.job && !s.job.dropped) left.push(s.job);
    }
    left.push(...this.queue.splice(0));
    for (const j of left) {
      this.stats.fallback++;
      try {
        this.settle(j, decodeTile(j.source));
      } catch (e) {
        this.settle(j, null, e);
      }
    }
  }
}

/**
 * The default worker: `tileWorker.js` next to this module, as a module worker. Bundlers that
 * understand `new Worker(new URL(…, import.meta.url))` (Vite, webpack 5, Parcel, esbuild with
 * a plugin) ship it as its own file. Null when `Worker` does not exist.
 */
export function defaultTileWorkerFactory(): TileWorkerFactory | null {
  if (typeof Worker === "undefined") return null;
  return () => new Worker(new URL("./tileWorker.js", import.meta.url), { type: "module", name: "amba-tile-decode" }) as unknown as TileWorkerLike;
}
