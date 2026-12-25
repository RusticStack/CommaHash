import type { NativePasteMode } from "commahash-native";
import { Clipboard, untracked } from "nsh";
import type { OpenSheet } from "./openSheet";

/** Copies the selected cells for this and other apps. After `cut`, pasting them moves them. */
export async function copyCells(open: OpenSheet, cut = false): Promise<void> {
  const sheet = untracked(open.sheetId);
  const { range } = untracked(() => open.selection());
  const text = open.act((book) => book.copy(sheet, range, cut));
  if (text === undefined) return;
  open.copied.set({ sheet, range, text });
  await Clipboard.writeText(text);
}

export async function pasteCells(open: OpenSheet, mode: NativePasteMode = "all"): Promise<void> {
  const text = await Clipboard.readText();
  // An empty cell that was copied is no text either.
  if (!text && untracked(open.copied)?.text !== "") return;
  const filled = open.act((book, sheet, range) => book.paste(sheet, range, text, mode));
  if (filled) open.selectRange(filled);
  open.copied.set(null);
}
