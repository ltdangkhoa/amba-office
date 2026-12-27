/**
 * The table and the cell the toolbar's Table tab works on: the cell typed in, or the one pressed last in the
 * selected table. After an edit the same table stays selected, the cell is the same one where it is now, and
 * typing goes on in it.
 */
import { computed, shallowRef } from "vue";
import type { SlideShapeInfo, SlideTableAction } from "./types";
import type { SlideParagraph } from "./slideText";
import type { useSlideObjects } from "./useSlideObjects";
import type { useSlideTable } from "./useSlideTable";
import type { useSlideTyping } from "./useSlideTyping";

export interface SlideTableCellOptions {
  objects: Pick<ReturnType<typeof useSlideObjects>, "selectedShape" | "shapeById" | "selectNew">;
  tables: Pick<ReturnType<typeof useSlideTable>, "edit" | "cellAt" | "cellAfter">;
  typing: Pick<ReturnType<typeof useSlideTyping>, "session" | "begin" | "end">;
  paragraphs: () => SlideParagraph[];
  /** 0-based current slide. */
  current: () => number;
}

type Cell = [number, number];

export function useSlideTableCell(o: SlideTableCellOptions) {
  /** The place pressed last: a point of the slide, or the cell once it is known. */
  const spot = shallowRef<{ slide: number; shape: string; at: { x: number; y: number } | Cell } | null>(null);
  /** The shape worked on: the one typed in, else the selected one. */
  const shape = computed<SlideShapeInfo | null>(() => {
    const x = o.typing.session.value;
    return o.objects.shapeById(x ? String(x.shape) : o.objects.selectedShape.value);
  });
  const table = computed(() => (shape.value?.element === "table" ? shape.value : null));
  const typedCell = () => o.typing.session.value?.cell ?? null;
  /** `spot` when it is in table `t` of the slide shown. */
  const here = (t: SlideShapeInfo) => (spot.value?.shape === t.id && spot.value.slide === o.current() ? spot.value.at : null);
  /** The table worked on, and the cell in it. */
  const known = computed(() => !!table.value && (!!typedCell() || !!here(table.value)));

  /** A press on the slide at slide point (x, y), once it has selected what is there. */
  function pressed(x: number, y: number) {
    const id = o.objects.selectedShape.value;
    spot.value = id === null ? null : { slide: o.current(), shape: id, at: { x, y } };
  }

  /** The cell as the user means it now; null when it is not known. */
  async function cellOf(t: SlideShapeInfo): Promise<Cell | null> {
    const typed = typedCell();
    if (typed) return [...typed] as Cell;
    const at = here(t);
    return at && (Array.isArray(at) ? at : o.tables.cellAt(t, at));
  }

  async function run(action: SlideTableAction): Promise<boolean> {
    const [t, typed] = [table.value, o.typing.session.value];
    if (!t) return false;
    const [id, para, caret, slide] = [Number(t.id), typed?.para ?? 0, typed?.to ?? 0, typed?.slide];
    const cell = cellOf(t);
    await o.typing.end();
    const at = await cell;
    // The text of the cell was not saved: it is open still.
    if (!at || o.typing.session.value) return false;
    const before = spot.value;
    if (!(await o.tables.edit(id, action, at[0], at[1]))) return false;
    const now = await o.tables.cellAfter(id, action, at);
    // The user went on elsewhere meanwhile.
    if (spot.value !== before || o.typing.session.value) return true;
    if (!now || !o.objects.shapeById(t.id)) return true;
    spot.value = { slide: o.current(), shape: t.id, at: now };
    o.objects.selectNew(id);
    const p = typed && o.paragraphs().find((q) => q.slide === slide && q.editShape === t.id && String(q.cell) === String(now) && (q.shapePara ?? 0) === para);
    if (p) o.typing.begin(p, caret);
    return true;
  }

  return { shape, table, known, pressed, run };
}
