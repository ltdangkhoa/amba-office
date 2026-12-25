/** Specs only (not published): cleaning the file and the PDF dialog over a host in memory and the editor's own model. */
import { mount } from "@vue/test-utils";
import { defineComponent, h, ref } from "vue";
import { sheetText, useSheetEditor, useSheetPdfExport, useSheetTidy, SheetPdfDialog, SheetTidyDialog, SheetTidyProgress, type SheetEditTransport, type SheetTextKey, type SheetTextParams } from ".";

export const SETUP = {
  paperSize: 9,
  orientation: "portrait" as const,
  scale: 100,
  fitToPage: false,
  fitToWidth: 1,
  fitToHeight: 1,
  margins: { left: 0.7, right: 0.7, top: 0.75, bottom: 0.75, header: 0.3, footer: 0.3 },
  gridLines: false,
  headings: false,
};
const printed = (name: string, pages: number) => ({ name, pages, width: 595, height: 842, setup: SETUP, printArea: "A1:D40", titleRows: "" });
export const BLOATED = { fileVersion: "v0", bloated: true, sameFormatCells: 5000, ownFormatCells: 20, removableCells: 5020, unusedNamedStyles: 7 };

/** `over` replaces calls of the host; `undefined` takes one away. */
export function fileTools(over: Partial<Record<keyof SheetEditTransport, unknown>> = {}, name = "one.xlsx") {
  const sheet = ref<string | undefined>("Data");
  const file = ref(name);
  const has = ref(true);
  const version = ref("v0");
  const locked = ref(false);
  const busy = ref(false);
  const selection = ref({ firstRow: 0, lastRow: 1, firstCol: 0, lastCol: 3 });
  const sent: unknown[][] = [];
  const said: Array<[SheetTextKey, SheetTextParams | undefined]> = [];
  const exported: Array<[string, string[]]> = [];
  let n = 0;
  const log = (call: string, answer: (...a: never[]) => unknown) => async (...a: unknown[]) => (sent.push([call, ...a]), answer(...(a as never[])));
  const written = (more: object = {}) => ({ fileVersion: `own${++n}`, revisionId: `r${n}`, recalculated: 0, cells: [], ...more });
  const edit = {
    printLayout: log("printLayout", (sheets: { kind: string; names?: string[] }, o?: { fitToHeight?: number }) => {
      const names = sheets.kind === "all" ? ["Data", "Other"] : sheets.names!;
      const pages = o?.fitToHeight === 1 ? 1 : 4;
      return { total: names.length * pages, sheets: names.map((x) => printed(x, pages)) };
    }),
    printPage: log("printPage", () => new ArrayBuffer(8)),
    exportPdf: log("exportPdf", () => ({ path: "one.pdf", missingScripts: ["Thai"] })),
    savePageSetup: log("savePageSetup", () => written()),
    tidyInfo: log("tidyInfo", () => BLOATED),
    tidy: log("tidy", () => written({ removedCells: 5000, removedStyles: 7, bytesBefore: 2048, bytesAfter: 1024 })),
    revertOwnerEdit: log("revertOwnerEdit", () => written()),
    writeCells: log("writeCells", () => written()),
    ...over,
  } as unknown as SheetEditTransport;
  const info = { has: () => has.value, key: () => file.value, name: () => file.value, editableFormat: () => true, binaryExt: () => null };
  const notify = (key: SheetTextKey, params?: SheetTextParams) => void said.push([key, params]);

  function tools() {
    const editor = useSheetEditor({
      edit, file: info, sheetName: () => sheet.value, fileVersion: () => version.value, active: () => ({ row: 0, col: 0 }), cellAt: () => null,
      move: () => {}, reload: () => {}, focusGrid: () => {}, notify, tables: () => [], locked: () => locked.value, fileBusy: () => busy.value,
    });
    const base = { editor, edit, file: info, sheetName: () => sheet.value, notify };
    const pdf = useSheetPdfExport({ ...base, selection: () => selection.value, locale: () => "en", onExported: (p, missing) => exported.push([p, missing]) });
    const tidy = useSheetTidy(base);
    return { editor, pdf, tidy };
  }
  let made!: ReturnType<typeof tools>;
  const wrapper = mount(
    defineComponent({
      setup() {
        made = tools();
        const { pdf, tidy } = made;
        return () =>
          h("div", [
            pdf.open.value ? h(SheetPdfDialog, { pdf, sheetNames: ["Data", "Other"], text: sheetText }) : null,
            tidy.running.value ? h(SheetTidyProgress, { phase: tidy.phase.value, elapsed: tidy.elapsed.value, text: sheetText }) : null,
            tidy.confirming.value
              ? h(SheetTidyDialog, {
                  ...tidy.counts(),
                  hasOwn: (tidy.info.value?.ownFormatCells ?? 0) > 0,
                  includeOwn: tidy.includeOwn.value,
                  "onUpdate:includeOwn": (v: boolean) => (tidy.includeOwn.value = v),
                  text: sheetText,
                  onConfirm: () => void tidy.confirm(),
                  onCancel: tidy.cancel,
                })
              : null,
          ]);
      },
    }),
    { attachTo: document.body },
  );
  const calls = (call: string) => sent.filter((c) => c[0] === call).map((c) => c.slice(1));
  const $ = (id: string) => wrapper.find(`[data-testid='${id}']`);
  /** Someone else writes the file. */
  const outside = () => (version.value = `x${++n}`);
  return { ...made, wrapper, sheet, file, has, version, locked, busy, selection, sent, said, exported, calls, $, outside };
}
