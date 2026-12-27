/** What the grid asks for: reads of one open file, the fonts, and its zoom. */
import { clampZoom, type SheetGridPort, type SheetZoomStore } from "../sheet";
import { commands, onSheetComplete } from "./commands";
import { onFontsLoaded, preloadFonts, requestFonts } from "./fonts";
import type { Office } from "./office";
import type { OfficeFile } from "./openFile";
import { localSetting } from "./settings";

export function gridPort({ file, errorText, debug }: Pick<Office, "file" | "errorText" | "debug">): SheetGridPort {
  const { id } = file;
  /** The grid shows a failed read as text. */
  const readable = <T>(read: Promise<T>): Promise<T> =>
    read.catch((e: unknown) => {
      throw new Error(errorText(e));
    });
  return {
    fileKey: () => id,
    source: () => ({
      layout: (sheet) => readable(commands.layout(id, sheet)),
      tile: (sheet, area, locale, version) => readable(commands.tile(id, sheet, area, locale, version)),
      async drawings(sheet, locale) {
        const { charts } = await readable(commands.charts(id, sheet, locale));
        return { drawings: charts.map(({ list, ...c }) => ({ ...c, kind: c.kind ?? "chart", ambd: list })) };
      },
    }),
    onSheetComplete: async (cb) =>
      onSheetComplete((e) => {
        if (e.id === id) cb(e);
      }),
    fonts: { preload: preloadFonts, onLoaded: onFontsLoaded, request: requestFonts },
    perf: debug?.gridPerf?.(file),
  };
}

/** The zoom chosen for a file, by its folder's and its own name: ids are new at each start. */
export function zoomStore(file: Pick<OfficeFile, "name" | "folder">, settings: string): SheetZoomStore {
  const key = () => `${settings}_zoom_${file.folder}/${file.name}`;
  return {
    key,
    load() {
      const zoom = parseFloat(localSetting.load(key()) ?? "");
      return zoom > 0 ? clampZoom(zoom) : null;
    },
    save: (zoom) => localSetting.save(key(), String(zoom)),
  };
}
