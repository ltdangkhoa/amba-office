<script lang="ts">
import { registerIconCollections } from "../icon";
import { SLIDE_ICONS } from "./icons";

registerIconCollections([SLIDE_ICONS]);
</script>

<script setup lang="ts">
/**
 * Slide view on canvas: slides drawn by the Rust renderer (`pptx_slide_layout`, `pptx_slide`) and painted on canvases. A thumbnail
 * strip (the same display lists, scaled down), the current slide fitted to the width or zoomed
 * 50–200 %, a collapsible speaker notes pane, ←/→/PageUp/PageDown/Home/End, find across slides
 * (⌘F) with every match highlighted, and "copy slide text". "Go to a place" targets: `#s2`,
 * `#s2:"…"`, `#s2:shape=Name` and `#"…"`. A deck the renderer cannot draw emits `fallback` and
 * the host shows the existing slide preview.
 * Text selection with the mouse in reading order (`useSlideSelection`), ⌘C, and
 * the place menu on a right-click, Shift+F10 or the ContextMenu key (`useSlidePlaces`).
 * The user adds, duplicates, deletes and reorders slides from the thumbnail
 * strip (`SlideThumbStrip`, `useSlideStrip`), with ⌘Z / ⌘⇧Z undo through the write's revision.
 * The user types on a slide (`useSlideTyping`): double-click, Enter or F2 on a text
 * shape edits one paragraph in place, saved on idle, blur and Esc; each save is one undo step.
 * "Export PDF" (toolbar and context menu, `SlideExportPdf`) emits `exportPdf`; the host
 * runs `pptx_export_pdf` and shows the same notice as the Word export.
 * With `viewer` of the port only the slide is there, and `view` drives it.
 */
import { wholeCalls } from "amba-office-render";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { Icon } from "../icon";
import { PlaceHistory } from "../history";
import ViewerNotice from "../document/ViewerNotice.vue";
import { withWholeCalls } from "../document/wholePort";
import { officeView, readsOnly, viewerOf } from "../document/viewer";
import { withSystemKeys } from "../lib/systemKeys";
import { provideSlidePort, SLIDE_READS, useSlidePort } from "./port";
import type { DocumentTarget, DocumentTargetResult, DocumentMenuItem, DocumentMenuRequest } from "../document/host";
import type { SlidePtRect, SlideShapeInfo } from "./types";
import SlideCanvas, { type SlideMark } from "./SlideCanvas.vue";
import SlideChartDataDialog from "./SlideChartDataDialog.vue";
import { useSlideInsert } from "./useSlideInsert";
import SlideNotesPane from "./SlideNotesPane.vue";
import SlideThumbStrip from "./SlideThumbStrip.vue";
import { copyToClipboard } from "./slideClipboard";
import { fetchOrder, type StripWindow } from "./slideStripWindow";
import SlideHeldBar from "./SlideHeldBar.vue";
import SlideTypingLayer from "./SlideTypingLayer.vue";
import SlidePlaceholderPrompts from "./SlidePlaceholderPrompts.vue";
import SlideToolbar from "./SlideToolbar.vue";
import SlideTransformBox from "./SlideTransformBox.vue";
import SlideSmartArtNote from "./SlideSmartArtNote.vue";
import { nextZoom, type ZoomMode } from "./slideZoom";
import { useSlideTransform, type TransformKind } from "./useSlideTransform";
import { useSlideTyping } from "./useSlideTyping";
import { together, useSlideNotes } from "./useSlideNotes";
import { changeAt, useSlideChanges } from "./useSlideChanges";
import { useSlidePlaceholders } from "./useSlidePlaceholders";
import { useSlideFormat } from "./useSlideFormat";
import { useSlideLevels } from "./useSlideLevels";
import { numericId, useSlideObjects } from "./useSlideObjects";
import { useSlideTable } from "./useSlideTable";
import { useSlideArrange } from "./useSlideArrange";
import { useSlidePdf } from "./useSlidePdf";
import { useSlideTableCell } from "./useSlideTableCell";
import { useSlideTools } from "./useSlideTools";
import type { ResizeHandle } from "./slideXfrm";
import { shapeKey, shapesOf } from "./slideSelection";
import { useSlideDeck } from "./useSlideDeck";
import { useSlidePlaces } from "./useSlidePlaces";
import { useSlideSelection } from "./useSlideSelection";
import { useSlideStrip } from "./useSlideStrip";
import { paragraphsOf, resolveSlideTarget, slidePlainText, type SlideHit } from "./slideText";
import { firstMarked, MARKS_MAX } from "../text/find";
import { useSlideFind } from "./useSlideFind";
import type { SlideTextKey } from "./slideMessages";

