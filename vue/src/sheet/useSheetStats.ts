/**
 * The state of the selection stats bar (`SelectionStatsBar`), shown when two or more cells are
 * selected. The loaded tiles answer at once (≈ when they miss cells); the host then reads the exact
 * stats over the whole sheet in the sheet's formats (`readSelectionStats`), after the selection
 * rests, so a drag or typing never waits on it. The user's pick of stats is kept in localStorage
 * under the host's `storageKey`.
 *
 * Without the host's `readSelectionStats` there is no bar (`visible` stays false).
 */
import { computed, getCurrentInstance, onBeforeUnmount, ref, shallowRef, watch, type ShallowRef } from "vue";
import { cellCount, readShown, rememberText, tileStats, type CellRect, type CellRef, type SheetGeometry, type StatKey, type StatsResult, type OfficeLocale } from "amba-office-render";
import type { SheetEditTransport, SheetFileInfo } from "./sheetEditPorts";

/** How long the selection rests before the stats are computed. */
export const STATS_DELAY_MS = 120;

export interface SheetStatsOptions {
  /** The host's reads of the shown file. */
  edit: Pick<SheetEditTransport, "readSelectionStats">;
  file: Pick<SheetFileInfo, "has">;
  geometry: ShallowRef<SheetGeometry | null>;
  ranges: () => CellRect[];
  cell: { loaded: (row: number, col: number) => boolean; at: (row: number, col: number) => CellRef | null };
  sheetName: () => string | undefined;
  locale: () => OfficeLocale;
  /** The stats are counted again when it changes. Without an exact read that has to be `SheetGrid.dataVersion`: the grid gets cells after they were selected. */
  fileVersion: () => unknown;
  /** The host can read this file's cells; false (a CSV, say) keeps the stats of the loaded tiles. */
  exact: () => boolean;
  /** The localStorage key of the user's pick of stats; absent: the pick holds for this view only. */
  storageKey?: string;
}

export function useSheetStats(o: SheetStatsOptions) {
  const offered = () => !!o.edit.readSelectionStats;
  const stats = shallowRef<StatsResult | null>(null);
  const visible = computed(() => offered() && cellCount(o.ranges()) >= 2 && !!stats.value);
  const shown = ref<StatKey[]>(load());

  function load(): StatKey[] {
    try {
      return readShown(o.storageKey === undefined ? null : localStorage.getItem(o.storageKey));
    } catch {
      return readShown(null);
    }
  }
  function toggle(k: StatKey) {
    shown.value = shown.value.includes(k) ? shown.value.filter((x) => x !== k) : [...shown.value, k];
    if (o.storageKey === undefined) return;
    try {
      localStorage.setItem(o.storageKey, JSON.stringify(shown.value));
    } catch {
      // Not remembered (private window); the pick holds for this view.
    }
  }

  /** A stat's text went on the clipboard (`copied` of the bar): a paste of it here is that number. */
  const copied = (text: string) => rememberText(text, o.locale());

  let seq = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;
  async function compute() {
    const geo = o.geometry.value;
    const rs = o.ranges();
    const mine = ++seq;
    if (!geo || !offered() || cellCount(rs) < 2) {
      stats.value = null;
      return;
    }
    stats.value = tileStats(geo, rs, o.cell, o.locale());
    const sheet = o.sheetName();
    if (!o.file.has() || !sheet || !o.exact()) return;
    try {
      const exact = await o.edit.readSelectionStats!(sheet, rs.map((r) => ({ ...r })), o.locale());
      if (mine === seq) stats.value = { ...exact, approx: exact.partial };
    } catch {
      // The tile stats stay (marked ≈ when they missed cells).
    }
  }
  function schedule() {
    if (timer) clearTimeout(timer);
    if (cellCount(o.ranges()) < 2) {
      seq++;
      stats.value = null;
      return;
    }
    timer = setTimeout(() => void compute(), STATS_DELAY_MS);
  }
  watch(() => [o.ranges(), o.sheetName(), o.fileVersion(), o.locale()], schedule, { immediate: true });
  if (getCurrentInstance()) onBeforeUnmount(() => timer && clearTimeout(timer));

  return { stats, visible, shown, toggle, copied, refresh: compute };
}

export type SheetStats = ReturnType<typeof useSheetStats>;
