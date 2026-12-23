import { COL_COUNT, ROW_COUNT, type CellRange, type SheetAxis } from "./sheetGeometry";

/** How tall the letters of the columns are. */
export const HEAD_HEIGHT = 24;
/** How close the pointer has to be to an edge to take hold of it. */
const GRAB = 4;

export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** A part of the view that scrolls as one: frozen rows and columns make up to four of them. */
export interface Pane extends Box {
  /** What to add to a place in the sheet to have it in the view. */
  dx: number;
  dy: number;
  cols: { first: number; last: number };
  rows: { first: number; last: number };
}

/** What is at a place of the view. Edges are those that change the width of a column or the height of a row. */
export type SheetPart = "corner" | "columnHead" | "columnEdge" | "rowHead" | "rowEdge" | "cell";

/** Which cells of a sheet show where, for the size of the view and how far it is scrolled. */
export class SheetView {
  readonly headWidth: number;
  /** How much of the view the frozen columns and rows take. */
  readonly frozenWidth: number;
  readonly frozenHeight: number;

  constructor(
    readonly columns: SheetAxis,
    readonly rows: SheetAxis,
    readonly frozen: { rows: number; cols: number },
    readonly scroll: { x: number; y: number },
    readonly size: { width: number; height: number },
  ) {
    const lastRow = Math.min(ROW_COUNT, rows.at(scroll.y + size.height) + 1);
    this.headWidth = Math.max(40, String(lastRow).length * 8 + 16);
    this.frozenWidth = frozen.cols > 0 ? columns.startOf(frozen.cols) : 0;
    this.frozenHeight = frozen.rows > 0 ? rows.startOf(frozen.rows) : 0;
  }

  /** The room for the cells that scroll. */
  get scrollWidth(): number {
    return Math.max(0, this.size.width - this.headWidth - this.frozenWidth);
  }
  get scrollHeight(): number {
    return Math.max(0, this.size.height - HEAD_HEIGHT - this.frozenHeight);
  }

  x(col: number): number {
    return this.headWidth + this.columns.startOf(col) - (col < this.frozen.cols ? 0 : this.scroll.x);
  }
  y(row: number): number {
    return HEAD_HEIGHT + this.rows.startOf(row) - (row < this.frozen.rows ? 0 : this.scroll.y);
  }

  /** Where a cell, or a block of merged ones, is in the view. */
  boxOf({ rowStart, colStart, rowEnd, colEnd }: CellRange): Box {
    const x = this.x(colStart);
    const y = this.y(rowStart);
    return {
      x,
      y,
      width: this.columns.endOf(colEnd) - this.columns.startOf(colStart),
      height: this.rows.endOf(rowEnd) - this.rows.startOf(rowStart),
    };
  }

  columnAt(x: number): number {
    const inside = x - this.headWidth;
    return Math.min(COL_COUNT - 1, this.columns.at(inside < this.frozenWidth ? inside : inside + this.scroll.x));
  }
  rowAt(y: number): number {
    const inside = y - HEAD_HEIGHT;
    return Math.min(ROW_COUNT - 1, this.rows.at(inside < this.frozenHeight ? inside : inside + this.scroll.y));
  }

  partAt(x: number, y: number): { part: SheetPart; row: number; col: number } {
    const col = this.columnAt(x);
    const row = this.rowAt(y);
    const isLeft = x < this.headWidth;
    const isTop = y < HEAD_HEIGHT;
    if (isLeft && isTop) return { part: "corner", row, col };
    if (isTop) {
      if (this.x(col) + this.columns.sizeOf(col) - x <= GRAB) return { part: "columnEdge", row, col };
      if (x - this.x(col) < GRAB && col > 0) return { part: "columnEdge", row, col: col - 1 };
      return { part: "columnHead", row, col };
    }
    if (isLeft) {
      if (this.y(row) + this.rows.sizeOf(row) - y <= GRAB) return { part: "rowEdge", row, col };
      if (y - this.y(row) < GRAB && row > 0) return { part: "rowEdge", row: row - 1, col };
      return { part: "rowHead", row, col };
    }
    return { part: "cell", row, col };
  }

  panes(): Pane[] {
    const across = [
      { start: this.headWidth, size: Math.min(this.frozenWidth, this.size.width - this.headWidth), scroll: 0 },
      { start: this.headWidth + this.frozenWidth, size: this.scrollWidth, scroll: this.scroll.x },
    ];
    const down = [
      { start: HEAD_HEIGHT, size: Math.min(this.frozenHeight, this.size.height - HEAD_HEIGHT), scroll: 0 },
      { start: HEAD_HEIGHT + this.frozenHeight, size: this.scrollHeight, scroll: this.scroll.y },
    ];
    const panes: Pane[] = [];
    for (const v of down) {
      for (const h of across) {
        if (h.size <= 0 || v.size <= 0) continue;
        const dx = this.headWidth - h.scroll;
        const dy = HEAD_HEIGHT - v.scroll;
        panes.push({
          x: h.start,
          y: v.start,
          width: h.size,
          height: v.size,
          dx,
          dy,
          cols: this.columns.range(h.start - dx, h.start - dx + h.size, COL_COUNT),
          rows: this.rows.range(v.start - dy, v.start - dy + v.size, ROW_COUNT),
        });
      }
    }
    return panes;
  }

  /** How far to scroll for a cell to be in the view: not at all when it is. */
  scrollFor(row: number, col: number): { x: number; y: number } {
    let { x, y } = this.scroll;
    if (col >= this.frozen.cols) {
      const start = this.columns.startOf(col) - this.frozenWidth;
      const end = this.columns.endOf(col) - this.frozenWidth;
      if (end - x > this.scrollWidth) x = end - this.scrollWidth;
      if (start < x) x = start;
    }
    if (row >= this.frozen.rows) {
      const start = this.rows.startOf(row) - this.frozenHeight;
      const end = this.rows.endOf(row) - this.frozenHeight;
      if (end - y > this.scrollHeight) y = end - this.scrollHeight;
      if (start < y) y = start;
    }
    return { x, y };
  }
}
