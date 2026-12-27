/**
 * The colours of the canvas that follow the theme: the headers, the lines and the selection. A host sets them as
 * `--ao-sheet-*` variables, like the colours of everything else; those it leaves out keep the grid's own. The paper
 * and what the file says about its cells stay as they are.
 */
import { DARK_HEADERS, LIGHT_PALETTE } from "amba-office-render";
import { onBeforeUnmount, onMounted, shallowRef, watch, type Ref } from "vue";
import type { SheetGridOptions } from "./useSheetGrid";

type Palette = ReturnType<NonNullable<SheetGridOptions["palette"]>>;

const VARIABLES = {
  headerBg: "--ao-sheet-header",
  headerText: "--ao-sheet-header-text",
  headerLine: "--ao-sheet-header-line",
  headerActiveBg: "--ao-sheet-header-active",
  headerActiveText: "--ao-sheet-header-active-text",
  grid: "--ao-sheet-grid",
  frozenLine: "--ao-sheet-frozen-line",
  selectionFill: "--ao-sheet-selection-fill",
  selectionLine: "--ao-sheet-selection-line",
} as const satisfies Partial<Record<keyof Palette, string>>;

/** `root`: the element of the editor. `changed`: the grid has to paint again. */
export function useSheetPalette(root: Readonly<Ref<HTMLElement | null>>, dark: () => boolean, changed: () => void): () => Palette {
  const own = shallowRef<Partial<Palette>>({});
  function read() {
    if (!root.value) return;
    const style = getComputedStyle(root.value);
    const set = Object.entries(VARIABLES).map(([name, variable]) => [name, style.getPropertyValue(variable).trim()] as const);
    const now: Partial<Palette> = Object.fromEntries(set.filter(([, colour]) => colour));
    if (JSON.stringify(now) === JSON.stringify(own.value)) return;
    own.value = now;
    changed();
  }
  watch([root, dark], read, { flush: "post" });
  // A theme is changed on the page, which a canvas does not notice.
  const page = new MutationObserver(read);
  onMounted(() => {
    read();
    page.observe(document.documentElement, { attributes: true, attributeFilter: ["class", "data-theme", "style"] });
  });
  onBeforeUnmount(() => page.disconnect());
  return () => (dark() ? { ...LIGHT_PALETTE, ...DARK_HEADERS, ...own.value } : { ...LIGHT_PALETTE, ...own.value });
}