const props = defineProps<{
  initialSlideIndex?: number;
  target?: DocumentTarget | null;
  targetKey?: number;
  /** The file is locked: no edits, one lock badge. */
  readOnly?: boolean;
  /** The host is writing the PDF. */
  exportingPdf?: boolean;
  /** The host writes a PDF on `exportPdf`: the button and the menu entry show. */
  pdfExport?: boolean;
  /** The host saves a `.pptx` copy on `upgradeLegacy`: the view offers one for a `.ppt`. */
  saveCopy?: boolean;
}>();

const emit = defineEmits<{
  (e: "targetResult", result: DocumentTargetResult): void;
  (e: "fallback", message: string): void;
  /** "Upgrade to .pptx" on a legacy .ppt. */
  (e: "upgradeLegacy"): void;
  (e: "update:slideIndex", index: number): void;
  (e: "placeSelected", place: DocumentTarget | null): void;
  (e: "requestContextMenu", payload: DocumentMenuRequest): void;
  (e: "exportPdf", opts: { notes: boolean }): void;
}>();

/** What the slides, the bars and the edits ask of the host; it names the file shown. */
const given = useSlidePort<SlideTextKey>();
/** Only shown: no write goes past this line, whatever the parts below do. */
const { viewing, navigator } = viewerOf(given);
const texted = withSystemKeys(viewing ? withWholeCalls(given, (calls) => readsOnly(calls, SLIDE_READS)) : given);
provideSlidePort(texted);
const port = withWholeCalls(texted, wholeCalls);
const { t, PicturePicker, barEnd } = port;

/** Space around the slide, CSS px; thumbnail width, CSS px. */
const PAD = 24;
const THUMB_W = 132;
const PX_PER_PT = 96 / 72;

const rootRef = ref<HTMLElement | null>(null);
const bodyRef = ref<HTMLElement | null>(null);
const bodyW = ref(800);
const bodyH = ref(500);
const dpr = ref(typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1);
const zoom = ref<ZoomMode>("fit");
const thumbsOpen = ref(true);
const stripShown = computed(() => (viewing ? navigator.value : thumbsOpen.value));
const notesOpen = ref(port.setting.load("notesOpen") !== "0");
watch(notesOpen, (open) => port.setting.save("notesOpen", open ? "1" : "0"));
const current = ref(Math.max(0, props.initialSlideIndex ?? 0));
const copied = ref(false);

/** A slide asked for while only the first ones are there: shown once all are. */
const wanted = ref<number | null>(null);

const deck = useSlideDeck({ port, first: () => (wanted.value === null ? [current.value] : [current.value, wanted.value]) });
const layout = deck.layout;
/** Only the first slides are there. */
const partial = () => !!layout.value?.partial;
const count = computed(() => layout.value?.slideCount ?? 0);
const paragraphs = computed(() => (layout.value ? paragraphsOf(layout.value) : []));

watch(deck.error, (e) => {
  if (e) emit("fallback", e);
});

const fitScale = computed(() => Math.min(4, Math.max(0.1, (bodyW.value - 2 * PAD) / (layout.value?.width ?? 960))));
const scale = computed(() => (zoom.value === "fit" ? fitScale.value : (zoom.value / 100) * PX_PER_PT));
const zoomPercent = computed(() => Math.round((scale.value / PX_PER_PT) * 100));
const thumbScale = computed(() => THUMB_W / (layout.value?.width ?? 960));

function setZoom(z: ZoomMode) {
  zoom.value = z === "fit" ? "fit" : Math.min(200, Math.max(50, Math.round(z)));
}
/** ⌘+ / ⌘−: the next fixed size, or fit when it is the next size down (as in PowerPoint). */
function zoomStep(dir: 1 | -1) {
  setZoom(nextZoom(zoomPercent.value, dir, Math.round((fitScale.value / PX_PER_PT) * 100)));
}

