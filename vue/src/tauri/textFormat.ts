/**
 * How a delimited file (`.csv`, `.tsv`) is read: its encoding and its delimiter, as found or as the person chose.
 * A choice only changes what is shown, until the file is closed. Saving in another encoding is a change of the
 * file, with its undo step.
 */
import type { SheetTab } from "amba-office-render";
import type { SheetMenuItem, SheetShell } from "../sheet";
import { computed, shallowRef, watch } from "vue";
import { commands, type TextFormat } from "./commands";
import type { Office } from "./office";
import { isReadOnly, type OfficeFile } from "./openFile";

export const isTextFile = ({ format }: Pick<OfficeFile, "format">): boolean => format === "csv" || format === "tsv";

/** The encodings by the names the plugin gives them, with who uses them in their own words. */
const ENCODINGS: Record<string, string> = {
  "utf-8": "UTF-8",
  "utf-16le": "UTF-16 LE",
  "utf-16be": "UTF-16 BE",
  "windows-1258": "Windows-1258 (Tiếng Việt)",
  "windows-1252": "Windows-1252 (English, Français, Deutsch…)",
  shift_jis: "Shift_JIS (日本語)",
  "euc-kr": "EUC-KR (한국어)",
  gb18030: "GB18030 (中文)",
};
const shortName = (encoding: string) => (ENCODINGS[encoding] ?? encoding).replace(/ \(.*/, "");
const DELIMITERS = [
  [",", "text_comma"],
  [";", "text_semicolon"],
  ["\t", "text_tab"],
  ["|", "text_bar"],
] as const;

export function useTextFormat(office: Office, shell: SheetShell<SheetTab>) {
  const { file, t } = office;
  const { editor, grid } = shell;
  const format = shallowRef<TextFormat | null>(null);
  let asked = 0;

  async function read() {
    const mine = ++asked;
    const now = await commands.textFormat(file.id).catch(() => null);
    if (mine === asked && now) format.value = now;
  }
  if (isTextFile(file)) watch(() => grid.layout.value?.fileVersion, (version) => version && read(), { immediate: true });

  const busy = () => !!editor.editing.value || editor.saving.value || editor.commits.value > 0 || shell.paste.pasting.value;

  let readings = 0;
  async function readAs(change: { encoding?: string | null; delimiter?: string | null }) {
    const was = format.value;
    if (!was) return;
    // A text that was not saved waits for its cell, which another reading may have elsewhere.
    if (busy() || editor.kept.value.length) return office.say("text_busy", undefined, true);
    const encoding = change.encoding !== undefined ? change.encoding : was.encodingChosen ? was.encoding : null;
    const delimiter = change.delimiter !== undefined ? change.delimiter : was.delimiterChosen ? was.delimiter : null;
    try {
      format.value = await commands.readTextAs(file.id, encoding, delimiter);
      // The grid reads the file again. The steps to undo go: they name cells of the old reading.
      file.outside = `read-${++readings}`;
    } catch (e) {
      office.sayError(e);
    }
  }

  async function saveIn(encoding: string) {
    // A text that waits because the old encoding lacks a letter can be saved after this.
    if (busy()) return office.say("text_busy", undefined, true);
    const sheet = shell.currentSheet.value?.name ?? "";
    const write = () => editor.send((base) => shell.host.edit.convertText!(encoding, base));
    const done = await write();
    if (!done) return;
    office.say("text_saved_in", { encoding: shortName(encoding) });
    let revision = done.revisionId;
    // The file was so already.
    if (revision === null) return;
    editor.record({
      sheet,
      cells: [],
      wide: true,
      replay: async (side) => {
        if (side === "before") return !!(await editor.send((base) => shell.host.edit.revertOwnerEdit(revision!, base)));
        const again = await write();
        if (again) revision = again.revisionId;
        return !!again;
      },
    });
  }

  const none = () => {};
  function menu(): SheetMenuItem[] {
    const f = format.value;
    if (!f) return [];
    const names = Object.keys(ENCODINGS);
    const known = DELIMITERS.some(([d]) => d === f.delimiter);
    const auto = (chosen: boolean, run: () => void): SheetMenuItem => ({ id: "text-auto", label: t("text_auto"), checked: !chosen, run });
    const items: SheetMenuItem[] = [
      {
        id: "text-encoding",
        label: `${t("text_encoding")}: ${shortName(f.encoding)}`,
        icon: "mdi:format-title",
        children: [
          auto(f.encodingChosen, () => void readAs({ encoding: null })),
          ...names.map((name, i) => ({ id: `text-read-${name}`, label: ENCODINGS[name], checked: f.encoding === name, separatorBefore: !i, run: () => void readAs({ encoding: name }) })),
        ],
        run: none,
      },
      {
        id: "text-delimiter",
        label: `${t("text_delimiter")}: ${delimiterName(f.delimiter)}`,
        icon: "mdi:table-column",
        children: [
          auto(f.delimiterChosen, () => void readAs({ delimiter: null })),
          ...DELIMITERS.map(([d, key], i) => ({ id: `text-split-${key.slice(5)}`, label: t(key), checked: f.delimiter === d, separatorBefore: !i, run: () => void readAs({ delimiter: d }) })),
          ...(known ? [] : [{ id: "text-split-other", label: f.delimiter, checked: true, run: none }]),
        ],
        run: none,
      },
    ];
    if (!isReadOnly(file)) {
      items.push({
        id: "text-save-in",
        label: t("text_save_in"),
        icon: "mdi:content-save-edit-outline",
        separatorBefore: true,
        children: names.map((name) => ({ id: `text-save-${name}`, label: ENCODINGS[name], checked: f.encoding === name, disabled: f.encoding === name && (f.bom || !name.startsWith("utf")), run: () => void saveIn(name) })),
        run: none,
      });
    }
    if (!file.viewOnly)
      items.push(
        { id: "text-copy-xlsx", label: t("text_copy_xlsx"), icon: "mdi:table-arrow-right", separatorBefore: isReadOnly(file), run: () => shell.saveCopy() },
        { id: "text-copy-ods", label: t("text_copy_ods"), icon: "mdi:table-arrow-right", run: () => void office.copyAsOds() },
      );
    return items;
  }

  const delimiterName = (d: string) => {
    const known = DELIMITERS.find(([x]) => x === d);
    return known ? t(known[1]) : d;
  };
  /** What the button shows, such as "CSV · ; · UTF-8". */
  const label = computed(() => {
    const f = format.value;
    return f && [file.format.toUpperCase(), f.delimiter === "\t" ? t("text_tab") : f.delimiter, shortName(f.encoding)].join(" · ");
  });
  /** Columns past the last one of a sheet are not shown. */
  const cut = computed(() => !!format.value?.cutsColumns);

  return { format, label, cut, menu, readAs, saveIn };
}
