/*
 * Test helper only (not published).
 */
/**
 * An in-process stand-in for `tileWorker.ts` (jsdom and Node have no `Worker`): messages go
 * through `structuredClone` with their transfer lists, as `postMessage` does, and the job
 * runs on a later macrotask through the worker's own `runTileJob`. Options make it fail the
 * ways a real worker does.
 */
import { runTileJob, type TileJobMessage, type TileWorkerLike } from "./tileDecodePool.js";

type Listener = (e: { data?: unknown }) => void;

export interface FakeWorkerOptions {
  /** Never says ready and never answers (a script blocked without an error event). */
  silent?: boolean;
  /** Fires `error` instead of starting (a CSP or a 404 on the script). */
  failToLoad?: boolean;
  /** Called with the time of each answer's clone and listeners (the main-thread side), for timing. */
  onAnswer?(ms: number): void;
}

export class FakeTileWorker implements TileWorkerLike {
  private readonly listeners = new Map<string, Listener[]>();
  /** Jobs received, in order. */
  readonly jobs: number[] = [];
  terminated = false;

  constructor(private readonly opts: FakeWorkerOptions = {}) {
    setTimeout(() => {
      if (this.terminated) return;
      if (opts.failToLoad) this.emit("error", {});
      else if (!opts.silent) this.emit("message", { data: { ready: true } });
    }, 0);
  }

  addEventListener(type: string, fn: Listener): void {
    this.listeners.set(type, [...(this.listeners.get(type) ?? []), fn]);
  }

  postMessage(message: unknown, transfer: Transferable[] = []): void {
    const m = structuredClone(message, { transfer }) as TileJobMessage;
    this.jobs.push(m.id);
    if (this.opts.silent || this.opts.failToLoad) return;
    setTimeout(() => {
      if (this.terminated) return;
      const { answer, transfer: back } = runTileJob(m);
      // Timed as main-thread work: the clone (both halves of postMessage) and the listeners.
      const t0 = performance.now();
      this.emit("message", { data: structuredClone(answer, { transfer: back }) });
      this.opts.onAnswer?.(performance.now() - t0);
    }, 0);
  }

  terminate(): void {
    this.terminated = true;
  }

  private emit(type: string, e: { data?: unknown }): void {
    for (const fn of this.listeners.get(type) ?? []) fn(e);
  }
}