// ─── Navigation ───
/** Counts the slides asked for: a place or a hit found later does not take the person away from a newer one. */
let asked = 0;
function go(i: number) {
  if (!count.value) return;
  asked++;
  wanted.value = partial() && i >= count.value ? i : null;
  if (wanted.value === null) show(i);
}
function show(i: number) {
  const n = count.value;
  const next = Math.min(n - 1, Math.max(0, i));
  if (next !== current.value) {
    current.value = next;
    emit("update:slideIndex", next);
  }
  void nextTick(() => {
    bodyRef.value?.scrollTo?.({ top: 0 });
    thumbStrip.value?.reveal(next);
  });
}

// Slides wanted now: the current one and its neighbours first, then the thumbnails in or near
// the strip's view (the strip is virtual: it asks for those only, nearest to its middle first).
const thumbStrip = ref<InstanceType<typeof SlideThumbStrip> | null>(null);
const stripWindow = shallowRef<StripWindow | null>(null);
watch(
  [layout, current, stripShown, stripWindow],
  () => {
    const n = count.value;
    if (!n) return;
    if (partial()) {
      if (current.value >= n) wanted.value ??= current.value;
    } else if (wanted.value !== null) {
      const slide = wanted.value;
      wanted.value = null;
      show(slide);
    }
    if (current.value >= n) current.value = n - 1;
    const c = current.value;
    const first = [c, c + 1, c - 1];
    const w = stripShown.value ? stripWindow.value : null;
    deck.ensure(w ? [...first, ...fetchOrder(w)] : first, true);
  },
  { immediate: true },
);

watch(port.file.key, () => (wanted.value = null), { flush: "sync" });

const info = computed(() => layout.value?.slides[current.value] ?? null);

// ─── Find ───
const { findOpen, query, hits, hitIndex, findMore, findInput, stepHit, findCount, openFind, closeFind, onFindKeydown } = useSlideFind({ paragraphs: () => paragraphs.value, partial, asked: () => asked, go, focusRoot: () => rootRef.value?.focus(), t });
const keepFindInput = (el: unknown) => void (findInput.value = el as HTMLInputElement | null);

// ─── "Go to a place" targets ───
const refHit = shallowRef<SlideHit | null>(null);
const refSlide = ref<number | null>(null);
const refShape = shallowRef<SlidePtRect | null>(null);
const targetActive = ref(false);
function clearTarget() {
  refHit.value = null;
  refSlide.value = null;
  refShape.value = null;
  targetActive.value = false;
}
port.useHighlightDismiss(targetActive, clearTarget);

/** The target waits for the slides that are not there yet; `asked` then. */
let waitsSince: number | null = null;
function applyTarget() {
  clearTarget();
  const target = props.target;
  const l = layout.value;
  if (!target || !l) return;
  const since = waitsSince;
  waitsSince = null;
  const place = resolveSlideTarget(l, paragraphs.value, target);
  if (place === "unsupported") return emit("targetResult", "unsupported");
  if (!place && l.partial) {
    if (since === null) wanted.value = null;
    return void (waitsSince = since ?? asked);
  }
  if (!place) return emit("targetResult", "not_found");
  if (since === null || since === asked) go(place.slide);
  refSlide.value = place.slide;
  refHit.value = place.hit;
  refShape.value = place.shape ?? null;
  targetActive.value = true;
  emit("targetResult", "found");
}
watch(
  () => [props.target, props.targetKey, layout.value] as const,
  ([target, key, now], before) => {
    const same = before && target === before[0] && key === before[1];
    if (!same) waitsSince = null;
    // Found among the first slides: the others of the same version change nothing about it.
    else if (waitsSince === null && before[2]?.partial && now?.fileVersion === before[2].fileVersion) return;
    applyTarget();
  },
  { immediate: true },
);

