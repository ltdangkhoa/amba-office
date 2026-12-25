/**
 * Pictures a person picks for a document. The editor hands on a path; the studio's page has none,
 * only bytes, so what it gets instead is a name for the bytes kept here.
 */
import { defineComponent, onMounted } from "vue";

/** Asks the person for a picture and reads it; null when they cancelled. */
export type PickPicture = () => Promise<Uint8Array | null>;

export function usePictures(pick: PickPicture, failed: (e: unknown) => void) {
  const kept = new Map<string, Uint8Array>();
  let count = 0;

  /** The editor's picker: it draws nothing, the system's dialog is the view. */
  const PicturePicker = defineComponent({
    props: { title: String },
    emits: ["pick", "close"],
    setup(_, { emit }) {
      onMounted(async () => {
        const bytes = await pick().catch((e: unknown) => (failed(e), null));
        if (!bytes) return emit("close");
        const name = `picked:${++count}`;
        kept.set(name, bytes);
        emit("pick", name);
      });
      return () => null;
    },
  });

  function bytesOf(name: string): Uint8Array {
    const bytes = kept.get(name);
    if (!bytes) throw new Error(`No picture was picked as ${name}`);
    return bytes;
  }

  return { PicturePicker, bytesOf };
}
