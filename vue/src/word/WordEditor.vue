<script lang="ts">
import { registerIconCollections } from "../icon";
import { WORD_ICONS } from "./icons";

registerIconCollections([WORD_ICONS]);
</script>

<script setup lang="ts">
/**
 * Word true page view: pages laid out by
 * the Rust engine (`docx_page_layout`, `docx_page`) and painted on canvases, stacked on a grey
 * background as in Word. Only the pages in view ±1 are fetched and painted; zoom fits the width
 * or 50–200 %; side panel with thumbnails and the document map; find (⌘F) with every hit
 * highlighted; a text caret moved by the keys (`WORD_CARET_ENABLED`);
 * drag, double/triple click or Shift+click to select text, ⌘C to copy; right-click asks
 * the host for the place menu. "Go to a place" targets: `#h=…`, `#"…"`, `#p3`, `#para=12`.
 * Typing at the caret: keys go to a hidden textarea at the caret (`useWordTyping`),
 * the typed paragraph is drawn over the page and written to the file (`useWordEditor`);
 * Enter splits a paragraph, Backspace/Delete at its edge joins it; ⌘Z / ⌘⇧Z undo and redo.
 * Tracked changes (`useWordReview`): "All markup" / "Final" and the review pane in the
 * toolbar when the document has changes; Accept/Reject also in the place menu on a change.
 * The format bar (`useWordFormat`): the shared office toolbar, ⌘B / ⌘I / ⌘U.
 * A layout error emits `fallback`; the host may show another view.
 * With `viewer` of the port only the pages are there, and `view` drives them.
 */
