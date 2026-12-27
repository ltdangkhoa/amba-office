/** The studio's side of the grid: reads of one open file, the fonts, and its zoom. */
import { clampZoom, type SheetGridPort, type SheetZoomStore } from "amba-office-vue/sheet";
import { errorText } from "../i18n";
import { commands, onSheetComplete, type StudioFile } from "./commands";
import { gridPerf } from "./devHook";
import { onFontsLoaded, preloadFonts, requestFonts } from "./fonts";

/** The grid shows a failed read as text. */
const readable = <T>(read: Promise<T>): Promise<T> =>
  read.catch((e: unknown) => {
    throw new Error(errorText(e));
  });

export function gridPort(file: Pick<StudioFile, "id" | "name" | "folder">): SheetGridPort {
  const { id } = file;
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
    perf: gridPerf(file),
  };
}

/** The zoom chosen for a file, by its folder's and its own name: ids are new at each start. */
export function zoomStore(file: Pick<StudioFile, "name" | "folder">): SheetZoomStore {
  const key = () => `studio_zoom_${file.folder}/${file.name}`;
  return {
    key,
    load() {
      try {
        const zoom = parseFloat(localStorage.getItem(key()) ?? "");
        return zoom > 0 ? clampZoom(zoom) : null;
      } catch {
        return null;
      }
    },
    save(zoom) {
      try {
        localStorage.setItem(key(), String(zoom));
      } catch {
        // No storage: the zoom holds until the file closes.
      }
    },
  };
}