const marks = computed<SlideMark[]>(() => {
  const out: SlideMark[] = [];
  const c = current.value;
  if (refHit.value?.slide === c) for (const rect of refHit.value.rects) out.push({ rect, kind: "ref" });
  if (refShape.value && refSlide.value === c) out.push({ rect: refShape.value, kind: "shape" });
  const now = hits.value[hitIndex.value];
  const here = hits.value.filter((h) => h.slide === c);
  const first = firstMarked(here.length, here.indexOf(now));
  for (const h of here.slice(first, first + MARKS_MAX)) for (const rect of h.rects) out.push({ rect, kind: h === now ? "current" : "find" });
  const picked = objects.shapeById(objects.selectedShape.value);
  if (picked) out.push({ rect: picked.rect, kind: "shape" });
  out.push(...selection.marks.value, ...extras.marks.value, ...typing.marks.value);
  return out;
});

// ─── Selection, copy and the place menu ───
const selection = useSlideSelection({ layout: () => layout.value, slide: () => current.value });
const flashCopied = () => void ((copied.value = true), setTimeout(() => (copied.value = false), 1500));
const pdf = useSlidePdf({ setting: port.setting, exporting: () => !!props.exportingPdf, send: (opts) => emit("exportPdf", opts) });
/** The user's actions on the shape under a right-click, which selects it. */
function menuOf(shape: SlideShapeInfo | null, pt: { x: number; y: number } | null): DocumentMenuItem[] {
  const own = objects.shapeItems(shape, pt);
  if (pt) cell.pressed(pt.x, pt.y);
  const known = shape && layout.value ? { id: numericId(shape), name: shape.name, place: shapeKey(layout.value, current.value, shape) } : null;
  return [...own, ...placeholders.menuItems(pt), ...extras.menuItems(current.value, known)];
}
const places = useSlidePlaces({
  layout: () => layout.value,
  current: () => current.value, scale: () => scale.value,
  slideEl: () => rootRef.value?.querySelector<HTMLElement>("[data-testid='slides-main']") ?? null,
  focusRoot: () => rootRef.value?.focus({ preventScroll: true }),
  selection,
  labels: () => ({ copy: t("canvas_menu_copy"), find: t("canvas_menu_find") }),
  shapeItems: menuOf,
  onPress: (x, y, alt) => (objects.pressAt(x, y, alt), cell.pressed(x, y)),
  extraItems: () => !props.pdfExport ? [] : [{ id: "export-pdf", label: t("slides_export_pdf"), icon: "mdi:file-pdf-box", disabled: !!props.exportingPdf, run: pdf.run }],
  openFind: viewing ? null : () => void openFind(),
  copy: (text) => void copyText(text),
  emitPlace: (place) => emit("placeSelected", place),
  emitMenu: (req) => emit("requestContextMenu", req),
});
watch(current, () => places.dropSelection());
watch(layout, () => {
  if (!levels.restore()) places.dropSelection();
});
onBeforeUnmount(() => places.dispose());

/** The file shown is locked. The next one waits for the last writes to this one: its lock is not theirs. */
const locked = computed<boolean>((last) => viewing || (last !== undefined && port.closing.isOther() ? last : !!props.readOnly));

// ─── Slide structure edits from the strip ───
const strip = useSlideStrip({
  port,
  locked: () => locked.value,
  layout: () => layout.value,
  current: () => current.value,
  go,
  asked: () => asked,
  reload: deck.reload,
  extraMenu: (slide, single) => objects.layoutItem(slide, single),
  t,
});
const edits = strip.edits;

// ─── Notes, replace image, delete shape, change layout ───
const objects = useSlideObjects({
  edits,
  port,
  layout: () => layout.value,
  current: () => current.value,
  t,
  extraShapeItems: (shape, pt) => [...tables.menuItems(shape, pt), ...arrange.menuItems(shape)],
});
const tables = useSlideTable({ edits, port, layout: () => layout.value, current: () => current.value, t });

// ─── Z-order, Tab through the shapes, copy and paste shapes ───
const arrange = useSlideArrange({
  edits,
  objects,
  port,
  shapes: () => (layout.value ? shapesOf(layout.value, current.value) : []),
  current: () => current.value,
  textSelected: () => !!selection.range.value,
  t,
});
/** Alt-click on the selected shape's box picks the shape beneath it instead of starting a move. */
function onTransformBegin(kind: TransformKind, handle: ResizeHandle | null, e: PointerEvent) {
  if (kind === "move" && e.altKey) return onCanvasPointerDown(e);
  transform.begin(kind, handle, e);
}

