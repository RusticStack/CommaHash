import type { CanvasRenderingContext2D } from "nsh";
import { COL_COUNT, columnName, ROW_COUNT, type CellRange } from "./sheetGeometry";
import { HEAD_HEIGHT, type Box, type SheetView } from "./sheetView";

/** The side of the square that is dragged to fill cells. */
export const HANDLE_SIZE = 7;

export interface SelectionColors {
  head: string;
  headText: string;
  headSelected: string;
  headSelectedText: string;
  line: string;
  frozenLine: string;
  primary: string;
  onPrimary: string;
}

/** What is drawn over the cells: the letters and numbers at the sides, and what is selected. */
export interface SheetMarks {
  selection: CellRange;
  /** The selected cell that is not tinted: it takes what is typed. */
  active: CellRange;
  /** What dragging the handle would fill. */
  filling: CellRange | null;
  copied: CellRange | null;
  /** The cells a formula names while it is typed, each in its color. */
  references: { range: CellRange; color: string }[];
  /** Whether the selection can be dragged at its corner to fill cells. */
  hasHandle: boolean;
  /** Where the new edge of a column or row that is being resized is. */
  resizing: { isColumn: boolean; place: number } | null;
  colors: SelectionColors;
}

const isWholeColumns = ({ rowStart, rowEnd }: CellRange) => rowStart === 0 && rowEnd >= ROW_COUNT - 1;
const isWholeRows = ({ colStart, colEnd }: CellRange) => colStart === 0 && colEnd >= COL_COUNT - 1;

/** Where the handle is, or null when the end of the selection is out of sight or without an end. */
export function handleBox(view: SheetView, selection: CellRange): Box | null {
  if (isWholeColumns(selection) || isWholeRows(selection)) return null;
  const x = view.x(selection.colEnd) + view.columns.sizeOf(selection.colEnd) - 1;
  const y = view.y(selection.rowEnd) + view.rows.sizeOf(selection.rowEnd) - 1;
  const left = view.headWidth + (selection.colEnd < view.frozen.cols ? 0 : view.frozenWidth);
  const top = HEAD_HEIGHT + (selection.rowEnd < view.frozen.rows ? 0 : view.frozenHeight);
  if (x < left || y < top || x > view.size.width || y > view.size.height) return null;
  return { x: x - Math.floor(HANDLE_SIZE / 2), y: y - Math.floor(HANDLE_SIZE / 2), width: HANDLE_SIZE, height: HANDLE_SIZE };
}

export function drawSelection(cx: CanvasRenderingContext2D, view: SheetView, marks: SheetMarks): void {
  const { colors, selection } = marks;
  for (const pane of view.panes()) {
    cx.save();
    cx.beginPath();
    cx.rect(pane.x, pane.y, pane.width, pane.height);
    cx.clip();
    /** A range in this part of the view, cut near its edges: whole columns are millions of points high. */
    const boxOf = (range: CellRange): Box => {
      const left = Math.max(pane.x - 8, pane.dx + view.columns.startOf(range.colStart) - 1);
      const top = Math.max(pane.y - 8, pane.dy + view.rows.startOf(range.rowStart) - 1);
      const right = Math.min(pane.x + pane.width + 8, pane.dx + view.columns.endOf(range.colEnd) - 1);
      const bottom = Math.min(pane.y + pane.height + 8, pane.dy + view.rows.endOf(range.rowEnd) - 1);
      return { x: left, y: top, width: Math.max(0, right - left), height: Math.max(0, bottom - top) };
    };
    const isSeen = ({ width, height }: Box) => width > 0 && height > 0;
    const outline = (range: CellRange, color: string, width: number, dash: number[] = []) => {
      const box = boxOf(range);
      if (!isSeen(box)) return;
      cx.strokeStyle = color;
      cx.lineWidth = width;
      cx.setLineDash(dash);
      cx.strokeRect(box.x + 0.5, box.y + 0.5, box.width, box.height);
      cx.setLineDash([]);
    };

    const all = boxOf(selection);
    if (isSeen(all)) {
      const own = boxOf(marks.active);
      cx.save();
      cx.globalAlpha = 0.1;
      cx.fillStyle = colors.primary;
      // The four parts around the active cell.
      const inner = isSeen(own) ? own : { x: all.x, y: all.y, width: 0, height: 0 };
      const allRight = all.x + all.width;
      const allBottom = all.y + all.height;
      cx.fillRect(all.x, all.y, all.width, inner.y - all.y);
      cx.fillRect(all.x, inner.y + inner.height, all.width, allBottom - inner.y - inner.height);
      cx.fillRect(all.x, inner.y, inner.x - all.x, inner.height);
      cx.fillRect(inner.x + inner.width, inner.y, allRight - inner.x - inner.width, inner.height);
      cx.restore();
      outline(selection, colors.primary, 2);
    }
    if (marks.filling) outline(marks.filling, colors.primary, 1, [4, 3]);
    if (marks.copied) outline(marks.copied, colors.primary, 2, [6, 4]);
    for (const { range, color } of marks.references) {
      const box = boxOf(range);
      if (!isSeen(box)) continue;
      cx.save();
      cx.globalAlpha = 0.08;
      cx.fillStyle = color;
      cx.fillRect(box.x, box.y, box.width, box.height);
      cx.restore();
      outline(range, color, 2);
    }
    cx.restore();
  }

  const handle = marks.hasHandle ? handleBox(view, selection) : null;
  if (handle) {
    cx.fillStyle = colors.onPrimary;
    cx.fillRect(handle.x - 1, handle.y - 1, handle.width + 2, handle.height + 2);
    cx.fillStyle = colors.primary;
    cx.fillRect(handle.x, handle.y, handle.width, handle.height);
  }

  drawHeads(cx, view, marks);

  if (marks.resizing) {
    const { isColumn, place } = marks.resizing;
    cx.fillStyle = colors.primary;
    if (isColumn) cx.fillRect(place - 1, 0, 2, view.size.height);
    else cx.fillRect(0, place - 1, view.size.width, 2);
  }
}

