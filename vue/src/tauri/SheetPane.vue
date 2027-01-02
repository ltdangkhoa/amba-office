<script setup lang="ts">
/**
 * One open file in the sheet editor. The pane stays mounted while it is not shown, so its
 * tiles, scroll, zoom and undo steps are kept.
 */
import { cellA1, numberCodeProblem, statText, type SheetTab, type StatKey, type StatsResult } from "amba-office-render";
import { AutoFilterLayer, CellReplaceBar, ContextMenu, NoteDialog, NoteLayer, NumberFormatDialog, PivotCreateDialog, PivotFieldPanel, ResizeGuide, SelectionStatsBar, SortDialog, StructureDialog } from "..";
import { ComputedValueChip, CondFormatDialog, DataValidationDialog, delayedFlag, NameManagerDialog, SheetDrawingLinkDialog, SheetEditor, SheetNumberCheckBar, SheetPdfDialog, SheetSpillOutline, SheetTidyDialog, SheetTidyProgress, SheetToolbar, SheetValidationList, useSheetComputedNote, useSheetFrozenView, useSheetShell, useSheetStats, useSheetTools, type SheetMenuRequest } from "../sheet";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { useCellTools } from "./cellTools";
import { commands } from "./commands";
import type { Office } from "./office";
import { isReadOnly } from "./openFile";
import { needsPassword } from "./password";
import PasswordPane from "./PasswordPane.vue";
import { sheetWords } from "./sheetWords";
import { shellPort, useTyping } from "./shellPort";
import { isTextFile, useTextFormat } from "./textFormat";
import TextFormatButton from "./TextFormatButton.vue";

const props = defineProps<{ office: Office; shown: boolean }>();
// A pane shows one file for its whole life.
const { office } = props;
const { file, locale, dark, errorText, t } = office;
const sheetT = sheetWords(office);
const readOnly = () => isReadOnly(file);

// ─── Sheets ───
/**
 * Every sheet, in the order of the file. A read-only tab bar knows nothing but names, so it gets
 * only those that can be shown.
 */
const sheets = ref<SheetTab[]>([]);
const read = ref(false);
const tabsError = ref<string | null>(null);
/** The file opens with its password only. */
const locked = ref(false);
/** Counts the requests for the list: only the newest answer is used. */
let asked = 0;

async function readTabs() {
  const mine = ++asked;
  try {
    const list = await commands.tabs(file.id, office.locale.value.language);
    if (mine !== asked) return;
    tabsError.value = null;
    locked.value = false;
    const usable = (s: SheetTab) => s.state === "visible" && !s.chart;
    const all = readOnly() ? list.sheets.filter(usable) : list.sheets;
    // Once read, the tabs of a file that can be edited keep their sheet themselves, by its name.
    if (read.value && !readOnly()) return void (sheets.value = all);
    const before = read.value ? shell.currentSheet.value?.name : (file.startAt?.sheet ?? list.sheets[list.activeTab]?.name);
    sheets.value = all;
    const at = all.findIndex((s) => s.name === before && s.state === "visible");
    shell.activeSheetIndex.value = Math.max(0, at >= 0 ? at : all.findIndex(usable));
    if (read.value) return;
    read.value = true;
    if (file.startAt) await startAt(file.startAt.row, file.startAt.col);
  } catch (e) {
    if (mine !== asked) return;
    locked.value = needsPassword(e);
    tabsError.value = errorText(e);
  }
}

/** Selects the cell once its sheet is there. */
async function startAt(row: number, col: number) {
  await nextTick();
  await shell.ready();
  shell.sel.select(row, col);
}

async function unlocked() {
  await readTabs();
  await nextTick();
  if (props.shown) focus();
}

// ─── Editor ───
const typing = useTyping(office);
/** Set by the tool below, which is made after the editor that asks. */
const cleaning = ref(false);
const menu = shallowRef<SheetMenuRequest | null>(null);
const host = shellPort({
  office,
  ready: () => sheets.value.length > 0,
  sheetName: (index) => shell.tabs.tabs.value[index]?.name,
  cleaning: () => cleaning.value,
  onMenu: (request) => (menu.value = request),
});
/** Asked while the shell is made, so before it has a sheet. */
const shownSheet = shallowRef<() => string | undefined>(() => undefined);
const frozenView = useSheetFrozenView(() => shownSheet.value());
const shell = useSheetShell<SheetTab>({
  host: { ...host, edit: typing.watchWrites(host.edit) },
  sheets: () => sheets.value,
  emptySheet: (name) => ({ name, state: "visible", tabColor: null, chart: false }),
  showFormulas: () => undefined,
  computedMarks: () => true,
  numberTextMarks: () => true,
  frozenView: () => frozenView.frozenView(),
});
shownSheet.value = () => shell.currentSheet.value?.name;
const cellTools = useCellTools(office, shell, frozenView);
typing.guard(shell, cellTools);
const { tools, validation, spill, cutBoxes, structure, condFormat, dataValidation, names, sort, filter, replace, numberCheck, bar, resize, drawings, cells, pivots, pdf, tidy } = cellTools;
watch(tidy.running, (on) => (cleaning.value = on), { flush: "sync" });
shell.attach(tools);
const note = useSheetComputedNote(shell);
const textFormat = useTextFormat(office, shell);
const { grid, sel, editor } = shell;
/** The sheets that print: those with cells that are shown. */
const pdfSheets = computed(() => shell.tabs.tabs.value.filter((s) => s.state === "visible" && !s.chart).map((s) => s.name));
const toolbar = useSheetTools({
  shell, condFormat, dataValidation, names, sort, filter, numberCheck, pdf, tidy,
  menuItems: tools.menuItems, format: bar.format, chart: drawings.chart, refreshPivots: pivots.refreshAll,
  testids: { find: "studio-find", checkNumbers: "studio-check-numbers", exportPdf: "studio-export-pdf", tidy: "studio-tidy", refreshPivots: "studio-refresh-pivots" },
});
const { customCode, previewCode, applyCustom, closeCustom } = bar.format;

