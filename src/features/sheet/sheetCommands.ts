import type { NativeCellInput } from "commahash-native";
import { untracked } from "nsh";
import type { MenuItem as DesktopMenuItem } from "nsh/desktop";
import { showToast } from "../../ui";
import type { Cell, OpenSheet } from "./openSheet";
import { copyCells, pasteCells } from "./sheetClipboard";
import { COL_COUNT, columnName, rangeName, ROW_COUNT, type CellRange } from "./sheetGeometry";

export const NUMBER_FORMATS = [
  { value: "general", label: "General", code: "general" },
  { value: "number", label: "Number", code: "#,##0.00" },
  { value: "integer", label: "Whole number", code: "#,##0" },
  { value: "eur", label: "Euro", code: "#,##0.00 €" },
  { value: "currency", label: "Dollar", code: "$#,##0.00" },
  { value: "gbp", label: "Pound", code: "£#,##0.00" },
  { value: "percent", label: "Percent", code: "0.00%" },
  { value: "date", label: "Date", code: "dd/mm/yyyy" },
  { value: "isoDate", label: "Date (ISO)", code: "yyyy-mm-dd" },
  { value: "time", label: "Time", code: "hh:mm" },
  { value: "dateTime", label: "Date and time", code: "dd/mm/yyyy hh:mm" },
  { value: "scientific", label: "Scientific", code: "0.00E+00" },
  { value: "text", label: "Text", code: "@" },
];