// ─── Insert a picture, table or chart; images dropped on the view ───
const insert = useSlideInsert({ edits, objects, port, current: () => current.value, t });
port.drop?.useTarget(rootRef, () => (edits.editable.value && !edits.isPpt.value ? { accepts: insert.accepts, drop: insert.drop } : null));

// ─── The user types on a slide ───
const typing = useSlideTyping({
  edits,
  port,
  layout: () => layout.value,
  paragraphs: () => paragraphs.value,
  current: () => current.value, scale: () => scale.value,
  slideEl: () => rootRef.value?.querySelector<HTMLElement>("[data-testid='slides-main']") ?? null,
  selection,
  onBegin: () => places.dropSelection(),
  focusRoot: () => rootRef.value?.focus({ preventScroll: true }),
  formatKey: (e) => format.formatKey(e),
  levelKey: (dir) => format.levelKey(dir),
  addTableRow: (shape, row) => tables.edit(shape, "row_below", row, 0),
  barEl: () => format.barEl.value,
  go,
});
// ─── The speaker notes in the pane; what is not saved outlives the pane ───
const notes = useSlideNotes({ edits, port, layout: () => layout.value, current: () => current.value, save: objects.saveNotes });
port.closing.offerKept(() => !!layout.value, (place?: string) => changeAt(place, layout.value!, paragraphs.value) ?? (place?.startsWith("notes=") ? layout.value!.slides.map((s) => s.notes) : paragraphs.value.map((p) => p.chars.join("").replace(/\u000b/g, "\n"))));
// ─── Empty placeholders and new text boxes ───
const placeholders = useSlidePlaceholders({
  edits,
  typing,
  layout: () => layout.value,
  current: () => current.value,
  slideEl: () => rootRef.value?.querySelector<HTMLElement>("[data-testid='slides-main']") ?? null,
  scale: () => scale.value,
  selecting: () => !!selection.sel.value,
  t,
});
// ─── The format of the text being typed ───
const format = useSlideFormat({
  edits,
  typing,
  port,
  layout: () => layout.value,
  paragraphs: () => paragraphs.value,
  current: () => current.value,
  t,
});
// ─── Tab / Shift+Tab on a text selection: its paragraphs' levels ───
const levels = useSlideLevels({ edits, selection, port, current: () => current.value, typing: () => typing.active.value });
// ─── The user moves, resizes and rotates the selected shape ───
const transform = useSlideTransform({
  shape: () => objects.shapeById(objects.selectedShape.value),
  editable: () => edits.editable.value,
  canEdit: () => edits.canEdit.value && !port.closing.leaving(),
  canNudge: () => edits.editable.value && !edits.readOnly.value && !!layout.value && !port.closing.leaving(),
  typing: () => typing.active.value,
  textSelected: () => !!selection.range.value,
  scale: () => scale.value,
  slideEl: () => rootRef.value?.querySelector<HTMLElement>("[data-testid='slides-main']") ?? null,
  focusRoot: () => rootRef.value?.focus({ preventScroll: true }),
  current: () => current.value,
  take: objects.takeShape,
  drop: objects.dropShape,
  write: objects.transformShape,
});
// What waits for a moment (a move, typed text and its format, notes) is written before any other edit.
edits.before({ moves: transform.flush, typed: () => (format.writeTyped(), typing.flushText(), notes.flush()) });
const changes = useSlideChanges({ edits, port, flush: () => (transform.leave(), format.flush()) });
port.closing.typedBy(together(together(typing, notes), changes));
// The host's own: its marks on the slides, a shape's history and more menu entries.
const extras = port.extras({ layout, current, root: () => rootRef.value, go, userBusy: () => typing.active.value, locked: () => locked.value, notice: (key) => edits.notify(key, true) });

function onCanvasPointerDown(e: PointerEvent) {
  if (!typing.onPointerDown(e)) places.onPointerDown(e);
}
function onThumbMenu(e: MouseEvent, slide: number) {
  places.onThumbContextMenu(e, slide, strip.menuFor(slide));
}