watch([() => file.outside, readOnly], readTabs, { immediate: true });
watch(dark, () => grid.schedule());
// The prompt of a blocked edit has the banner button's text, which says nothing for a type that is never edited.
watch(shell.notice, (text) => {
  if (file.readOnly === "format" && text === t("save_copy")) shell.showNotice(t("read_only_format_tip"), "warn", 4000);
});

const noCells = () => !sheets.value.length || !!shell.tabs.tabs.value[shell.activeSheetIndex.value]?.chart;
const empty = computed(() => tabsError.value ?? (read.value && noCells() ? t("chart_sheet") : null));
/**
 * No file is open here: it waits for its password, or could not be read. The editor is neither seen
 * nor reached then. It keeps its place, because a grid without a size would lose its scroll. A file
 * that was open and cannot be read any more stays in view.
 */
const shut = computed(() => locked.value || (!read.value && tabsError.value !== null));

// ─── What the window shows about this file ───
const saving = delayedFlag();
watch(() => editor.checking.value || editor.saving.value || editor.commits.value > 0 || shell.paste.pasting.value, (on) => (on ? saving.begin() : saving.end()));
watch(saving.shown, (on) => (file.saving = on));
watch(typing.unsaved, (on) => (file.unsaved = on));
watch(tabsError, (why) => office.unreadable(why, locked.value));

onBeforeUnmount(office.onFinish(typing.finish, typing.waits, () => !!editor.editing.value));
let hideGrid = () => {};
onMounted(() => (hideGrid = office.debug?.grid?.(shell, cellTools.drawing) ?? hideGrid));
onBeforeUnmount(() => hideGrid());

function focus() {
  // The prompt has it, or nothing is open.
  if (shut.value) return;
  if (editor.editing.value) shell.editorView.input.value?.focus({ preventScroll: true });
  else shell.focusGrid();
}
defineExpose({ focus, get view() { return shut.value ? null : shell.view; } });
onMounted(() => props.shown && focus());
watch(
  () => props.shown,
  async (shown) => {
    if (!shown) bar.letGo();
    // Leaving the file saves the open cell, as leaving the cell does.
    if (!shown) return editor.editing.value?.kept ? undefined : editor.commit(null);
    await nextTick();
    focus();
  },
);

// ─── Status bar ───
/** The Rust side reads no figures from a text file: those come from the cells the grid has, and again as it gets more. */
const exact = !host.file.sheetless();
/** The signs of the person, not those of the language. */
const statOf = (s: StatsResult, k: StatKey) => statText(s, k, locale.value);
const { stats, visible, shown: shownStats, toggle, copied } = useSheetStats({
  edit: host.edit,
  file: host.file,
  geometry: grid.geometry,
  ranges: () => sel.usedRanges.value,
  cell: { loaded: grid.isLoaded, at: grid.cellAt },
  sheetName: () => shell.currentSheet.value?.name,
  locale: () => locale.value,
  fileVersion: () => (exact ? grid.layout.value?.fileVersion : grid.dataVersion.value),
  exact: () => exact,
  storageKey: `${office.settings}_stats`,
});
</script>

