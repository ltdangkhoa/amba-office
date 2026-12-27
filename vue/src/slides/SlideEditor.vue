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
 */
import { wholeCalls } from "amba-office-render";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { Icon } from "../icon";
import { modKey } from "../format-bar";
import { HelpTip } from "../help-tip";
import { PlaceHistory } from "../history";
import { withWholeCalls } from "../document/wholePort";
import { withSystemKeys } from "../lib/systemKeys";
import { provideSlidePort, useSlidePort } from "./port";
import type { DocumentTarget, DocumentTargetResult, DocumentMenuRequest } from "../document/host";
import type { SlidePtRect } from "./types";
import SlideCanvas, { type SlideMark } from "./SlideCanvas.vue";
import SlideExportPdf from "./SlideExportPdf.vue";
import SlideInsertMenu from "./SlideInsertMenu.vue";
import SlideChartDataDialog from "./SlideChartDataDialog.vue";
import { useSlideInsert } from "./useSlideInsert";
import SlideNotesPane from "./SlideNotesPane.vue";
import SlideThumbStrip from "./SlideThumbStrip.vue";
import { copyToClipboard } from "./slideClipboard";
import { fetchOrder, type StripWindow } from "./slideStripWindow";
import SlideHeldBar from "./SlideHeldBar.vue";
import SlideTypingLayer from "./SlideTypingLayer.vue";
import SlidePlaceholderPrompts from "./SlidePlaceholderPrompts.vue";
import SlideFormatBar from "./SlideFormatBar.vue";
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
import type { ResizeHandle } from "./slideXfrm";
import { shapeKey, shapesOf } from "./slideSelection";
import { useSlideDeck } from "./useSlideDeck";
import { useSlidePlaces } from "./useSlidePlaces";
import { useSlideSelection } from "./useSlideSelection";
import { useSlideStrip } from "./useSlideStrip";
import { paragraphsOf, resolveSlideTarget, slidePlainText, type SlideHit } from "./slideText";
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
const texted = withSystemKeys(useSlidePort<SlideTextKey>());
provideSlidePort(texted);
const port = withWholeCalls(texted, wholeCalls);
const { t, PicturePicker, ZoomCluster, barEnd } = port;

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
const notesOpen = ref(port.setting.load("notesOpen") !== "0");
watch(notesOpen, (open) => port.setting.save("notesOpen", open ? "1" : "0"));
const current = ref(Math.max(0, props.initialSlideIndex ?? 0));
const copied = ref(false);

const deck = useSlideDeck({ port, first: () => [current.value] });
const layout = deck.layout;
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
function go(i: number) {
  const n = count.value;
  if (!n) return;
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
  [layout, current, thumbsOpen, stripWindow],
  () => {
    const n = count.value;
    if (!n) return;
    if (current.value >= n) current.value = n - 1;
    const c = current.value;
    const first = [c, c + 1, c - 1];
    const w = thumbsOpen.value ? stripWindow.value : null;
    deck.ensure(w ? [...first, ...fetchOrder(w)] : first, true);
  },
  { immediate: true },
);

const indicator = computed(() => (count.value ? t("slides_slide_of", { slide: current.value + 1, total: count.value }) : ""));
const info = computed(() => layout.value?.slides[current.value] ?? null);

// ─── Find ───
const { findOpen, query, hits, hitIndex, findInput, stepHit, findCount, openFind, closeFind, onFindKeydown } = useSlideFind({ paragraphs: () => paragraphs.value, go, focusRoot: () => rootRef.value?.focus(), t });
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

function applyTarget() {
  clearTarget();
  const target = props.target;
  const l = layout.value;
  if (!target || !l) return;
  const place = resolveSlideTarget(l, paragraphs.value, target);
  if (place === "unsupported") return emit("targetResult", "unsupported");
  if (!place) return emit("targetResult", "not_found");
  go(place.slide);
  refSlide.value = place.slide;
  refHit.value = place.hit;
  refShape.value = place.shape ?? null;
  targetActive.value = true;
  emit("targetResult", "found");
}
watch(() => [props.target, props.targetKey, layout.value] as const, applyTarget, { immediate: true });

