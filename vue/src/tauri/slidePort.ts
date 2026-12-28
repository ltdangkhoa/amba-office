/** What the slide editor asks about one open deck. */
import { slideText, type DocumentClosing, type SlideEditResult, type SlideHost, type SlideNewTextResult, type SlidePort, type SlideReads, type SlideTextKey, type SlideTextResult, type SlideWrites } from "../slides";
import { computed, ref } from "vue";
import { commands } from "./commands";
import { deckCommands as deck, type DeckEdit } from "./deckCommands";
import { dialog, zoomCluster } from "./documentParts";
import { elsewhereText } from "./elsewhere";
import type { Office } from "./office";
import { usePictures, type PickPicture } from "./pictures";
import { isPptRefusal } from "../slides/useSlideEdits";
import { localSetting } from "./settings";
import { isOfficeError } from "./words";

/** The editor shows the message of a failed write as it is, so it gets one in the person's language. What a `.ppt` cannot hold it knows by the code in it. */
const worded =
  <A extends unknown[], T>(write: (...args: A) => Promise<T>, documentErrorText: Office["documentErrorText"]) =>
  (...args: A): Promise<T> =>
    write(...args).catch((e: unknown) => {
      throw isOfficeError(e) && (e.kind === "invalid" || e.kind === "failed") && !isPptRefusal(e.message) ? { ...e, message: documentErrorText(e) } : e;
    });

function reads(id: string): SlideReads {
  return {
    layout: (locale) => deck.layout(id, locale),
    firstSlides: (count, locale) => deck.firstSlides(id, count, locale),
    slide: (slide, version, locale) => deck.slide(id, slide, version, locale),
    layouts: () => deck.layouts(id),
    chartData: (slide, shapeId) => deck.chart(id, slide, shapeId),
    tableGrid: (slide, shapeId) => deck.table(id, slide, shapeId),
    textFormat: (slide, shapeId, para, from, to, cell = null) => deck.format(id, { slide, shapeId, cell, para }, from, to),
  };
}

function writes({ file: { id }, documentErrorText }: Office, bytesOf: (picture: string) => Uint8Array): SlideWrites {
  const edit = <T extends object>(base: string, change: DeckEdit) => deck.edit<T>(id, change, base);
  const all: SlideWrites = {
    editSlides: (ops, base) => edit<Pick<SlideEditResult, "slideCount" | "selected">>(base, { kind: "slides", ops }),
    revert: async (revision, base) => {
      const { fileVersion, revisionId } = await commands.undo(id, revision, base);
      return { fileVersion, revisionId: revisionId ?? "" };
    },
    editText: (slide, shapeId, para, text, base, at) => {
      const place = { slide, shapeId, cell: at?.cell ?? null, para };
      return edit<Omit<SlideTextResult, "fileVersion" | "revisionId">>(base, at?.join ? { kind: "join", at: place } : { kind: "text", at: place, text });
    },
    createText: (slide, spec, text, base) => edit<Omit<SlideNewTextResult, "fileVersion" | "revisionId">>(base, { kind: "newText", slide, spec, text }),
    formatText: (slide, shapeId, para, from, to, change, base, cell = null) => edit(base, { kind: "format", at: { slide, shapeId, cell, para }, from, to, change }),
    shiftLevels: (slide, targets, delta, base) => edit(base, { kind: "levels", slide, targets, delta }),
    setNotes: (slide, text, base) => edit(base, { kind: "notes", slide, text }),
    changeLayout: (slide, layout, base) => edit(base, { kind: "layout", slide, layout }),
    transformShape: (slide, shapeId, frame, base) => edit(base, { kind: "transform", shape: { slide, shapeId }, frame }),
    reorderShape: (slide, shapeId, to, base) => edit(base, { kind: "reorder", shape: { slide, shapeId }, to }),
    duplicateShape: (slide, shapeId, base) => edit(base, { kind: "duplicate", shape: { slide, shapeId } }),
    pasteShapes: (slide, fromSlide, shapeIds, cut, offset, base) => edit(base, { kind: "paste", slide, fromSlide, shapeIds, cut, offset }),
    deleteShape: (slide, shapeId, base) => edit(base, { kind: "delete", shape: { slide, shapeId } }),
    insertPicture: async (slide, picture, base) => deck.insertPicture(id, slide, null, bytesOf(picture), base),
    replaceImage: async (slide, shapeId, picture, base) => deck.insertPicture(id, slide, shapeId, bytesOf(picture), base),
    insertTable: (slide, rows, cols, base) => edit(base, { kind: "insertTable", slide, rows, cols }),
    editTable: (slide, shapeId, action, row, col, base) => edit(base, { kind: "editTable", shape: { slide, shapeId }, action, row, col }),
    insertChart: (slide, chart, data, base) => edit(base, { kind: "insertChart", slide, chart, data }),
    setChartData: (slide, shapeId, data, base) => edit(base, { kind: "chartData", shape: { slide, shapeId }, data }),
  };
  return Object.fromEntries(Object.entries(all).map(([name, write]) => [name, worded(write, documentErrorText)])) as unknown as SlideWrites;
}

/** The choices the editor remembers for every deck. */
const settingsOf = (settings: string): SlidePort["setting"] => ({
  load: (name) => localSetting.load(`${settings}_slides_${name}`),
  save: (name, value) => localSetting.save(`${settings}_slides_${name}`, value),
});

/** `pick`: null when the app cannot ask for a picture; the editor then offers none. */
export function slidePort(office: Office, o: { closing: DocumentClosing; watchWrites: <T extends object>(writes: T) => T; pick: PickPicture | null; errorText?: (e: unknown) => string }): SlidePort<SlideTextKey> {
  const { file, locale, debug, documentErrorText, sayError } = office;
  const pictures = o.pick && usePictures(o.pick, sayError);
  const none = (): never => {
    throw new Error("No picture can be picked");
  };
  const host: SlideHost = { ...reads(file.id), ...o.watchWrites(writes(office, pictures?.bytesOf ?? none)) };
  return {
    file: { key: () => file.id, has: () => true, name: () => file.name, version: () => file.outside },
    host: () => host,
    errorText: o.errorText ?? documentErrorText,
    isStale: (e) => isOfficeError(e) && e.kind === "conflict",
    refusalText: () => null,
    t: (key, params) => elsewhereText(office, key) ?? slideText(key, params, office.texts.value.slides),
    locale: () => locale.value,
    // One person, one app: nobody else writes through it.
    useBusy: () => ({ busy: computed(() => !!debug?.held?.(file.id)) }),
    closing: o.closing,
    setting: settingsOf(office.settings),
    // Nothing here sends the editor to a place, so there is none to clear.
    useHighlightDismiss: () => {},
    dialog,
    PicturePicker: pictures?.PicturePicker ?? null,
    ZoomCluster: zoomCluster(office),
    barEnd: null,
    toolbar: () => office.toolbar("slides"),
    viewer: office.viewer,
    drop: null,
    extras: () => ({ marks: ref([]), flashedSlides: ref([]), menuItems: () => [], history: { view: ref(null), close: () => {}, undo: () => {} } }),
    debug: debug?.slides,
  };
}