<template>
  <section class="office-pane" @keydown.capture="typing.onPaste" @paste.capture="typing.onPaste">
    <PasswordPane v-if="locked" :office="office" :shown="shown" @unlocked="unlocked" />
    <p v-else-if="shut" class="pane-state" role="alert">{{ tabsError }}</p>
    <SheetEditor class="office-pane-editor" :shell="shell" :has-chips="!!note" :inert="shut" :style="shut ? { visibility: 'hidden' } : undefined">
      <template #bar>
        <SheetToolbar :tools="toolbar" />
      </template>
      <template #chips><ComputedValueChip v-if="note" :note="note" /></template>
      <template #dialogs-first>
        <NumberFormatDialog
          v-if="customCode !== null"
          :initial="customCode"
          :preview="previewCode"
          :code-problem="numberCodeProblem"
          @apply="(code: string) => (void applyCustom(code), shell.focusGrid())"
          @cancel="(closeCustom(), shell.focusGrid())"
        />
      </template>
      <template #find-extra>
        <CellReplaceBar v-if="replace.open.value" :replace="replace" :find="shell.find" @done="shell.focusGrid()" />
      </template>
      <template #dialogs>
        <SheetNumberCheckBar v-if="numberCheck.open.value" :check="numberCheck" :editable="editor.editable.value" :text="sheetT" @done="shell.focusGrid()" />
        <p v-if="empty && !shut" class="pane-state" role="alert">{{ empty }}</p>
        <StructureDialog v-if="structure.dialog.value" :structure="structure" @done="shell.focusGrid()" />
        <CondFormatDialog v-if="condFormat.dialog.view.value" :cond="condFormat.dialog" :disabled="!condFormat.canEdit()" @done="shell.focusGrid()" />
        <DataValidationDialog v-if="dataValidation.dialog.open.value" :validation="dataValidation.dialog" :disabled="!dataValidation.canEdit()" @done="shell.focusGrid()" />
        <NameManagerDialog v-if="names.dialog.open.value" :names="names.dialog" :disabled="!names.canEdit()" @done="shell.focusGrid()" />
        <SortDialog v-if="sort.dialog.value" :sort="sort" @done="shell.focusGrid()" />
        <NoteDialog
          v-if="cells.dialog.value"
          :dialog="cells.dialog.value"
          :cell="cellA1(cells.dialog.value.row, cells.dialog.value.col)"
          @typing="cells.typing"
          @save-comment="(text: string) => void cells.saveComment(text)"
          @delete-comment="void cells.deleteComment()"
          @reply="(text: string) => void cells.sendReply(text)"
          @resolve="(done: boolean) => void cells.setResolved(done)"
          @save-link="(address: string) => void cells.saveLink(address)"
          @remove-link="void cells.removeLink()"
          @cancel="(cells.close(), shell.focusGrid())"
        />
        <PivotCreateDialog v-if="pivots.create.dialog.value" :create="pivots.create" @done="shell.focusGrid()" />
        <SheetTidyProgress v-if="tidy.running.value" :phase="tidy.phase.value" :elapsed="tidy.elapsed.value" :text="sheetT" />
        <SheetTidyDialog
          v-if="tidy.confirming.value"
          v-model:include-own="tidy.includeOwn.value"
          v-bind="tidy.counts()"
          :has-own="(tidy.info.value?.ownFormatCells ?? 0) > 0"
          :text="sheetT"
          @confirm="(void tidy.confirm(), shell.focusGrid())"
          @cancel="(tidy.cancel(), shell.focusGrid())"
        />
        <SheetPdfDialog v-if="pdf.open.value" :pdf="pdf" :sheet-names="pdfSheets" :text="sheetT" @close="shell.focusGrid()" />
        <SheetDrawingLinkDialog v-if="drawings.link.dialog.value" :link="drawings.link" :text="sheetT" @done="shell.focusGrid()" />
      </template>
      <template #notice-action>
        <button v-if="typing.refusedShown.value" type="button" class="office-button" data-testid="canvas-xls-save-copy" @click="shell.saveCopy">{{ sheetT("canvas_xls_save_copy") }}</button>
      </template>
      <template #overlay-middle><SheetSpillOutline :spill="spill" /></template>
      <template #overlay-front>
        <SheetValidationList :shell="shell" :validation="validation" />
        <AutoFilterLayer :filter="filter" :view-width="grid.view.value.width" :view-height="grid.view.value.height" @done="shell.focusGrid()" />
        <span
          v-for="mark in numberCheck.marks.value"
          :key="mark.key"
          class="office-number-mark"
          :title="mark.title"
          :style="{ left: `${mark.left}px`, top: `${mark.top}px` }"
          data-testid="canvas-numcheck-mark"
          :data-cell="mark.key"
        ></span>
        <NoteLayer :cut="cutBoxes" :corners="cells.corners.value" :popover="filter.popover.value ? null : cells.popover.value" :view-width="grid.view.value.width" />
        <ResizeGuide :guide="resize.guide.value" />
      </template>
      <template #dock><PivotFieldPanel v-if="pivots.fields.state.value" :fields="pivots.fields" @done="shell.focusGrid()" /></template>
      <template #footer-end>
        <SelectionStatsBar v-if="visible && stats" :stats="stats" :shown="shownStats" :stat-text="statOf" @toggle="toggle" @copied="(value: string) => (copied(value), shell.showNotice(t('stats_copied', { value })))" />
      </template>
      <template v-if="isTextFile(office.file)" #footer-file>
        <TextFormatButton :text="textFormat" :tip="t('text_format_tip')" :cut-tip="t('text_cut_tip')" @menu="(at) => (menu = at as SheetMenuRequest)" />
      </template>
    </SheetEditor>
    <ContextMenu v-if="menu?.items" :at="menu" :items="menu.items" :label="t('menu')" @close="menu = null" />
  </section>
</template>