function drawHeads(cx: CanvasRenderingContext2D, view: SheetView, { colors, selection }: SheetMarks): void {
  const { width, height } = view.size;
  const { headWidth } = view;
  cx.font = "500 11px system-ui";
  cx.textBaseline = "middle";
  cx.textAlign = "center";
  cx.fillStyle = colors.head;
  cx.fillRect(0, 0, width, HEAD_HEIGHT);
  cx.fillRect(0, 0, headWidth, height);

  for (const pane of view.panes()) {
    if (pane.y === HEAD_HEIGHT) {
      cx.save();
      cx.beginPath();
      cx.rect(pane.x, 0, pane.width, HEAD_HEIGHT);
      cx.clip();
      for (let col = pane.cols.first; col <= pane.cols.last; col++) {
        const size = view.columns.sizeOf(col);
        if (size === 0) continue;
        const x = pane.dx + view.columns.startOf(col);
        const isSelected = col >= selection.colStart && col <= selection.colEnd;
        if (isSelected) {
          cx.fillStyle = isWholeColumns(selection) ? colors.primary : colors.headSelected;
          cx.fillRect(x - 1, 0, size, HEAD_HEIGHT);
        }
        cx.fillStyle = !isSelected ? colors.headText : isWholeColumns(selection) ? colors.onPrimary : colors.headSelectedText;
        if (size > 12) cx.fillText(columnName(col), x + size / 2, HEAD_HEIGHT / 2);
        cx.fillStyle = colors.line;
        cx.fillRect(x + size - 1, 0, 1, HEAD_HEIGHT);
      }
      cx.restore();
    }
    if (pane.x === headWidth) {
      cx.save();
      cx.beginPath();
      cx.rect(0, pane.y, headWidth, pane.height);
      cx.clip();
      for (let row = pane.rows.first; row <= pane.rows.last; row++) {
        const size = view.rows.sizeOf(row);
        if (size === 0) continue;
        const y = pane.dy + view.rows.startOf(row);
        const isSelected = row >= selection.rowStart && row <= selection.rowEnd;
        if (isSelected) {
          cx.fillStyle = isWholeRows(selection) ? colors.primary : colors.headSelected;
          cx.fillRect(0, y - 1, headWidth, size);
        }
        cx.fillStyle = !isSelected ? colors.headText : isWholeRows(selection) ? colors.onPrimary : colors.headSelectedText;
        if (size > 9) cx.fillText(String(row + 1), headWidth / 2, y + size / 2);
        cx.fillStyle = colors.line;
        cx.fillRect(0, y + size - 1, headWidth, 1);
      }
      cx.restore();
    }
  }

  cx.fillStyle = colors.head;
  cx.fillRect(0, 0, headWidth, HEAD_HEIGHT);
  cx.fillStyle = colors.frozenLine;
  cx.fillRect(0, HEAD_HEIGHT - 1, width, 1);
  cx.fillRect(headWidth - 1, 0, 1, height);
  if (view.frozenWidth > 0) cx.fillRect(headWidth + view.frozenWidth - 1, 0, 1, height);
  if (view.frozenHeight > 0) cx.fillRect(0, HEAD_HEIGHT + view.frozenHeight - 1, width, 1);
}
