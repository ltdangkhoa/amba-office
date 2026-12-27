// What an app does with the packages in plain TypeScript, and wrong uses that must stay errors.
import { pivotFieldModel, type OfficeLocale } from "amba-office-render";
import { NoteLayer, pendingWith, SelectionStatsBar, type PivotFieldModel } from "amba-office-vue";
import { SheetEditor, useSheetPivotFields, useSheetShell, type SheetPivotFields, type SheetShellOptions } from "amba-office-vue/sheet";
import { SlideEditor } from "amba-office-vue/slides";
import { mountOffice, OfficeEditor, openFiles, type OfficeState } from "amba-office-vue/tauri";
import { WordEditor, type WordTarget } from "amba-office-vue/word";
import { h, useTemplateRef } from "vue";

type Same<A, B> = (<T>() => T extends A ? 1 : 2) extends <T>() => T extends B ? 1 : 2 ? true : false;
/** Compiles only when both types are the same; `any` is the same as nothing else. */
const same = <A, B>(_: Same<A, B>) => {};
type IsAny<T> = 0 extends 1 & T ? true : false;
type Shown<C extends abstract new (...args: never) => unknown> = InstanceType<C>;

// mountOffice
const office = mountOffice(document.body, {
  path: "/files/Budget.xlsx",
  startAt: { sheet: "Sheet1", row: 0, col: 0 },
  onState: (state, now) => {
    same<typeof state, OfficeState>(true);
    same<typeof now.tip, string | undefined>(true);
  },
  onError: (error) => same<typeof error.message, string>(true),
});
office.update({ readOnly: true });
same<ReturnType<typeof office.saveCopy>, Promise<string | null>>(true);
// @ts-expect-error a path is a text
mountOffice(document.body, { path: 1 });
// @ts-expect-error there is no such listener
office.update({ onClosed: () => {} });
// @ts-expect-error it needs an element
mountOffice("#app", {});
void openFiles().then((opened) => same<IsAny<typeof opened>, false>(true));

// The editors: props, events, what they expose, slots
h(OfficeEditor, { path: "/files/Letter.docx", onState: (state) => same<typeof state, OfficeState>(true) });
const file = useTemplateRef<Shown<typeof OfficeEditor>>("file");
same<ReturnType<NonNullable<typeof file.value>["canClose"]>, Promise<boolean>>(true);
// @ts-expect-error it exposes no such function
file.value?.close();

const word = useTemplateRef<Shown<typeof WordEditor>>("word");
same<NonNullable<typeof word.value>["currentPage"], number>(true);
h(WordEditor, { readOnly: true, onPlaceSelected: (place) => same<typeof place, WordTarget | null>(true) });
// @ts-expect-error it exposes no such value
word.value?.currentSlide;

const slides = useTemplateRef<Shown<typeof SlideEditor>>("slides");
same<NonNullable<typeof slides.value>["current"], number>(true);
h(SlideEditor, { initialSlideIndex: 2, onExportPdf: (options) => same<typeof options.notes, boolean>(true) });
// @ts-expect-error a number
const wrongSlide: Shown<typeof SlideEditor>["$props"] = { initialSlideIndex: "2" };

export function sheet(options: SheetShellOptions<{ name: string; colour: string }>) {
  const shell = useSheetShell(options);
  // The type of the app's own tabs comes through.
  same<NonNullable<typeof shell.currentSheet.value>["colour"], string>(true);
  // @ts-expect-error a tab has no such value
  shell.currentSheet.value?.size;
  return shell;
}
type SheetSlots = Shown<typeof SheetEditor>["$slots"];
// Vue lets any name through; one that the editor has is typed by it.
same<Same<SheetSlots["dock"], SheetSlots["docks"]>, false>(true);
same<Same<SheetSlots["other"], SheetSlots["docks"]>, true>(true);
// @ts-expect-error it needs a shell
const wrongSheet: Shown<typeof SheetEditor>["$props"] = {};

// What is generic keeps its parameters.
same<ReturnType<typeof pendingWith<{ bold: boolean }>>["change"], { bold: boolean }>(true);
// @ts-expect-error a change is an object
pendingWith(null, "p1", 0, 1);
same<IsAny<typeof NoteLayer>, false>(true);
same<IsAny<typeof SelectionStatsBar>, false>(true);

// The moves of the field panel, of either package
export const moves: PivotFieldModel = pivotFieldModel;
same<Parameters<SheetPivotFields["model"]["stateOf"]>, Parameters<typeof pivotFieldModel.stateOf>>(true);
export const fields = useSheetPivotFields;
export const locale: OfficeLocale | null = null;
export const wrong = [wrongSlide, wrongSheet];
