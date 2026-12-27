/**
 * An LRU sized by bytes, not by entry count: the canvas grid's tile cache
 * keeps as many decoded tiles as fit a memory budget, so a narrow sheet keeps many tiles and a
 * wide, dense one fewer. Insertion order is recency: `get` and `set` move an entry to the end.
 */
export class BudgetLru<K, V> {
  private readonly map = new Map<K, { value: V; bytes: number }>();
  private total = 0;

  constructor(readonly budget: number) {}

  get size(): number {
    return this.map.size;
  }

  /** Estimated bytes held. */
  get bytes(): number {
    return this.total;
  }

  has(k: K): boolean {
    return this.map.has(k);
  }

  /** The value without changing its recency. */
  peek(k: K): V | undefined {
    return this.map.get(k)?.value;
  }

  /** The value, now the most recent. */
  get(k: K): V | undefined {
    const e = this.map.get(k);
    if (!e) return undefined;
    this.map.delete(k);
    this.map.set(k, e);
    return e.value;
  }

  /** True when `bytes` more fit without evicting anything. */
  fits(bytes: number): boolean {
    return this.total + bytes <= this.budget;
  }

  /**
   * Stores `value` as the most recent entry, then evicts the oldest ones until the cache is
   * within its budget. Entries `keep` returns true for are not evicted (the viewport's tiles);
   * the newest entry never is, so one oversized value still stays.
   */
  set(k: K, value: V, bytes: number, keep?: (k: K) => boolean) {
    this.delete(k);
    this.map.set(k, { value, bytes });
    this.total += bytes;
    this.trim((old) => old === k || !!keep?.(old));
  }

  /** Evicts the oldest entries that `keep` does not hold until the cache is within its budget. */
  trim(keep?: (k: K) => boolean) {
    if (this.total <= this.budget) return;
    for (const [old, e] of this.map) {
      if (this.total <= this.budget) break;
      if (keep?.(old)) continue;
      this.map.delete(old);
      this.total -= e.bytes;
    }
  }

  delete(k: K): boolean {
    const e = this.map.get(k);
    if (!e) return false;
    this.map.delete(k);
    this.total -= e.bytes;
    return true;
  }

  clear() {
    this.map.clear();
    this.total = 0;
  }
}
