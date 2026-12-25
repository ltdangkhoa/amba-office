/** Whether an edit chosen now is dropped because the file is being written, by this session or another writer. */
export interface BusyOptions {
  editable: () => boolean;
  readOnly: () => boolean;
  editing: () => boolean;
  saving: () => boolean;
}

/**
 * True: the user is told (`canvas_edit_busy_notice`), once per action. A grid that cannot be edited
 * at all, or an open cell editor, is no busy file.
 */
export const busyNow = (o: BusyOptions): boolean => o.readOnly() || (o.editable() && !o.editing() && o.saving());
