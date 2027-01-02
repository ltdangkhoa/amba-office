/**
 * The decoded pictures of pages and slides. Those of what is on screen are always kept. Of the
 * others the ones seen last are kept, up to `IDLE_PICTURE_PIXELS`: the display lists stay, so a
 * page that comes back asks the host for nothing and decodes its pictures again.
 */

/** Decoded pixels kept for pages that are not in the page: about 96 MB. */
export const IDLE_PICTURE_PIXELS = 24_000_000;

interface Listed {
  images: readonly unknown[];
}

interface Size {
  width: number;
  height: number;
}
type Decode = (data: Uint8Array, mime: string, kept?: Size | null) => Promise<ImageBitmap>;

/** `load`, `decode` and `release`: how the pictures of a list are decoded and freed (`amba-office-render`). */
export function pictureStore<L extends Listed>(o: {
  load: (list: L, decode: Decode) => Promise<void>;
  decode: Decode;
  release: (lists: L[]) => void;
}) {
  /** How many views show a list; the ones left longest ago come first. */
  const views = new Map<L, number>();
  const pixels = new WeakMap<L, number>();
  /** Lists their editor has let go: they are not kept once their last view is gone. */
  const gone = new WeakSet<L>();

  function release(list: L) {
    pixels.delete(list);
    o.release([list]);
  }
  const idle = () => [...views].filter(([, n]) => n === 0).map(([list]) => list);
  const sumOf = (lists: L[]) => lists.reduce((n, list) => n + (pixels.get(list) ?? 0), 0);

  function trim() {
    const lists = idle();
    let sum = sumOf(lists);
    for (const list of lists) {
      if (sum <= IDLE_PICTURE_PIXELS) return;
      sum -= pixels.get(list) ?? 0;
      views.delete(list);
      release(list);
    }
  }

  /** Decodes the pictures of `list`, once. Never rejects. */
  async function decode(list: L): Promise<void> {
    if (!list.images.length) return;
    let sum = 0;
    try {
      await o.load(list, async (data, mime, kept) => {
        const picture = await o.decode(data, mime, kept);
        sum += picture.width * picture.height;
        return picture;
      });
    } catch {
      // Drawn without them.
    }
    // 0 when they were decoded before.
    if (sum) pixels.set(list, sum);
    trim();
  }

  return {
    decode,
    /** A view shows `list` from now on; resolves when its pictures can be drawn. */
    show(list: L): Promise<void> {
      if (!list.images.length) return Promise.resolve();
      views.set(list, (views.get(list) ?? 0) + 1);
      return decode(list);
    },
    /** A view that called `show` shows `list` no more. */
    hide(list: L): void {
      const n = views.get(list);
      if (!n) return;
      if (n > 1) return void views.set(list, n - 1);
      views.delete(list);
      if (gone.has(list)) return release(list);
      views.set(list, 0);
      trim();
    },
    /** The editor holds these lists no more: their pictures go at once. */
    drop(lists: Iterable<L>): void {
      for (const list of lists) {
        if (!list.images.length) continue;
        gone.add(list);
        if (!views.get(list)) views.delete(list);
        release(list);
      }
    },
    /** Lists on screen, lists kept beside them, and the decoded pixels of those (tests). */
    held: () => ({ shown: views.size - idle().length, idle: idle().length, idlePixels: sumOf(idle()) }),
  };
}