// ─── The toolbar ───
const cell = useSlideTableCell({ objects, tables, typing, paragraphs: () => paragraphs.value, current: () => current.value });
const tools = useSlideTools({
  strip, typing, format, objects, arrange, insert, placeholders, cell, transform, notes,
  layout: () => layout.value,
  current: () => current.value,
  go,
  pictures: !!PicturePicker,
  pdf: () => !!props.pdfExport,
  zoomElsewhere: () => !!barEnd?.value,
  thumbsOpen,
  notesOpen,
  copied: () => copied.value,
  copyText: copySlideText,
  openFind: () => void openFind(),
  t,
});
/** After a command the keys are the slide's again: the text's being typed, or the view's. */
function backToWork() {
  if (typing.active.value) {
    if (format.barEl.value?.contains(document.activeElement)) typing.refocus();
  } else rootRef.value?.focus({ preventScroll: true });
}

let copies = 0;
/** Puts text on the clipboard; says so when it did not take the last one asked for. */
async function copyText(text: string) {
  const mine = ++copies;
  const ok = await copyToClipboard(text);
  if (mine !== copies) return;
  if (ok) flashCopied();
  else edits.notify("office_kept_copy_failed", true);
}
function copySlideText() {
  const text = slidePlainText(paragraphs.value, current.value);
  if (text) void copyText(text);
}

// ─── Keyboard ───
function onKeydown(e: KeyboardEvent) {
  const el = e.target as HTMLElement | null;
  if (el && ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName)) return;
  if ((e.key === "Enter" || e.key === "F2") && !(e.metaKey || e.ctrlKey || e.altKey) && typing.beginFromSelection(refShape.value ?? objects.shapeById(objects.selectedShape.value)?.rect ?? null)) return e.preventDefault();
  if (!typing.active.value && (transform.handleKey(e) || objects.handleKey(e) || arrange.handleKey(e))) return e.preventDefault();
  if (levels.handleKey(e)) return e.preventDefault();
  if (places.onKey(e)) return;
  if (strip.handleKey(e)) return e.preventDefault();
  const mod = e.metaKey || e.ctrlKey;
  if (!viewing && mod && e.key.toLowerCase() === "f") {
    e.preventDefault();
    void openFind();
    return;
  }
  if (mod && (e.key === "=" || e.key === "+")) return (e.preventDefault(), zoomStep(1));
  if (mod && e.key === "-") return (e.preventDefault(), zoomStep(-1));
  if (mod && e.key === "0") return (e.preventDefault(), setZoom("fit"));
  if (mod) return;
  const moves: Record<string, number> = {
    ArrowRight: 1,
    ArrowDown: 1,
    PageDown: 1,
    ArrowLeft: -1,
    ArrowUp: -1,
    PageUp: -1,
  };
  if (e.key in moves) {
    e.preventDefault();
    go(current.value + moves[e.key]);
  } else if (e.key === "Home") {
    e.preventDefault();
    go(0);
  } else if (e.key === "End") {
    e.preventDefault();
    go((layout.value?.partial ?? count.value) - 1);
  }
}

// ─── Size ───
let observer: ResizeObserver | null = null;
function measure() {
  const r = bodyRef.value?.getBoundingClientRect();
  if (r && r.width > 0) bodyW.value = r.width;
  if (r && r.height > 0) bodyH.value = r.height;
}
let releaseDevHook = () => {};
onMounted(() => {
  measure();
  if (typeof ResizeObserver !== "undefined" && bodyRef.value) {
    observer = new ResizeObserver(measure);
    observer.observe(bodyRef.value);
  }
  rootRef.value?.focus({ preventScroll: true });
  // QA perf (slides-perf): the deck and its decoded slides, dev builds only.
  if (port.debug) releaseDevHook = port.debug({ el: rootRef.value, layout, lists: deck.lists, current, scale, selection, typing });
});
onBeforeUnmount(() => (observer?.disconnect(), releaseDevHook()));

// ─── What a host with bars of its own works with ───
const titles = computed(() => layout.value?.slides.map((s) => s.title) ?? []);
const handle = officeView({
  kind: "slides",
  zoom: {
    get percent() { return zoomPercent.value; },
    get fitted() { return zoom.value === "fit"; },
    set: (percent) => setZoom(percent),
    step: (direction) => zoomStep(direction),
    fit: () => setZoom("fit"),
  },
  parts: {
    get count() { return count.value; },
    get current() { return count.value ? current.value : -1; },
    get names() { return titles.value; },
    go: (index) => go(index),
  },
  find: {
    get query() { return findOpen.value ? query.value : ""; },
    get count() { return hits.value.length; },
    get more() { return findMore.value; },
    get current() { return hits.value.length ? hitIndex.value : -1; },
    options: null,
    search: (text) => ((query.value = text), void (findOpen.value = true)),
    next: () => stepHit(1),
    previous: () => stepHit(-1),
    clear: () => ((findOpen.value = false), void (query.value = "")),
  },
});
/** The one thing a viewer has to say: a copy that the clipboard did not take. */
const copyFailed = computed(() => viewing && edits.notice.value?.text === "office_kept_copy_failed");

