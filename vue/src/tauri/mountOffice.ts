/** `OfficeEditor` for a page that is not written in Vue. */
import { createApp, h, shallowReactive, shallowRef } from "vue";
import OfficeEditor from "./OfficeEditor.vue";
import type { OfficeEvents, OfficeProps } from "./officeProps";

/** The events of the editor as functions: `onState`, `onError` and `onAttention`. */
export type OfficeListeners = { [E in keyof OfficeEvents as `on${Capitalize<E>}`]?: (...told: OfficeEvents[E]) => void };

export interface MountedOffice {
  /** Changes the props and listeners that are named, and keeps the others. A `path` takes the place of a `file`. */
  update(changes: OfficeProps & OfficeListeners): void;
  /** Saves what is typed. False when something is left that would be lost; the editor then says what. */
  canClose(): Promise<boolean>;
  /** Asks where to, and saves a copy. The name of the copy; null when there is none. */
  saveCopy(): Promise<string | null>;
  /** Puts the keys into the file. */
  focus(): void;
  /** Takes the editor away and frees the file. Ask `canClose` first. */
  unmount(): void;
}

/** Shows an editor in `element`, which it fills. What was in the element goes. */
export function mountOffice(element: Element, props: OfficeProps & OfficeListeners): MountedOffice {
  const now: OfficeProps & OfficeListeners = shallowReactive({ ...props });
  const editor = shallowRef<Pick<MountedOffice, "canClose" | "saveCopy" | "focus"> | null>(null);
  const app = createApp({ render: () => h(OfficeEditor, { ...now, ref: editor }) });
  app.mount(element);
  return {
    update(changes) {
      if (changes.path !== undefined) now.file = undefined;
      Object.assign(now, changes);
    },
    canClose: async () => (await editor.value?.canClose()) ?? true,
    saveCopy: async () => (await editor.value?.saveCopy()) ?? null,
    focus: () => editor.value?.focus(),
    unmount: () => app.unmount(),
  };
}