const marks = computed<SlideMark[]>(() => {
  const out: SlideMark[] = [];
  const c = current.value;
  if (refHit.value?.slide === c) for (const rect of refHit.value.rects) out.push({ rect, kind: "ref" });
  if (refShape.value && refSlide.value === c) out.push({ rect: refShape.value, kind: "shape" });
  hits.value.forEach((h, i) => {
    if (h.slide === c) for (const rect of h.rects) out.push({ rect, kind: i === hitIndex.value ? "current" : "find" });
  });
  const picked = objects.shapeById(objects.selectedShape.value);
  if (picked) out.push({ rect: picked.rect, kind: "shape" });
  out.push(...selection.marks.value, ...extras.marks.value, ...typing.marks.value);
  return out;
});

// ─── Selection, copy and the place menu ───
const selection = useSlideSelection({ layout: () => layout.value, slide: () => current.value });
const flashCopied = () => void ((copied.value = true), setTimeout(() => (copied.value = false), 1500));
const exportRef = ref<InstanceType<typeof SlideExportPdf> | null>(null);
const places = useSlidePlaces({
  layout: () => layout.value,
  current: () => current.value, scale: () => scale.value,
  slideEl: () => rootRef.value?.querySelector<HTMLElement>("[data-testid='slides-main']") ?? null,
  focusRoot: () => rootRef.value?.focus({ preventScroll: true }),
  selection,
  labels: () => ({ copy: t("canvas_menu_copy"), find: t("canvas_menu_find") }),
  shapeItems: (shape, pt) => [...objects.shapeItems(shape, pt), ...placeholders.menuItems(pt), ...extras.menuItems(current.value, shape && layout.value ? { id: numericId(shape), name: shape.name, place: shapeKey(layout.value, current.value, shape) } : null)],
  onPress: (x, y, alt) => objects.pressAt(x, y, alt),
  extraItems: () => !props.pdfExport ? [] : [{ id: "export-pdf", label: t("slides_export_pdf"), icon: "mdi:file-pdf-box", disabled: !!props.exportingPdf, run: () => exportRef.value?.run() }],
  openFind: () => void openFind(),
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
const locked = computed<boolean>((last) => (last !== undefined && port.closing.isOther() ? last : !!props.readOnly));

// ─── Slide structure edits from the strip ───
const strip = useSlideStrip({
  port,
  locked: () => locked.value,
  layout: () => layout.value,
  current: () => current.value,
  go,
  reload: deck.reload,
  extraMenu: (slide, single) => objects.layoutItem(slide, single),
  t,
});
const edits = strip.edits;
/** A PowerPoint 97–2003 `.ppt`: drawn from its converted pptx, edited and saved as `.ppt`. */
const isLegacyPpt = edits.isPpt;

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
// ─── The format bar over the shape being typed in ───
const format = useSlideFormat({
  edits,
  typing,
  port,
  layout: () => layout.value,
  paragraphs: () => paragraphs.value,
  current: () => current.value, scale: () => scale.value,
  slideEl: () => rootRef.value?.querySelector<HTMLElement>("[data-testid='slides-main']") ?? null,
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
  if (mod && e.key.toLowerCase() === "f") {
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
    go(count.value - 1);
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

defineExpose({ ...extras.exposed, selection, current, go, zoom, scale, zoomPercent, setZoom, zoomStep, hits, hitIndex, openFind, query, findOpen, layout, lists: deck.lists, notesOpen, thumbsOpen, strip, edits, typing, notes, objects, insert, format, placeholders });
</script>

<template>
  <div ref="rootRef" class="slide-deck-viewer ao:flex ao:flex-col ao:h-full" tabindex="0" data-testid="slide-deck-viewer" @keydown="onKeydown">
    <div class="sdv-toolbar">
      <button
        type="button"
        class="sdv-btn"
        :class="{ active: thumbsOpen }"
        :title="t('slides_thumbnails')"
        :aria-label="t('slides_thumbnails')"
        :aria-pressed="thumbsOpen"
        data-testid="slides-thumbs-toggle"
        @click="thumbsOpen = !thumbsOpen"
      >
        <Icon icon="mdi:page-layout-sidebar-left" width="16" />
      </button>
      <button type="button" class="sdv-btn" :title="t('slides_prev')" :aria-label="t('slides_prev')" :disabled="current <= 0" data-testid="slides-prev" @click="go(current - 1)">
        <Icon icon="mdi:chevron-left" width="16" />
      </button>
      <span v-if="indicator" class="sdv-indicator" data-testid="slides-indicator">{{ indicator }}</span>
      <button type="button" class="sdv-btn" :title="t('slides_next')" :aria-label="t('slides_next')" :disabled="current >= count - 1" data-testid="slides-next" @click="go(current + 1)">
        <Icon icon="mdi:chevron-right" width="16" />
      </button>
      <span v-if="info?.hidden" class="sdv-badge" data-testid="slides-hidden">{{ t("slides_hidden") }}</span>
      <span v-if="layout?.truncated" class="sdv-warn" :title="t('slides_truncated_tip')">
        <Icon icon="mdi:alert-outline" width="14" />
      </span>
      <span class="ao:grow" />
      <span v-if="edits.notice.value" class="sdv-notice" :class="{ warn: edits.notice.value.warn }" role="status" data-testid="slides-edit-notice">{{
        t(edits.notice.value.text, edits.notice.value.params)
      }}</span>
      <span v-if="edits.pptRefused.value" class="sdv-notice warn" role="status" data-testid="slides-ppt-refused">
        {{ edits.pptRefusedText.value ?? t("slides_ppt_refused") }}
        <button v-if="saveCopy" type="button" class="sdv-btn" data-testid="slides-ppt-save-copy" @click="emit('upgradeLegacy')">{{ t("slides_ppt_save_copy") }}</button>
      </span>
      <span v-if="isLegacyPpt" class="sdv-readonly" data-testid="slides-legacy-banner">
        <Icon icon="mdi:file-powerpoint-outline" width="14" />
        {{ t("slides_legacy_banner") }}
        <HelpTip :text="t('slides_legacy_tip')" testid="slides-legacy-help" side="bottom" />
      </span>
      <button v-if="isLegacyPpt && !locked && saveCopy" type="button" class="sdv-btn" data-testid="slides-legacy-upgrade" @click="emit('upgradeLegacy')">
        <Icon icon="mdi:lightning-bolt" width="14" />
        {{ t("slides_upgrade_to_pptx") }}
      </button>
      <span v-else-if="edits.locked.value && !barEnd" class="sdv-readonly" data-testid="slides-locked">
        <Icon icon="mdi:lock-outline" width="14" />
        {{ t("office_locked") }}
        <HelpTip :text="t('office_locked_tip')" testid="slides-locked-tip" side="bottom" />
      </span>
      <span v-else-if="edits.editable.value && !edits.locked.value && edits.readOnly.value" class="sdv-readonly" :title="t('canvas_edit_busy_tip')" data-testid="slides-readonly">
        <Icon icon="mdi:lock-outline" width="14" />
        {{ t("canvas_edit_readonly") }}
      </span>
      <button type="button" class="sdv-btn" :title="`${t('canvas_menu_find')} (${modKey()}F)`" :aria-label="t('canvas_menu_find')" data-testid="slides-find-open" @click="openFind">
        <Icon icon="mdi:magnify" width="16" />
      </button>
      <button type="button" class="sdv-btn" :title="copied ? t('slides_copied') : t('slides_copy_text')" :aria-label="t('slides_copy_text')" data-testid="slides-copy" @click="copySlideText">
        <Icon :icon="copied ? 'mdi:check' : 'mdi:content-copy'" width="15" />
      </button>
      <SlideExportPdf v-if="pdfExport" ref="exportRef" :exporting="exportingPdf" @export="emit('exportPdf', $event)" />
      <button
        type="button"
        class="sdv-btn"
        :class="{ active: notesOpen }"
        :title="t('slides_notes')"
        :aria-label="t('slides_notes')"
        :aria-pressed="notesOpen"
        data-testid="slides-notes-toggle"
        @click="notesOpen = !notesOpen"
      >
        <Icon icon="mdi:note-text-outline" width="16" />
      </button>
      <span class="sdv-sep" />
      <ZoomCluster v-if="!barEnd" prefix="slides" :percent="zoomPercent" :fit="zoom === 'fit'" :fit-label="t('slides_fit_width')" @step="zoomStep" @fit="setZoom('fit')" />
      <span v-if="edits.editable.value && isLegacyPpt" class="sdv-off" data-testid="slides-insert-off"><SlideInsertMenu disabled /><HelpTip :text="t('slides_ppt_insert_off')" side="bottom" /></span>
      <SlideInsertMenu v-else-if="edits.editable.value" :disabled="!edits.canEdit.value" @picture="insert.picking.value = true" @table="insert.insertTable" @chart="insert.insertChart" />
      <button v-if="edits.editable.value" type="button" class="sdv-btn" :title="t('slides_add_textbox')" :aria-label="t('slides_add_textbox')" :disabled="!edits.canEdit.value || isLegacyPpt" data-testid="slides-add-textbox" @click="placeholders.addTextBox()">
        <Icon icon="mdi:textbox" width="16" />
      </button>
      <HelpTip :text="edits.editable.value ? `${t('slides_help')}\n${t('slides_help_typing')}\n${t('slides_help_placeholders')}` : t('slides_help')" testid="slides-help" side="bottom" />
    </div>

    <Teleport v-if="barEnd" :to="barEnd">
      <ZoomCluster prefix="slides" :percent="zoomPercent" :fit="zoom === 'fit'" :fit-label="t('slides_fit_width')" @step="zoomStep" @fit="setZoom('fit')" />
    </Teleport>

    <div v-if="findOpen" class="sdv-findbar" data-testid="slides-findbar">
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

    <SlideHeldBar :held="typing.held.value" :notify="edits.notify" @save="typing.saveHeld" @discard="typing.discardHeld" />
    <SlideHeldBar :held="notes.held.value" notes :notify="edits.notify" @save="notes.saveHeld" @discard="notes.discardHeld" />

    <div class="ao:flex ao:grow ao:min-h-0">
      <SlideThumbStrip
        v-if="thumbsOpen && layout"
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
            <SlideFormatBar :format="format" />
          </div>
        </div>
        <SlideNotesPane
          v-if="notesOpen && layout"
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

.sdv-toolbar,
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

.sdv-indicator {
  font-variant-numeric: tabular-nums;
  padding: 0 4px;
  user-select: none;
}

.sdv-badge {
  font-size: 12px;
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--ao-color-muted);
  color: var(--ao-color-muted-foreground);
}

.sdv-warn {
  color: var(--ao-color-warning-strong);
  display: inline-flex;
}

.sdv-sep {
  width: 1px;
  height: 16px;
  background: var(--ao-color-border);
  margin: 0 4px;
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

.sdv-notice {
  color: var(--ao-color-muted-foreground);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
}

.sdv-notice.warn {
  color: var(--ao-color-warning-strong);
}

.sdv-off {
  display: inline-flex;
  align-items: center;
  gap: 2px;
}

.sdv-readonly {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 1px 6px;
  border-radius: 4px;
  background: var(--ao-color-muted);
  color: var(--ao-color-muted-foreground);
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
