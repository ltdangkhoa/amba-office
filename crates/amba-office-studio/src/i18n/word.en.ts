import type { WordMessages } from "amba-office-vue/word";

/** The texts of the Word editor that differ from the package's: here pictures are pasted only. */
export const word: Partial<WordMessages> = {
  wimg_tip:
    "Pictures go in at the caret: paste a PNG, JPEG or GIF image (up to 20 MB) with ⌘V / Ctrl+V. A picture is as wide as its pixels at 96 dpi, at most the text width. Click it to select it, drag a corner to resize it (the ratio is kept), press Delete to remove it.",
};