import { computed, effectScope, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { HelpTip } from "../help-tip";
import { PlaceHistory } from "../history";
import ViewerNotice from "../document/ViewerNotice.vue";
import { withWholeCalls } from "../document/wholePort";
import { officeView, readsOnly, viewerOf } from "../document/viewer";
import { withSystemKeys } from "../lib/systemKeys";
import { provideWordPort, useWordPort, WORD_READS, type WordTarget, type WordTargetResult, type WordMenuRequest } from "./port";
import WordPageCanvas from "./WordPageCanvas.vue";
import WordPagesSidebar from "./WordPagesSidebar.vue";
import { useWordPages } from "./useWordPages";
import { useWordFind } from "./useWordFind";
import { useWordReplace } from "./useWordReplace";
import { useWordSelection, type Sel } from "./useWordSelection";
import { useCaretFollow } from "./useCaretFollow";
import { useWordCaret } from "./useWordCaret";
import { useWordEditor } from "./useWordEditor";
import { useWordEditView } from "./useWordEditView";
import { isCaretKey } from "./typingKeys";
import { useWordTyping } from "./useWordTyping";
import { storedMarkup, useWordReview } from "./useWordReview";
import WordReviewPane from "./WordReviewPane.vue";
import { useWordView } from "./useWordView";
import { useWordTarget } from "./useWordTarget";
import { useWordMenu } from "./useWordMenu";
import { useWordPointer } from "./useWordPointer";
import { hitTest, wholeCalls } from "amba-office-render";
import WordViewerBars from "./WordViewerBars.vue";
import { pageMeasure } from "./pageMeasure";
import type { PageMark, PageText } from "./pageText";
import { fragmentsOnPage, paragraphTexts, type DocHit } from "./wordDoc";
import { lineAnswers } from "./lineAnswers";
import { linedText } from "./linedText";
import { useWordStories } from "./useWordStories";
import { textKey } from "./storyTarget";
import { keyCaret } from "./caretAim";
import type { DocCaret } from "./caretNav";
import { wordInputHandlers } from "./wordInput";
import { useWordFormat } from "./useWordFormat";
import { useWordList } from "./useWordList";
import { useWordTable } from "./useWordTable";
import { useWordTableResize } from "./useWordTableResize";
import { useWordPage } from "./useWordPage";
import { useWordImage } from "./useWordImage";
import { useWordNotes } from "./useWordNotes";
import { useWordComments } from "./useWordComments";
import WordCommentMargin from "./WordCommentMargin.vue";
import WordImageLayer from "./WordImageLayer.vue";
import type { WordTextKey } from "./wordMessages";

const props = defineProps<{
  /** The file is a Word 97–2003 `.doc`, laid out from its converted docx. */
  legacy?: boolean;
  /** The host saves a `.docx` copy on `upgradeLegacy`: the view offers one for an edit the `.doc` cannot hold. */
  saveCopy?: boolean;
  target?: WordTarget | null;
  targetKey?: number;
  initialScrollTop?: number;
  /** The host shows the file read-only: no text edits. */
  readOnly?: boolean;
  /** The host saves a PDF on `exportPdf`: the View tab has the button. */
  pdfExport?: boolean;
  /** The host saves it now. */
  exportingPdf?: boolean;
}>();

const emit = defineEmits<{
  (e: "targetResult", result: WordTargetResult): void;
  (e: "placeSelected", place: WordTarget | null): void;
  (e: "requestContextMenu", payload: WordMenuRequest): void;
  (e: "fallback", message: string): void;
  (e: "scroll", scrollTop: number): void;
  /** Save a .docx copy of a legacy .doc (an edit the .doc cannot hold). */
  (e: "upgradeLegacy"): void;
  /** Save the document as a PDF. `markup`: with tracked changes, as the pages show them now. */
  (e: "exportPdf", opts: { markup: boolean }): void;
}>();

/** What the pages, the bars and the edits ask of the host; it names the file shown. */
const given = useWordPort<WordTextKey>();
/** Only shown: no write goes past this line, whatever the parts below do. */
const { viewing, navigator } = viewerOf(given);
const texted = withSystemKeys(viewing ? withWholeCalls(given, (calls) => readsOnly(calls, WORD_READS)) : given);
provideWordPort(texted);
const port = withWholeCalls(texted, wholeCalls);
const { t, PicturePicker } = port;

const rootRef = ref<HTMLElement | null>(null);
const bodyRef = ref<HTMLElement | null>(null);
const bars = ref<InstanceType<typeof WordViewerBars> | null>(null);
const sidebarOpen = ref(false);
const sidebarShown = computed(() => (viewing ? navigator.value : sidebarOpen.value));
const sidebarTab = ref<"pages" | "outline">("pages");
const thumbsWanted = ref<number[]>([]);
/** "All markup" (true) or "Final". */
const markup = ref(storedMarkup(port));

// ─── Pages and geometry (zoom, scroll, visible range: `useWordView`) ───
// `pages` needs the visible range and the view needs its layout: the handle is set just below.
const pagesHandle = shallowRef<ReturnType<typeof useWordPages> | null>(null);
const view = useWordView({ layout: () => pagesHandle.value?.layout.value ?? null, bodyRef, onScrolled: (top) => emit("scroll", top) });
const { dpr, scale, tops, contentW, pageLeft, wanted, parts, currentPage, zoom, zoomPercent, scrollToY, reveal, goPage, goHeading, setZoom, zoomStep, anchorAt, visibleRange, scrollTop, bodyH, bodyW, onScroll } = view;
const pages = useWordPages({
  port,
  wanted: () => wanted.value,
  // Our own text writes bump the host's version: the typing lays them out once its write lands.
  hold: () => editor.relayoutDue() || typing.writing(),
  markup: () => markup.value,
});
pagesHandle.value = pages;
const layout = pages.layout;

watch(pages.error, (e) => {
  if (e) emit("fallback", e);
});
watch(wanted, (w) => pages.ensure(w));
watch(thumbsWanted, (w) => sidebarShown.value && pages.ensure(w));

// ─── Page text (selection, find, exact highlights) ───
const measure = pageMeasure(() => pages.lists.value.values());
function textOf(page: number): PageText | null {
  const l = layout.value;
  const lined = pages.linked(page);
  return l && lined ? linedText(lined, fragmentsOnPage(l, page), stories.hfMode.value) : null;
}
// Header/footer mode and text boxes: which fragments the pointer and the caret see.
const stories = useWordStories({
  layout: () => layout.value,
  bodyRef,
  scale: () => scale.value,
  editable: () => editor.editable.value && !editor.readOnly.value,
  release: () => typing.release(),
  focusViewer: () => focusViewer(),
  selection: () => selection,
  notify: (key, warn, params, tip) => editor.notify(key, warn, params, tip),
  create: (kind, section, type) => void page.createHeaderFooter(kind, section, type),
  setPendingCaret: (c, aim) => editor.aims.put(c, aim),
  current: (aim) => editor.aims.current(aim),
  newest: () => editor.layoutCurrent(),
  quietly: (job) => follow.quietly(job),
});
const fragmentsOf = stories.fragmentsOf;

const pageCount = () => layout.value?.pageCount ?? 0;
// What the lines of the pages do not tell is asked of the layout they are of.
const answers = lineAnswers({ host: () => port.host(), layout: () => layout.value, isStale: (e) => port.isStale(e), reload: () => pages.reload() });
const selection = useWordSelection({ textOf, fragmentsOf, pageCount, sameStory: (a, b) => textKey(layout.value, a) === textKey(layout.value, b), typed: () => typing.pointer, answers, readPage: (p) => pages.ensure([p]), unlined: pages.unlined, onUnlined: () => follow.nowhere(), setting: port.setting });
const caret = useWordCaret({
  selection,
  textOf,
  fragmentsOf,
  pageCount,
  ask: answers.step,
  view: {
    pageTop: (p) => tops.value[p] ?? 0,
    pageLeft,
    scale: () => scale.value,
    viewH: () => bodyH.value,
    viewW: () => bodyW.value,
    scrollTop: () => scrollTop.value,
    scrollLeft: () => bodyRef.value?.scrollLeft ?? 0,
    scrollTo: (top, left) => (bodyRef.value && (bodyRef.value.scrollLeft = left), scrollToY(top)),
  },
});
watch(pages.lists, () => {
  selection.normalize();
  caret.pagesChanged();
});
/** The file shown is locked. The next one waits for the last writes to this one: its lock is not theirs. */
const locked = computed<boolean>((last) => viewing || (last !== undefined && port.closing.isOther() ? last : !!props.readOnly));
const editor = useWordEditor({
  port,
  layout: () => layout.value,
  readOnly: () => locked.value,
  viewing,
  lockedNotice: () => "office_locked_tip",
  // A view going away shows no new layout; its typing asks for one when it needs it.
  reload: () => (port.closing.leaving() ? undefined : pages.reload()),
  layOut: () => pages.reload(),
});
/** The page caret at `c`, selecting from `anchor` when given (a selection kept by an edit). */
function setCaret(c: DocCaret, anchor?: DocCaret) {
  if (anchor) selection.setFocus(anchor, false);
  selection.setFocus(c, !!anchor);
  caret.touch();
}
/** The caret goes along with the last writes, too: the keys still queued when the view goes away are for where it stands. */
const carets = effectScope(true);
const follow = carets.run(() => useCaretFollow({ editor, layout, lists: pages.lists, sel: selection.sel, textOf, fragmentsOf, pageCount, ensure: (p) => pages.ensure([p]), unlined: pages.unlined, holdsCaret: () => typing.holdsCaret(), resolving: selection.resolving,
  pointed: selection.pointed, answers: answers.count, onTold: () => emit("placeSelected", selection.place.value) }))!;
carets.run(() => useWordEditView({ modeFor: stories.modeFor, pendingCaret: editor.pendingCaret, layout, lists: pages.lists, textOf, fragmentsOf, setCaret: (c, anchor) => follow.quietly(() => setCaret(c, anchor)), ensure: (p) => pages.ensure([p]), typedAhead: () => typing.typedAhead() }));
// What an action works on: the caret and the selection it was asked for at.
const { range, caretPosition } = keyCaret({ away: () => typing.away(), range: () => selection.range.value, position: () => caret.position(), textOf, fragmentsOf });
/** What a caret key makes of the selection `s`, the caret and the view staying where they are. */
function navFrom(s: Sel, e: KeyboardEvent) {
  const [top, left] = [scrollTop.value, bodyRef.value?.scrollLeft ?? 0];
  const to = follow.aside(s, () => void caret.onKey(e));
  if (bodyRef.value) bodyRef.value.scrollLeft = left;
  scrollToY(top);
  return to;
}
const typing = useWordTyping({
  editor,
  port,
  layOut: () => pages.reload(),
  owed: pages.owed,
  layout,
  textOf,
  fragmentsOf,
  measure,
  caretPosition,
  range,
  setCaret: (c) => follow.quietly(() => setCaret(c)),
  navKey: (e) => follow.quietly(() => navKey(e)),
  navFrom,
  lists: pages.lists,
  readPage: (p) => pages.ensure([p]),
  unlined: pages.unlined,
  onUnlinedPage: selection.onUnlinedPage,
  missing: () => caret.missing(),
  answers,
  dropCaret: () => follow.quietly(() => selection.clear()),
  listKey: (kind, tried, known) => list.key(kind, tried, known),
  inList: (p, sure) => list.inList(p, sure),
  afterEdit: (e) => fmt.typed(e),
  takeFormat: () => fmt.take(),
  writeFormat: () => fmt.flush(),
  holdFormat: (change) => fmt.carry(change),
  typedFormat: () => {
    const p = fmt.pending.value;
    return p ? { paragraph: Number(p.key), at: p.at, len: p.len, change: p.change } : null;
  },
});
port.closing.typedBy(typing);
// Typing brings the caret back into view, as in Word.
watch(
  () => {
    const s = typing.session.value;
    return s?.owned ? `${s.paragraph}:${s.caret}:${s.text}` : null;
  },
  (k) => k !== null && caret.reveal(),
);
/** Keys reach the hidden textarea at the caret while the file takes typing. */
const typingOn = computed(() => caret.enabled && editor.editable.value);
const inputRef = ref<HTMLTextAreaElement | null>(null);
function focusViewer() {
  if (typingOn.value && inputRef.value) inputRef.value.focus({ preventScroll: true });
  else rootRef.value?.focus({ preventScroll: true });
}
function caretOn(page: number) {
  if (typing.paused()) return null;
  const t = typing.caretFor(page);
  return t === undefined ? caret.boxFor(page) : caret.focused.value ? t : null;
}
/** Where the hidden textarea sits (the caret's place, for the IME's candidate window), CSS px. It
 * stays there when the caret goes: a key in it must not scroll the view to the top. */
const inputBox = computed((last?: { left: number; top: number; height: number }) => {
  const c = caret.caret.value;
  if (!c) return last && layout.value ? { ...last, top: Math.max(0, Math.min(last.top, (tops.value[pageCount()] ?? 0) - last.height)) } : { left: 0, top: 0, height: 16 };
  const b = caretOn(c.page) ?? caret.boxFor(c.page);
  const s = scale.value;
  return { left: pageLeft(c.page) + (b?.x ?? 0) * s, top: (tops.value[c.page] ?? 0) + (b?.y ?? 0) * s, height: Math.max(12, (b?.h ?? 12) * s) };
});
const input = wordInputHandlers(typing, inputRef, (n) => !!rootRef.value?.contains(n), (e) => image.handlePaste(e) || table.handlePaste(e));
// The format bar: the shared office toolbar fed by the Word adapter.
const fmt = useWordFormat({ editor, exclusive: typing.exclusive, moved: typing.moved, port, layout, textOf, fragmentsOf,
  range, pagesOf: selection.pagesOf, caretPosition, away: () => typing.away() !== undefined, placeKey: () => JSON.stringify([selection.range.value, caret.caret.value]), t });
// Lists: Tab / Shift+Tab move the level, Enter on an empty item and Backspace at its start end the list.
const list = useWordList({ editor, exclusive: typing.exclusive, fmt, port, tab: (back, first) => table.tabCell(back, first), walking: typing.walking,
  typedCaret: () => (typing.session.value?.owned ? typing.session.value.caret : null) });
// Pictures: "Insert picture", ⌘V of an image, the frame with corner handles, Delete.
const image = useWordImage({ editor, exclusive: typing.exclusive, layout: () => layout.value, lists: () => pages.lists.value, fragmentsOf, caretPosition,
  pageEl: (p) => bodyRef.value?.querySelector<HTMLElement>(`.wpv-page[data-page="${p}"]`) ?? null, scale: () => scale.value, release: () => typing.release(), focusViewer, t, pickable: !!PicturePicker });
// Table edits and the page break: the bar's table menu, the right-click items, ⌘Enter.
const table = useWordTable({ editor, exclusive: typing.exclusive, tab: typing.tab, walking: typing.walking, layout, textOf, fragmentsOf, range, caretPosition,
  select: (from, to) => {
    follow.quietly(() => (to ? setCaret(to, from) : setCaret(from)));
    emit("placeSelected", selection.place.value);
  },
  placeKey: () => JSON.stringify([selection.range.value, caret.caret.value]), focusViewer, t });
// Dragging a column border: the resize cursor, the guide and the write on release.
const tableSize = useWordTableResize({ editor, table, layout: () => layout.value, fragmentsOf, textOf, pageEl: (p) => bodyRef.value?.querySelector<HTMLElement>(`.wpv-page[data-page="${p}"]`) ?? null,
  scale: () => scale.value, release: () => typing.release(), click: (e, p) => void (image.pointerDown(e, p) || clickPage(e, p)) });
/** ⌘C: cells of a table go as tab-separated text and an HTML table, anything else as the selected text. */
async function copyText(): Promise<boolean> {
  return (await table.copyCells()) || selection.copy();
}
// Page setup and the table of contents update: two buttons of the format bar.
const page = useWordPage({ editor, exclusive: typing.exclusive, layout, currentPage: () => currentPage.value, port, t,
  onHeaderFooter: (res, aim) => stories.enterPart(res.part, res.fileVersion, aim), inHeaderMode: () => stories.hfMode.value, caretPosition });
// Footnotes and endnotes inserted at the caret: right-click items, ⌥⌘F / ⌥⌘D.
const notes = useWordNotes({ editor, aims: editor.aims, exclusive: typing.exclusive, layout: () => layout.value, caretPosition, focusViewer, t });
// Comments: the margin beside the pages, ⌥⌘M, reply / resolve / delete on a card.
const comments = useWordComments({ port, editor, exclusive: typing.exclusive, layout, lists: pages.lists, selection, textOf, fragmentsOf, span: () => fmt.span(), caretPosition,
  tops: () => tops.value, scale: () => scale.value, reveal, ensure: (p) => pages.ensure([p]), emitMenu: (req) => emit("requestContextMenu", req), t });
const review = useWordReview({ port, markup, layout, lists: pages.lists, editor, selection, textOf, fragmentsOf, reveal, ensure: (p) => pages.ensure([p]), t });
const find = useWordFind({
  layout: () => layout.value,
  textOf,
  reveal: (h: DocHit) => reveal(h.page, h.y),
});
async function openFind() {
  find.open.value = true;
  const said = selection.text.value.trim();
  if (said && said.length < 100 && !said.includes("\n")) find.query.value = said;
  await bars.value?.focusFind();
}
// Replace in the find bar: one match, or all of the body as one undo step.
const replace = useWordReplace({ editor, exclusive: typing.exclusive, layout: () => layout.value, find });
async function openReplace() {
  await openFind();
  await bars.value?.focusReplace();
}
function closeFind() {
  find.close();
  focusViewer();
}

// ─── "Go to a place" targets ───
const { refPlace, clearTarget, applyTarget, refMarks } = useWordTarget({
  port,
  target: () => (port.closing.isOther() ? null : props.target),
  targetKey: () => props.targetKey,
  layout: () => layout.value,
  textOf,
  reveal,
  goPage,
  report: (result) => emit("targetResult", result),
});

// The host's own: its marks on the pages, a paragraph's history and questions about it.
const extras = port.extras({ root: () => rootRef.value, layout, reveal, userBusy: () => !!typing.session.value, locked: () => editor.locked.value, notice: (key) => editor.notify(key, true) });
const placeHistory = extras.history;
function marksOf(page: number): PageMark[] {
  return [...comments.marksFor(page), ...refMarks(page), ...find.marksFor(page), ...selection.marksFor(page), ...extras.marksFor(page)];
}

// ─── Select all and the edit items of the right-click menu ───
const menu = useWordMenu({
  layout: () => layout.value,
  pageCount,
  textOf,
  fragmentsOf,
  hfMode: () => stories.hfMode.value,
  selection,
  typing,
  fmt,
  editor,
  caret: () => caret.caret.value,
  copy: copyText,
  focusViewer,
  touchCaret: () => caret.touch(),
  emitPlace: (place) => emit("placeSelected", place),
  t,
});

function paragraphAt(page: number, x: number, y: number): number | null {
  const list = pages.lists.value.get(page);
  const loc = list ? hitTest(list, x, y) : null;
  return loc?.kind === "textSpan" ? loc.paragraph + 1 : null;
}

// ─── Pointer: selection and the context menu ───
const { onPagePointerDown, clickPage, onPageContextMenu } = useWordPointer({
  bodyRef,
  scale: () => scale.value,
  layout: () => layout.value,
  lists: () => pages.lists.value,
  selection,
  release: () => typing.release(),
  focusViewer,
  touchCaret: () => caret.touch(),
  menuItems: (page, x, y) => {
    const para = paragraphAt(page, x, y);
    return [...(editor.locked.value ? [] : [...table.menuItems(page, x, y), ...review.menuItems(page, x, y)]), ...extras.menuItems(para)];
  },
  editItems: () => [...menu.items(), ...(editor.locked.value ? [] : [...page.menuItems(), ...notes.menuItems(), ...comments.menuItems()])],
  groupMenu: port.groupMenu,
  openFind: viewing ? null : () => void openFind(),
  t,
  emitPlace: (place) => emit("placeSelected", place),
  emitMenu: (req) => emit("requestContextMenu", req),
});

// ─── Keyboard ───
/** A caret key on the page caret; the host hears of a new place. */
function navKey(e: KeyboardEvent): boolean {
  const before = selection.place.value;
  if (!caret.onKey(e)) return false;
  const after = selection.place.value;
  if (JSON.stringify(before) !== JSON.stringify(after)) emit("placeSelected", after);
  return true;
}
/** Caret keys that wait for a page which is not read; those pressed after them wait too. */
let waiting = 0;
function caretKey(e: KeyboardEvent): boolean {
  if (waiting ? !isCaretKey(e) : !navKey(e)) return false;
  if (!waiting && caret.missing() === null) return true;
  waiting++;
  void typing.nav(e).finally(() => waiting--);
  return true;
}
function onKeydown(e: KeyboardEvent) {
  const mod = e.metaKey || e.ctrlKey;
  const inInput = (e.target as HTMLElement | null)?.tagName === "INPUT";
  /** A viewer has no commands, and find is its host's. */
  const commands = !viewing && !inInput;
  if (commands && comments.handleKey(e)) {
    // ⌥⌘M: a comment on the selection.
  } else if (commands && notes.handleKey(e)) {
    // ⌥⌘F / ⌥⌘D: a footnote or endnote at the caret; before ⌘F (Ctrl+Alt+F reads "f").
  } else if (!viewing && ((mod && e.shiftKey && e.key.toLowerCase() === "h") || (e.ctrlKey && !e.metaKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "h"))) {
    // Find and Replace: ⌘⇧H / Ctrl+H, as in Word (⌥⌘F is a footnote).
    e.preventDefault();
    void openReplace();
  } else if (!viewing && mod && e.key.toLowerCase() === "f") {
    e.preventDefault();
    void openFind();
  } else if (mod && (e.key === "=" || e.key === "+")) {
    e.preventDefault();
    zoomStep(1);
  } else if (mod && (e.key === "-" || e.key === "_")) {
    e.preventDefault();
    zoomStep(-1);
  } else if (mod && e.key === "0") {
    e.preventDefault();
    setZoom("fit");
  } else if (mod && e.key.toLowerCase() === "c" && !inInput && selection.text.value) {
    e.preventDefault();
    void menu.copy();
  } else if (mod && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "a" && !inInput) {
    // Select all: the story the caret is in; the body without a caret.
    e.preventDefault();
    menu.selectAll();
  } else if (mod && e.key.toLowerCase() === "x" && !inInput && typingOn.value && selection.text.value) {
    // Cut: copied, then removed as Delete removes a selection.
    e.preventDefault();
    menu.cut();
  } else if (!inInput && image.handleKey(e)) {
    // Delete / Escape on a selected picture: prevented by the picture.
  } else if (e.key === "Escape" && !inInput && stories.onEscape()) {
    // Esc leaves the header and footer.
  } else if (e.key === "Escape" && !inInput) {
    if (selection.range.value) {
      selection.collapse();
      emit("placeSelected", null);
    }
  } else if (commands && fmt.handleKey(e)) {
    // ⌘B / ⌘I / ⌘U: prevented by the format bar.
  } else if (commands && list.handleKey(e)) {
    // Tab / Shift+Tab in a list: one level in or out; prevented by the list.
  } else if (commands && table.handleKey(e)) {
    // ⌘Enter: a page break at the caret.
  } else if (!inInput && typingOn.value && typing.onKey(e)) {
    e.preventDefault();
  } else if (!inInput && editor.editable.value && mod && ["z", "y"].includes(e.key.toLowerCase())) {
    e.preventDefault();
    void (e.shiftKey || e.key.toLowerCase() === "y" ? editor.redo() : editor.undo());
  } else if (!inInput && caretKey(e)) {
    e.preventDefault();
  }
}

/** A press on a page: a picture under it is selected, else the caret and selection move. */
function onPageDown(e: PointerEvent, page: number) {
  if (!tableSize.pointerDown(e, page) && !image.pointerDown(e, page)) onPagePointerDown(e, page);
}

// ─── First paint, scroll restore ───
watch(
  () => layout.value,
  async (l, old) => {
    if (!l) return;
    view.updateRange();
    pages.ensure(wanted.value);
    if (old) return;
    await nextTick();
    if (props.target) void applyTarget();
    else if (props.initialScrollTop) scrollToY(props.initialScrollTop);
  },
);

// Text of this file that could not be written earlier is offered again, unless the file has it.
port.closing.offerKept(() => !!layout.value && !layout.value.partial, () => [...paragraphTexts(layout.value!).values()].map((p) => p.text));

watch(
  () => port.file.key(),
  () => {
    selection.clear();
    stories.exit();
    editor.reset();
    typing.reset();
    find.close();
    clearTarget();
    scrollToY(0);
  },
);

// Dev only: the QA runner finds characters on the pages to click at them. Released
// on unmount, or the closed view's DOM, canvases and editor stay alive.
let releaseDevHook = () => {};
onMounted(() => {
  if (port.debug) releaseDevHook = port.debug({ el: rootRef.value, layout, lists: pages.lists, textOf, fragmentsOf, stories, scale, selection, caret, editor, typing, image, comments, scrollTop, tops, bodyH });
});
onBeforeUnmount(() => releaseDevHook());
// Behind the hook of `useWordTyping`, which begins the last writes.
onBeforeUnmount(() => void Promise.resolve(typing.leaving()).then(() => carets.stop()));

// ─── What a host with bars of its own works with ───
const pageLabels = computed(() => layout.value?.pages.map((p) => p.label) ?? []);
const handle = officeView({
  kind: "word",
  zoom: {
    get percent() { return zoomPercent.value; },
    get fitted() { return zoom.value === "fit"; },
    set: (percent) => setZoom(percent),
    step: (direction) => zoomStep(direction),
    fit: () => setZoom("fit"),
  },
  parts: {
    get count() { return pageCount(); },
    get current() { return pageCount() ? currentPage.value : -1; },
    get names() { return pageLabels.value; },
    go: (index) => void (pageCount() && goPage(Math.min(pageCount() - 1, Math.max(0, index)))),
  },
  find: {
    get query() { return find.open.value ? find.query.value : ""; },
    get count() { return find.hits.value.length; },
    more: false,
    get current() { return find.hits.value.length ? find.index.value : -1; },
    get options() { return { matchCase: find.matchCase.value, wholeWord: find.wholeWord.value }; },
    search(query, options = {}) {
      find.matchCase.value = options.matchCase ?? find.matchCase.value;
      find.wholeWord.value = options.wholeWord ?? find.wholeWord.value;
      find.query.value = query;
      find.open.value = true;
    },
    next: find.next,
    previous: find.prev,
    clear: () => (find.close(), void (find.query.value = "")),
  },
});
/** The one thing a viewer has to say: a copy that the clipboard did not take. */
const copyFailed = computed(() => viewing && editor.notice.value?.text === "office_kept_copy_failed");

defineExpose({ view: handle, editor, typing, image, review, comments, fmt, zoom, scale, zoomPercent, setZoom, zoomStep, anchorAt, currentPage, visibleRange, wanted, find, selection, caret, openFind, applyTarget, clearTarget, goPage, scrollToY, sidebarOpen, layout, lists: pages.lists });
</script>

<template>
  <div ref="rootRef" class="word-pages-viewer ao:flex ao:flex-col ao:h-full" tabindex="0" data-testid="word-pages-viewer" @keydown="onKeydown"
    @focusin="caret.focused.value = true" @focusout="caret.focused.value = rootRef?.contains($event.relatedTarget as Node | null) ?? false">
    <WordViewerBars
      v-if="!viewing"
      ref="bars"
      :layout="layout"
      :current-page="currentPage"
      :sidebar-open="sidebarOpen"
      :zoom="zoom"
      :zoom-percent="zoomPercent"
      :markup="markup"
      :editor="editor"
      :review="review"
      :comments="comments"
      :fmt="fmt"
      :table="table"
      :page="page"
      :image="image"
      :notes="notes"
      :typing="typing"
      :typing-on="typingOn"
      :find="find"
      :replace="replace"
      :pdf-export="pdfExport"
      :exporting-pdf="exportingPdf"
      @export-pdf="emit('exportPdf', { markup })"
      @toggle-sidebar="sidebarOpen = !sidebarOpen"
      @open-find="openFind"
      @close-find="closeFind"
      @zoom-step="zoomStep"
      @fit="setZoom('fit')"
      @format-done="focusViewer"
    />
    <div v-if="legacy && !viewing" class="ao:flex ao:items-center ao:gap-2 ao:px-3 ao:py-1 ao:text-xs ao:border-b ao:border-border ao:bg-muted ao:shrink-0" data-testid="word-legacy-banner">
      <span class="ao:text-muted-foreground ao:whitespace-nowrap">{{ t("word_legacy_banner") }}</span>
      <HelpTip :text="t('word_legacy_tip')" testid="word-legacy-help" side="bottom" />
      <button v-if="saveCopy && editor.docRefused.value" type="button" class="ao:underline ao:text-foreground ao:whitespace-nowrap" data-testid="word-doc-save-copy" @click="emit('upgradeLegacy')">{{ t("word_doc_save_copy") }}</button>
    </div>

    <PicturePicker v-if="PicturePicker && image.picking.value" :title="t('wimg_pick_title')" @pick="image.pick" @close="image.picking.value = false" />

    <ViewerNotice v-if="copyFailed" :text="t('office_kept_copy_failed')" />
    <div class="ao:flex ao:grow ao:min-h-0">
      <WordPagesSidebar
        v-if="sidebarShown && layout"
        v-model:tab="sidebarTab"
        :layout="layout"
        :lists="pages.lists.value"
        :current="currentPage"
        :dpr="dpr"
        @go-page="goPage"
        @go-heading="goHeading"
        @visible="thumbsWanted = $event"
      />
      <div ref="bodyRef" class="wpv-body ao:grow" data-testid="word-pages-body" @scroll="onScroll">
        <div v-if="pages.loading.value && !layout" class="wpv-loading">
          <div class="ao:inline-block ao:size-4 ao:rounded-full ao:border-2 ao:border-current ao:border-r-transparent ao:animate-spin ao:text-primary ao:mb-2" role="status" />
          <p class="ao:text-xs ao:mb-0">{{ t("docx_formatting") }}</p>
        </div>
        <div v-if="layout" class="wpv-spacer" :style="{ height: `${tops[layout.pageCount]}px`, width: `${contentW}px` }">
          <div
            v-for="p in wanted"
            :key="p"
            class="wpv-page"
            :data-page="p"
            :style="{ top: `${tops[p]}px`, left: `${pageLeft(p)}px` }"
            @pointerdown="onPageDown($event, p)"
            @pointermove="tableSize.hover($event, p)"
            @dblclick="stories.onDblClick($event, p)"
            @contextmenu="onPageContextMenu($event, p)"
          >
            <WordPageCanvas
              :page="p"
              :list="pages.lists.value.get(p) ?? null"
              :width-pt="layout.pages[p].width"
              :height-pt="layout.pages[p].height"
              :scale="scale"
              :dpr="dpr"
              :part="parts.get(p)"
              :marks="marksOf(p)"
              :caret="caretOn(p)"
              :caret-key="caret.blink.value"
              :patch="typing.patchFor(p)"
              :outlined="!!refPlace?.wholePage && refPlace.page === p"
              :place-class="port.placeClass"
            />
            <div
              v-if="tableSize.guide.value?.page === p"
              class="wpv-col-guide"
              data-testid="word-col-guide"
              :style="{ left: `${tableSize.guide.value.x * scale}px`, top: `${tableSize.guide.value.y0 * scale}px`, height: `${(tableSize.guide.value.y1 - tableSize.guide.value.y0) * scale}px` }"
            />
            <div v-if="stories.dimStyle(p)" class="wpv-dim" data-testid="word-hf-dim" :style="stories.dimStyle(p)!" />
            <WordImageLayer
              v-if="image.selectedOn(p)"
              :rect="image.selectedOn(p)!.rect"
              :preview="image.preview.value?.page === p ? image.preview.value.rect : null"
              :scale="scale"
              :editable="editor.canEdit.value"
              @handle="(ev, corner) => image.startResize(ev, corner)"
            />
          </div>
          <textarea
            v-if="typingOn"
            ref="inputRef"
            class="wpv-input"
            data-testid="word-type-input"
            :aria-label="t('word_edit_label')"
            :style="{ left: `${inputBox.left}px`, top: `${inputBox.top}px`, height: `${inputBox.height}px` }"
            autocomplete="off"
            autocapitalize="off"
            spellcheck="false"
            @beforeinput="input.beforeInput"
            @paste="input.paste"
            @compositionstart="typing.compositionStart()"
            @compositionupdate="typing.compositionUpdate(($event as CompositionEvent).data ?? '')"
            @compositionend="input.compositionEnd"
            @focusout="input.focusOut"
          />
        </div>
      </div>
      <WordCommentMargin
        v-if="comments.visible.value && layout"
        :threads="comments.threads.value"
        :replies="comments.replies.value"
        :tops="comments.cardTops.value"
        :active="comments.active.value"
        :draft="!!comments.draft.value"
        :place="comments.place.value"
        :can-write="comments.canWrite.value"
        :scroll-top="scrollTop"
        :height="tops[layout.pageCount] ?? 0"
        @select="comments.select"
        @add="comments.submitAdd"
        @cancel="comments.cancelAdd"
        @reply="comments.reply"
        @resolve="comments.resolve"
        @menu="(th, x, y) => comments.openMenu(th, x, y)"
        @measured="comments.measured"
      />
      <PlaceHistory v-if="placeHistory.view.value" v-bind="placeHistory.view.value" @close="placeHistory.close(); focusViewer()" @undo="placeHistory.undo" />
      <WordReviewPane
        v-if="review.paneOpen.value && layout"
        :items="review.items.value"
        :current="review.current.value"
        :selected="review.selected.value"
        :targets="review.targets.value"
        :can-review="review.canReview.value"
        @select="review.select"
        @prev="review.prev"
        @next="review.next"
        @accept="review.accept"
        @reject="review.reject"
        @close="review.paneOpen.value = false"
      />
    </div>
  </div>
</template>

<style scoped src="./WordEditor.css"></style>
