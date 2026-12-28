/** A damaged `.xls`, `.doc` or `.ppt` is read all the same, and a save writes it anew: the person is told once. */
import { commands } from "./commands";
import type { Office } from "./office";

export async function sayRepaired({ file, say }: Pick<Office, "file" | "say">): Promise<void> {
  if (await commands.repaired(file.id).catch(() => false)) say("file_repaired", { name: file.name }, false, "file_repaired_tip");
}