defineExpose({ ...extras.exposed, view: handle, selection, current, go, zoom, scale, zoomPercent, setZoom, zoomStep, hits, hitIndex, openFind, query, findOpen, layout, lists: deck.lists, notesOpen, thumbsOpen, strip, edits, typing, notes, objects, insert, format, placeholders });
</script>

<template>
  <div ref="rootRef" class="slide-deck-viewer ao:flex ao:flex-col ao:h-full" tabindex="0" data-testid="slide-deck-viewer" @keydown="onKeydown">
    <SlideToolbar
      v-if="!viewing"
      :tools="tools"
      :edits="edits"
      :format="format"
      :pdf="pdf"
      :layout="layout"
      :current="current"
      :zoom="zoom"
      :zoom-percent="zoomPercent"
      :exporting-pdf="exportingPdf"
      :save-copy="saveCopy"
      :typing="typing.active.value"
      @done="backToWork"
      @zoom-step="zoomStep"
      @fit="setZoom('fit')"
      @upgrade-legacy="emit('upgradeLegacy')"
    />

    <div v-if="findOpen && !viewing" class="sdv-findbar" data-testid="slides-findbar">
      <Icon icon="mdi:magnify" width="14" class="ao:text-muted-foreground" />
      <input
        :ref="keepFindInput"
        v-model="query"
        class="sdv-find-input"
        :placeholder="t('slides_find_placeholder')"
        data-testid="slides-find-input"
        @keydown="onFindKeydown"
      />
      <span v-if="query.trim()" class="sdv-find-count" data-testid="slides-find-count">{{ findCount }}</span>
      <button type="button" class="sdv-btn" :title="t('canvas_find_prev')" :aria-label="t('canvas_find_prev')" data-testid="slides-find-prev" @click="stepHit(-1)">
        <Icon icon="mdi:chevron-up" width="16" />
      </button>
      <button type="button" class="sdv-btn" :title="t('canvas_find_next')" :aria-label="t('canvas_find_next')" data-testid="slides-find-next" @click="stepHit(1)">
        <Icon icon="mdi:chevron-down" width="16" />
      </button>
      <button type="button" class="sdv-btn" :title="t('close')" :aria-label="t('close')" data-testid="slides-find-close" @click="closeFind">
        <Icon icon="mdi:close" width="14" />
      </button>
    </div>

    <SlideHeldBar v-if="!viewing" :held="typing.held.value" :notify="edits.notify" @save="typing.saveHeld" @discard="typing.discardHeld" />
    <SlideHeldBar v-if="!viewing" :held="notes.held.value" notes :notify="edits.notify" @save="notes.saveHeld" @discard="notes.discardHeld" />
    <ViewerNotice v-if="copyFailed" :text="t('office_kept_copy_failed')" />
    <ViewerNotice v-if="info?.unreadable" :text="t('slides_unreadable')" />

    <div class="ao:flex ao:grow ao:min-h-0">
      <SlideThumbStrip
        v-if="stripShown && layout"
        ref="thumbStrip"
        :layout="layout"
        :lists="deck.lists.value"
        :current="current"
        :selected="strip.selected.value"
        :thumb-scale="thumbScale"
        :dpr="dpr"
        :editable="edits.editable.value"
        :can-edit="edits.canEdit.value"
        :flashed="extras.flashedSlides.value"
        @pick="strip.pick"
        @add="strip.add"
        @remove="strip.remove"
        @move="strip.move"
        @menu="onThumbMenu"
        @window="stripWindow = $event"
      />
      <div class="ao:flex ao:flex-col ao:grow ao:min-w-0">
        <div ref="bodyRef" class="sdv-body ao:grow" data-testid="slides-body">
          <div v-if="deck.loading.value && !layout" class="sdv-loading" data-testid="slides-opening">
            <div class="ao:inline-block ao:size-4 ao:rounded-full ao:border-2 ao:border-current ao:border-r-transparent ao:animate-spin ao:text-primary ao:mb-2" role="status" />
            <p class="ao:text-xs ao:mb-0">{{ t("slides_opening") }}</p>
          </div>
          <div v-if="layout && count" class="sdv-stage" :style="{ padding: `${PAD}px` }">
            <SlideCanvas
              :slide="current"
              :list="deck.lists.value.get(current) ?? null"
              :width-pt="layout.width"
              :height-pt="layout.height"
              :scale="scale"
              :dpr="dpr"
              :marks="marks"
              :outlined="refSlide === current && !refHit && !refShape"
              :place-class="port.placeClass"
              data-testid="slides-main"
              @pointerdown="onCanvasPointerDown"
              @mousedown="typing.onMouseDown"
              @dblclick="typing.onDblClick"
              @click="placeholders.onClick"
              @contextmenu="places.onContextMenu"
            >
              <SlideTransformBox v-if="transform.visible.value && transform.frame.value" :frame="transform.frame.value" :scale="scale" :dragging="transform.dragging.value" @begin="onTransformBegin" />
              <SlideSmartArtNote :shape="objects.shapeById(objects.selectedShape.value)" :scale="scale" />
              <SlidePlaceholderPrompts :places="placeholders" :scale="scale" />
              <SlideTypingLayer :typing="typing" :scale="scale" />
            </SlideCanvas>
          </div>
        </div>
        <SlideNotesPane
          v-if="notesOpen && layout && !viewing"
          :typed="notes"
          :notes="info?.notes ?? ''"
          :editable="edits.editable.value"
          :read-only="edits.readOnly.value"
        />
      </div>
    </div>
    <PicturePicker v-if="PicturePicker && objects.picking.value" @pick="objects.replaceImage" @close="objects.picking.value = null" />
    <PicturePicker v-if="PicturePicker && insert.picking.value" :title="t('slides_insert_pick_title')" @pick="insert.insertPicture" @close="insert.picking.value = false" />
    <SlideChartDataDialog
      v-if="objects.chartEditing.value"
      :slide="objects.chartEditing.value.slide"
      :shape-id="objects.chartEditing.value.shapeId"
      @save="insert.saveChartData"
      @close="objects.chartEditing.value = null"
    />
    <PlaceHistory v-if="extras.history.view.value" v-bind="extras.history.view.value" @close="extras.history.close(); rootRef?.focus({ preventScroll: true })" @undo="extras.history.undo" />
  </div>
