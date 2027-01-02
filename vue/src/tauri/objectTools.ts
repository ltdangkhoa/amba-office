/**
 * What lies over the cells: pictures, shapes and charts, which are selected, moved, resized, deleted
 * and linked, the tools of a chart, and where links lead.
 */
import type { SheetTab } from "amba-office-render";
import { useSheetDrawings, useSheetLinks, type SheetDrawingsOptions, type SheetShell, type SheetTools } from "../sheet";
import type { Office } from "./office";
import { sheetWords } from "./sheetWords";

/** `place`: what every tool of the editor is given. */
export function useObjectTools(office: Office, shell: SheetShell<SheetTab>, place: Pick<SheetDrawingsOptions, "editor" | "edit" | "file" | "sheetName" | "text" | "notify" | "ask">) {
  const { editor, grid, sel } = shell;
  const warn = (text: string) => shell.showNotice(text, "warn", 4000);

  const drawings = useSheetDrawings({
    ...place,
    geometry: grid.geometry,
    view: grid.view,
    charts: grid.charts,
    ranges: () => sel.ranges.value,
    region: shell.region,
    sheetNames: () => shell.tabs.names.value,
    repaint: () => grid.schedule(),
  });

  /** Opens an address of the file in the person's browser or mail program. The Rust side opens no other kind. */
  const openUrl = (address: string) => office.openLink(address).catch((e: unknown) => warn(office.errorText(e)));

  const links = useSheetLinks({
    scroller: shell.scroller,
    tabs: () => shell.tabs.tabs.value,
    activeSheetIndex: shell.activeSheetIndex,
    ready: shell.ready,
    select: (row, col) => sel.select(row, col),
    selectRect: (cells) => sel.selectFrom(cells),
    reveal: shell.reveal,
    openUrl,
    pointAt: shell.pointAt,
    linkAt: drawings.linkAt,
    linkedAt: drawings.linkedAt,
    pick: drawings.press,
    enabled: () => !editor.editing.value,
    text: sheetWords(office),
    warn,
  });

  /** The selected object, at the box a drag gives it. */
  const drawing = () => drawings.ghost.value ?? drawings.selected.value;
  const tools = {
    drawing,
    pointer: {
      drawingLink: links.press,
      pickDrawing: drawings.press,
      dragDrawing: { move: drawings.onMove, drop: drawings.onUp },
    },
    objectMenu: (at) => drawings.objectMenu(at),
  } satisfies SheetTools;
  return { drawings, links, openUrl, drawing, tools };
}