/** A number format with one more or one less decimal, or null when it has no place for them. */
export function withDecimals(code: string, change: 1 | -1): string | null {
  if (/[ymdhs@]/i.test(code.replace(/"[^"]*"|\[[^\]]*\]|general/gi, ""))) return null;
  if (code.toLowerCase() === "general") return change > 0 ? "0.0" : "0";
  // Every part of it: numbers above and below zero can have their own.
  return code
    .split(";")
    .map((part) => {
      const [digits, decimals = ""] = /[0#](?:[0#,]*[0#])?(?:\.([0#]+))?/.exec(part) ?? [];
      if (!digits) return part;
      const whole = decimals ? digits.slice(0, -decimals.length - 1) : digits;
      const count = Math.min(15, Math.max(0, decimals.length + change));
      return part.replace(digits, () => (count > 0 ? `${whole}.${"0".repeat(count)}` : whole));
    })
    .join(";");
}

export function changeDecimals(open: OpenSheet, change: 1 | -1): void {
  const code = withDecimals(untracked(open.activeCell).numberFormat, change);
  if (code) open.act((book, sheet, range) => book.setStyle(sheet, range, "numFmt", code));
}

const isOneCell = (open: OpenSheet, { rowStart, colStart, rowEnd, colEnd }: CellRange) => {
  const block = untracked(() => open.blockAt({ row: rowStart, col: colStart }));
  return block.rowEnd >= rowEnd && block.colEnd >= colEnd;
};

/** The table around a cell: as far as there are filled cells next to each other. */
export function regionAround(open: OpenSheet, { row, col }: Cell): CellRange {
  return untracked(() => {
    const cells = open.cells();
    const { usedRows, usedCols } = open.sheet();
    const region = { rowStart: row, rowEnd: row, colStart: col, colEnd: col };
    const hasRow = (at: number) => {
      if (at < 0 || at >= usedRows) return false;
      for (let c = Math.max(0, region.colStart - 1); c <= region.colEnd + 1; c++) if (cells.text(at, c) !== "") return true;
      return false;
    };
    const hasCol = (at: number) => {
      if (at < 0 || at >= usedCols) return false;
      for (let r = Math.max(0, region.rowStart - 1); r <= region.rowEnd + 1; r++) if (cells.text(r, at) !== "") return true;
      return false;
    };
    for (let hasGrown = true; hasGrown; ) {
      hasGrown = false;
      while (hasCol(region.colEnd + 1)) (region.colEnd++, (hasGrown = true));
      while (hasCol(region.colStart - 1)) (region.colStart--, (hasGrown = true));
      while (hasRow(region.rowEnd + 1)) (region.rowEnd++, (hasGrown = true));
      while (hasRow(region.rowStart - 1)) (region.rowStart--, (hasGrown = true));
    }
    return region;
  });
}

/** Whether the first row names the columns: only words, over something that is not or in heavy letters. */
export function hasHeader(open: OpenSheet, range: CellRange): boolean {
  return untracked(() => {
    if (range.rowEnd <= range.rowStart) return false;
    const cells = open.cells();
    let isAboveNumbers = false;
    let isBold = true;
    for (let col = range.colStart; col <= range.colEnd; col++) {
      const look = cells.look(range.rowStart, col);
      if (cells.text(range.rowStart, col) === "" || look?.numeric) return false;
      if (!look?.bold) isBold = false;
      if (cells.look(range.rowStart + 1, col)?.numeric) isAboveNumbers = true;
    }
    const isBoldBelow = cells.look(range.rowStart + 1, range.colStart)?.bold === true;
    return isAboveNumbers || (isBold && !isBoldBelow);
  });
}

/** The cells a command about a table is for: those selected, or the whole table around a single one. */
export function tableRange(open: OpenSheet): CellRange {
  const { active, range } = untracked(() => open.selection());
  if (isOneCell(open, range)) return regionAround(open, active);
  const { usedRows, usedCols } = untracked(open.sheet);
  return {
    ...range,
    rowEnd: Math.max(range.rowStart, Math.min(range.rowEnd, usedRows - 1)),
    colEnd: Math.max(range.colStart, Math.min(range.colEnd, usedCols - 1)),
  };
}

export function sortTable(open: OpenSheet, ascending: boolean): void {
  if (!open.commit()) return;
  const { active, range: selected } = untracked(() => open.selection());
  // Sorting a single column would tear the rows of its table apart.
  const range =
    selected.colStart === selected.colEnd && !isOneCell(open, selected) ? regionAround(open, active) : tableRange(open);
  const isNamed = hasHeader(open, range);
  const isDone = open.act((book, sheet) => {
    book.sortRange(sheet, range, active.col, ascending, isNamed);
    return true;
  });
  if (!isDone) return;
  open.selectRange(range);
  showToast(`Sorted ${rangeName(range)} by column ${columnName(active.col)}`, {
    description: isNamed ? "The first row stayed on top as its header." : undefined,
  });
}

/** Adds up the numbers above or beside the cell, or below each selected column. */
export function autoSum(open: OpenSheet, name = "SUM"): void {
  if (!open.commit()) return;
  untracked(() => {
    const { active, range } = open.selection();
    const cells = open.cells();
    const isNumber = (row: number, col: number) => row >= 0 && col >= 0 && cells.look(row, col)?.numeric === true;
    if (!isOneCell(open, range) && range.rowEnd > range.rowStart) {
      const { rowStart, rowEnd, colStart, colEnd } = tableRange(open);
      const isBelowFree = Array.from({ length: colEnd - colStart + 1 }, (_, i) => cells.text(rowEnd, colStart + i)).every((text) => text === "");
      // An empty last row of the selection is where the sums belong.
      const last = isBelowFree ? rowEnd - 1 : rowEnd;
      const inputs: NativeCellInput[] = [];
      for (let col = colStart; col <= colEnd; col++) {
        inputs.push({ row: last + 1, col, input: `=${name}(${rangeName({ rowStart, rowEnd: last, colStart: col, colEnd: col })})` });
      }
      open.change((book, sheet) => book.setCells(sheet, inputs));
      open.selectRange({ rowStart: last + 1, rowEnd: last + 1, colStart, colEnd });
      return;
    }
    const { row, col } = active;
    let from: CellRange | null = null;
    if (isNumber(row - 1, col)) {
      let first = row - 1;
      while (isNumber(first - 1, col)) first--;
      from = { rowStart: first, rowEnd: row - 1, colStart: col, colEnd: col };
    } else if (isNumber(row, col - 1)) {
      let first = col - 1;
      while (isNumber(row, first - 1)) first--;
      from = { rowStart: row, rowEnd: row, colStart: first, colEnd: col - 1 };
    }
    // The user sees what is added up and can still point at other cells.
    const text = `=${name}(${from ? rangeName(from) : ""}`;
    open.edit("cell", text);
    open.caret.set(text.length);
  });
}

export async function mergeCells(open: OpenSheet): Promise<void> {
  const { range } = untracked(() => open.selection());
  const isMerged = untracked(open.merged).some((one) => rangeName(one) === rangeName(range));
  if (isMerged) {
    open.act((book, sheet) => book.unmerge(sheet, range));
    return;
  }
  const dropped = open.act((book, sheet) => {
    const count = book.merge(sheet, range);
    book.setStyle(sheet, range, "alignment.horizontal", "center");
    return count;
  });
  if (dropped) {
    showToast(`Merging kept only the first cell`, {
      description: `${dropped} other ${dropped === 1 ? "cell was" : "cells were"} emptied. Undo brings ${dropped === 1 ? "it" : "them"} back.`,
      tone: "warning",
    });
  }
}

export const isWholeColumns = ({ rowStart, rowEnd }: CellRange): boolean => rowStart === 0 && rowEnd >= ROW_COUNT - 1;
export const isWholeRows = ({ colStart, colEnd }: CellRange): boolean => colStart === 0 && colEnd >= COL_COUNT - 1;

const counted = (count: number, one: string, many: string) => (count === 1 ? one : `${count} ${many}`);

/** The menu of the selected cells, rows or columns. */
export function cellMenu(open: OpenSheet, actions: { onLink: () => void; onChart: () => void }): (DesktopMenuItem | false)[] {
  const { range, active } = untracked(() => open.selection());
  const rows = range.rowEnd - range.rowStart + 1;
  const cols = range.colEnd - range.colStart + 1;
  const isColumns = isWholeColumns(range);
  const isRows = isWholeRows(range);
  const { link } = untracked(open.activeCell);
  return [
    { label: "Cut", onSelect: () => void copyCells(open, true) },
    { label: "Copy", onSelect: () => void copyCells(open) },
    { label: "Paste", onSelect: () => void pasteCells(open) },
    { label: "Paste values only", onSelect: () => void pasteCells(open, "values") },
    { label: "Paste formatting only", onSelect: () => void pasteCells(open, "looks") },
    { type: "separator" },
    !isColumns && {
      label: `Insert ${counted(rows, "row", "rows")} above`,
      onSelect: () => void open.act((book, sheet) => book.insertRows(sheet, range.rowStart, rows)),
    },
    !isColumns && {
      label: `Insert ${counted(rows, "row", "rows")} below`,
      onSelect: () => void open.act((book, sheet) => book.insertRows(sheet, range.rowEnd + 1, rows)),
    },
    !isRows && {
      label: `Insert ${counted(cols, "column", "columns")} left`,
      onSelect: () => void open.act((book, sheet) => book.insertColumns(sheet, range.colStart, cols)),
    },
    !isRows && {
      label: `Insert ${counted(cols, "column", "columns")} right`,
      onSelect: () => void open.act((book, sheet) => book.insertColumns(sheet, range.colEnd + 1, cols)),
    },
    !isColumns && {
      label: `Delete ${counted(rows, "row", "rows")}`,
      onSelect: () => void open.act((book, sheet) => book.deleteRows(sheet, range.rowStart, rows)),
    },
    !isRows && {
      label: `Delete ${counted(cols, "column", "columns")}`,
      onSelect: () => void open.act((book, sheet) => book.deleteColumns(sheet, range.colStart, cols)),
    },
    { type: "separator" },
    isColumns && {
      label: `Fit ${counted(cols, "column", "columns")} to contents`,
      onSelect: () => void open.act((book, sheet) => book.fitColumns(sheet, range.colStart, range.colEnd)),
    },
    isColumns && {
      label: `Hide ${counted(cols, "column", "columns")}`,
      onSelect: () => void open.act((book, sheet) => book.setColumnWidth(sheet, range.colStart, range.colEnd, 0)),
    },
    isColumns && {
      label: "Show hidden columns",
      onSelect: () => void open.act((book, sheet) => showHidden(book.columnWidths(sheet).spans, range.colStart, range.colEnd, (first, last) => book.setColumnWidth(sheet, first, last, null))),
    },
    isRows && {
      label: `Hide ${counted(rows, "row", "rows")}`,
      onSelect: () => void open.act((book, sheet) => book.setRowHeight(sheet, range.rowStart, range.rowEnd, 0)),
    },
    isRows && {
      label: "Show hidden rows",
      onSelect: () => void open.act((book, sheet) => showHidden(book.rowHeights(sheet).spans, range.rowStart, range.rowEnd, (first, last) => book.setRowHeight(sheet, first, last, null))),
    },
    { label: "Clear contents", onSelect: () => void open.act((book, sheet) => book.clearRange(sheet, range)) },
    { label: "Clear formatting", onSelect: () => void open.act((book, sheet) => book.clearFormats(sheet, range)) },
    { type: "separator" },
    { label: "Sort A to Z", onSelect: () => sortTable(open, true) },
    { label: "Sort Z to A", onSelect: () => sortTable(open, false) },
    { type: "separator" },
    { label: link ? "Edit link…" : "Link…", onSelect: actions.onLink },
    Boolean(link) && {
      label: "Remove link",
      onSelect: () => void open.act((book, sheet) => book.setLink(sheet, active.row, active.col, null)),
    },
    { label: "Insert chart", onSelect: actions.onChart },
  ];
}

/** Gives the hidden rows or columns among and next to the selected ones their usual size again. */
function showHidden(
  spans: { first: number; last: number; size: number }[],
  from: number,
  to: number,
  show: (first: number, last: number) => void,
): void {
  for (const { first, last, size } of spans) {
    if (size === 0 && last >= from - 1 && first <= to + 1) show(Math.max(first, 0), last);
  }
}
