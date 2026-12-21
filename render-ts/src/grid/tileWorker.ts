/**
 * Module worker of {@link TileDecodePool} (`tileDecodePool.ts`): decodes tile bytes into
 * struct-of-arrays data and posts it back with its buffers transferred. Says `{ ready: true }`
 * once loaded. Needs `worker-src 'self'` (and `script-src 'self'` for its import) in the
 * page's or the worker response's CSP; no eval, no network, no blob or data URLs.
 */
import { runTileJob, type TileJobMessage } from "./tileDecodePool.js";

interface WorkerScope {
  addEventListener(type: "message", fn: (e: { data: TileJobMessage }) => void): void;
  postMessage(message: unknown, transfer?: Transferable[]): void;
}

const scope = globalThis as unknown as WorkerScope;
scope.addEventListener("message", (e) => {
  const { answer, transfer } = runTileJob(e.data);
  scope.postMessage(answer, transfer);
});
scope.postMessage({ ready: true });