</template>

<style scoped>
.slide-deck-viewer {
  background: var(--ao-color-muted);
  color: var(--ao-color-foreground);
  outline: none;
  overflow: hidden;
}

.sdv-findbar {
  display: flex;
  align-items: center;
  gap: 4px;
  padding: 4px 8px;
  background: var(--ao-color-card);
  border-bottom: 1px solid var(--ao-color-border);
  font-size: 12px;
  flex: 0 0 auto;
}

.sdv-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border-radius: 6px;
  color: var(--ao-color-muted-foreground);
}

.sdv-btn:hover, .sdv-btn.active {
  color: var(--ao-color-foreground);
  background: var(--ao-color-muted);
}

.sdv-btn:disabled {
  opacity: 0.4;
  pointer-events: none;
}

.sdv-find-input {
  flex: 1;
  min-width: 80px;
  max-width: 320px;
  font-size: 12px;
  padding: 3px 8px;
  border: 1px solid var(--ao-color-border);
  border-radius: 6px;
  background: var(--ao-color-muted);
  color: var(--ao-color-foreground);
}

.sdv-find-count {
  color: var(--ao-color-muted-foreground);
  font-variant-numeric: tabular-nums;
  padding: 0 4px;
}

.sdv-body {
  position: relative;
  overflow: auto;
  min-height: 0;
}

.sdv-stage {
  display: flex;
  justify-content: center;
  min-width: fit-content;
}

.sdv-loading {
  text-align: center;
  padding: 20px;
  color: var(--ao-color-muted-foreground);
}
</style>
