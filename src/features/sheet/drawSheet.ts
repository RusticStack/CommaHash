import type { NativeBorderLine, NativeCellLook, NativeSheetWindow } from "commahash-native";
import type { CanvasRenderingContext2D } from "nsh";
import { COL_COUNT, ROW_COUNT, type CellRange } from "./sheetGeometry";
import type { Box, Pane, SheetView } from "./sheetView";

const BLOCK_ROWS = 64;
const BLOCK_COLS = 16;
/** Past this many blocks the ones that were read are let go. */
const MAX_BLOCKS = 256;
/** How far to the left a text can start that reaches into the view. */
const OVERFLOW_COLS = 24;
/** Files give the size of letters in print points, and the sizes of cells in pixels: 96 for 72 of them. */
export const PIXELS_PER_POINT = 96 / 72;

interface Block {
  texts: string[][];
  looks: Map<number, NativeCellLook>;
}

/** The cells of a sheet as they are shown, read from the workbook block by block when they are first drawn. */
export class CellBlocks {
  readonly #blocks = new Map<number, Block>();
  readonly #read: (row: number, rows: number, col: number, cols: number) => NativeSheetWindow;

  constructor(read: (row: number, rows: number, col: number, cols: number) => NativeSheetWindow) {
    this.#read = read;
  }

  #blockOf(row: number, col: number): Block {
    const rowBlock = Math.floor(row / BLOCK_ROWS);
    const colBlock = Math.floor(col / BLOCK_COLS);
    const key = rowBlock * COL_COUNT + colBlock;
    let block = this.#blocks.get(key);
    if (!block) {
      if (this.#blocks.size >= MAX_BLOCKS) this.#blocks.clear();
      const firstRow = rowBlock * BLOCK_ROWS;
      const firstCol = colBlock * BLOCK_COLS;
      const { texts, looks } = this.#read(
        firstRow,
        Math.min(BLOCK_ROWS, ROW_COUNT - firstRow),
        firstCol,
        Math.min(BLOCK_COLS, COL_COUNT - firstCol),
      );
      block = { texts, looks: new Map(looks.map((look) => [(look.row - firstRow) * BLOCK_COLS + look.col - firstCol, look])) };
      this.#blocks.set(key, block);
    }
    return block;
  }

  text(row: number, col: number): string {
    return this.#blockOf(row, col).texts[row % BLOCK_ROWS]?.[col % BLOCK_COLS] ?? "";
  }
  look(row: number, col: number): NativeCellLook | undefined {
    return this.#blockOf(row, col).looks.get((row % BLOCK_ROWS) * BLOCK_COLS + (col % BLOCK_COLS));
  }
}

/** The font of a cell for `cx.font`. */
function fontOf(
  look: Pick<NativeCellLook, "bold" | "italic" | "fontSize" | "fontName"> | undefined,
  usual: { name: string; size: number },
  zoom: number,
): string {
  const size = Math.round((look?.fontSize ?? usual.size) * PIXELS_PER_POINT * zoom * 10) / 10;
  const name = (look?.fontName ?? usual.name).replaceAll('"', "");
  return `${look?.italic ? "italic " : ""}${look?.bold ? "700" : "400"} ${size}px "${name}"`;
}

/** Breaks a text into the lines that fit a width: at spaces, and inside a word only when it is wider than the cell. */
function wrapLines(text: string, width: number, measure: (text: string) => number): string[] {
  const lines: string[] = [];
  for (const paragraph of text.split("\n")) {
    let line = "";
    for (const word of paragraph.split(/(?<=\s)/)) {
      if (line && measure((line + word).trimEnd()) > width) {
        lines.push(line.trimEnd());
        line = "";
      }
      line += word;
      while (line.length > 1 && measure(line.trimEnd()) > width) {
        let fits = 1;
        while (fits < line.length - 1 && measure(line.slice(0, fits + 1)) <= width) fits++;
        lines.push(line.slice(0, fits));
        line = line.slice(fits);
      }
    }
    lines.push(line.trimEnd());
  }
  return lines;
}

/** A number as it fits the width of its cell: with fewer decimals when it has many, or as a row of #. */
function fitNumber(text: string, width: number, measure: (text: string) => number): string {
  if (measure(text) <= width) return text;
  const decimals = /^-?\d+[.,](\d{3,})$/.exec(text)?.[1].length ?? 0;
  for (let count = decimals - 1; count >= 0; count--) {
    // The digits stay as they are up to the last one: this only shortens what is shown.
    const shorter = Number(text.replace(",", ".")).toFixed(count);
    const shown = text.includes(",") ? shorter.replace(".", ",") : shorter;
    if (measure(shown) <= width) return shown;
  }
  return "#".repeat(Math.max(1, Math.floor(width / Math.max(1, measure("#")))));
}

interface SheetColors {
  page: string;
  text: string;
  line: string;
  link: string;
  error: string;
  comment: string;
}

interface PaintedSheet {
  cells: CellBlocks;
  merged: CellRange[];
  showGrid: boolean;
  zoom: number;
  usualFont: { name: string; size: number };
  colors: SheetColors;
}

const LINE_WIDTH: Record<NativeBorderLine["style"], number> = {
  thin: 1,
  medium: 2,
  thick: 3,
  double: 1,
  dotted: 1,
  dashed: 1,
};
const LINE_DASH: Partial<Record<NativeBorderLine["style"], number[]>> = { dotted: [1, 2], dashed: [4, 3] };

/** Draws the cells of a sheet. The line between two cells is in the last pixel of the first one. */
export class SheetPainter {
  /** Widths of texts by font: each one asked for goes to the text engine of the system. */
  readonly #widths = new Map<string, number>();

  draw(cx: CanvasRenderingContext2D, view: SheetView, sheet: PaintedSheet): void {
    const measure = (font: string, text: string): number => {
      const key = `${font}\n${text}`;
      let width = this.#widths.get(key);
      if (width === undefined) {
        if (this.#widths.size > 20_000) this.#widths.clear();
        cx.font = font;
        width = cx.measureText(text).width;
        this.#widths.set(key, width);
      }
      return width;
    };
    for (const pane of view.panes()) new PanePainter(cx, view, sheet, pane, measure).draw();
  }
}

class PanePainter {
  readonly #merged: CellRange[];
  readonly #rows: number[];
  readonly #cols: number[];

  constructor(
    private readonly cx: CanvasRenderingContext2D,
    private readonly view: SheetView,
    private readonly sheet: PaintedSheet,
    private readonly pane: Pane,
    private readonly measure: (font: string, text: string) => number,
  ) {
    const { rows, cols } = pane;
    this.#rows = view.rows.shown(rows);
    this.#cols = view.columns.shown(cols);
    this.#merged = sheet.merged.filter(
      (one) => one.rowStart <= rows.last && one.rowEnd >= rows.first && one.colStart <= cols.last && one.colEnd >= cols.first,
    );
  }

  draw(): void {
    const { cx, pane, sheet } = this;
    cx.save();
    cx.beginPath();
    cx.rect(pane.x, pane.y, pane.width, pane.height);
    cx.clip();
    cx.fillStyle = sheet.colors.page;
    cx.fillRect(pane.x, pane.y, pane.width, pane.height);
    if (sheet.showGrid) this.#drawGrid();
    this.#drawBackgrounds();
    this.#drawTexts();
    this.#drawBordersAndComments();
    cx.restore();
  }

  #box(row: number, col: number, rowEnd = row, colEnd = col): Box {
    const { columns, rows } = this.view;
    return {
      x: this.pane.dx + columns.startOf(col),
      y: this.pane.dy + rows.startOf(row),
      width: columns.endOf(colEnd) - columns.startOf(col),
      height: rows.endOf(rowEnd) - rows.startOf(row),
    };
  }

  #blockAt(row: number, col: number): CellRange | undefined {
    return this.#merged.find((one) => row >= one.rowStart && row <= one.rowEnd && col >= one.colStart && col <= one.colEnd);
  }

  #eachCell(run: (row: number, col: number) => void): void {
    for (const row of this.#rows) for (const col of this.#cols) run(row, col);
  }

  #drawGrid(): void {
    const { cx, pane, view } = this;
    cx.fillStyle = this.sheet.colors.line;
    for (const col of this.#cols) cx.fillRect(pane.dx + view.columns.endOf(col) - 1, pane.y, 1, pane.height);
    for (const row of this.#rows) cx.fillRect(pane.x, pane.dy + view.rows.endOf(row) - 1, pane.width, 1);
  }

  #drawBackgrounds(): void {
    const { cx, sheet } = this;
    const fill = ({ x, y, width, height }: Box, color: string) => {
      cx.fillStyle = color;
      // Over the lines on all four sides: a filled cell shows none.
      cx.fillRect(x - 1, y - 1, width + 1, height + 1);
    };
    this.#eachCell((row, col) => {
      const background = sheet.cells.look(row, col)?.background;
      if (background && !this.#blockAt(row, col)) fill(this.#box(row, col), background);
    });
    for (const { rowStart, colStart, rowEnd, colEnd } of this.#merged) {
      const box = this.#box(rowStart, colStart, rowEnd, colEnd);
      const background = sheet.cells.look(rowStart, colStart)?.background;
      if (background) fill(box, background);
      else {
        // No lines inside.
        const line = sheet.showGrid ? 1 : 0;
        cx.fillStyle = sheet.colors.page;
        cx.fillRect(box.x, box.y, box.width - line, box.height - line);
      }
    }
  }

  #drawTexts(): void {
    const { cells } = this.sheet;
    const { first } = this.pane.cols;
    const before = this.view.columns.shown({ first: Math.max(0, first - OVERFLOW_COLS), last: first - 1 }).reverse();
    for (const row of this.#rows) {
      // The nearest text on the left may reach into the view.
      const near = before.find((col) => cells.text(row, col) !== "");
      if (near !== undefined) this.#drawCell(row, near);
      for (const col of this.#cols) this.#drawCell(row, col);
    }
    for (const { rowStart, colStart, rowEnd, colEnd } of this.#merged) {
      const box = this.#box(rowStart, colStart, rowEnd, colEnd);
      this.#drawText(cells.text(rowStart, colStart), cells.look(rowStart, colStart), box, () => 0);
    }
  }

  #drawCell(row: number, col: number): void {
    const text = this.sheet.cells.text(row, col);
    if (text === "" || this.#blockAt(row, col)) return;
    const { columns } = this.view;
    this.#drawText(text, this.sheet.cells.look(row, col), this.#box(row, col), (direction, needed) => {
      let room = 0;
      for (let at = col; room < needed; ) {
        const next = columns.step(at, direction, COL_COUNT);
        if (next === at || this.sheet.cells.text(row, next) !== "" || this.#blockAt(row, next)) break;
        room += columns.sizeOf(next);
        at = next;
      }
      return room;
    });
  }

  /** Draws a text in its cell. `roomBeside` tells how far it may go on over the empty cells on one side. */
  #drawText(
    text: string,
    look: NativeCellLook | undefined,
    box: Box,
    roomBeside: (direction: 1 | -1, needed: number) => number,
  ): void {
    if (text === "") return;
    const { cx, sheet } = this;
    const { zoom, colors } = sheet;
    const font = fontOf(look, sheet.usualFont, zoom);
    const size = (look?.fontSize ?? sheet.usualFont.size) * PIXELS_PER_POINT * zoom;
    const measure = (part: string) => this.measure(font, part);
    const padding = Math.max(2, Math.round(3 * zoom));
    const inside = box.width - padding * 2 - 1;
    const align = look?.align ?? "left";

    let lines = [look?.wrap ? text : text.replaceAll("\n", " ")];
    let start = box.x;
    let end = box.x + box.width - 1;
    // Most texts are far from the edge of their cell: only the others are worth measuring.
    const mayBeWide = text.length * size > inside;
    if (look?.wrap) {
      if (mayBeWide || text.includes("\n")) lines = wrapLines(text, inside, measure);
    } else if (mayBeWide) {
      const width = measure(lines[0]);
      if (look?.numeric || look?.error) lines = [fitNumber(lines[0], inside, measure)];
      else if (width > inside) {
        const missing = align === "center" ? (width - inside) / 2 : width - inside;
        if (align !== "right") end += roomBeside(1, missing);
        if (align !== "left") start -= roomBeside(-1, missing);
      }
    }

    const lineHeight = Math.round(size * 1.25);
    const height = lines.length * lineHeight;
    const isCut = mayBeWide || height > box.height;
    if (isCut) {
      cx.save();
      cx.beginPath();
      cx.rect(start, box.y, end - start, box.height - 1);
      cx.clip();
      if (sheet.showGrid && !look?.background && (start < box.x || end > box.x + box.width)) {
        // The lines a text runs over are not drawn.
        const shown = Math.min(end - start, measure(lines[0]) + padding * 2);
        cx.fillStyle = colors.page;
        if (align === "left") cx.fillRect(start, box.y, shown, box.height - 1);
        else if (align === "right") cx.fillRect(end - shown, box.y, shown, box.height - 1);
        else cx.fillRect(box.x + (box.width - shown) / 2, box.y, shown, box.height - 1);
      }
    }

    cx.font = font;
    cx.textBaseline = "middle";
    cx.textAlign = align;
    cx.fillStyle = look?.color ?? (look?.error ? colors.error : look?.link ? colors.link : colors.text);
    const x = align === "left" ? box.x + padding : align === "right" ? box.x + box.width - 1 - padding : box.x + box.width / 2;
    const free = box.height - 1 - height;
    const isLow = look?.vertical !== "top" && look?.vertical !== "center";
    // A text higher than its cell shows its beginning.
    const y = box.y + (look?.vertical === "top" ? 1 : isLow ? Math.max(0, free - 1) : Math.max(0, free / 2));
    lines.forEach((line, index) => {
      const middle = Math.round(y + index * lineHeight + lineHeight / 2);
      cx.fillText(line, x, middle);
      if (!look?.underline && !look?.strike && !look?.link) return;
      const width = measure(line);
      const from = align === "left" ? x : align === "right" ? x - width : x - width / 2;
      const thick = Math.max(1, Math.round(size / 14));
      if (look.underline || look.link) cx.fillRect(from, middle + Math.round(size * 0.42), width, thick);
      if (look.strike) cx.fillRect(from, middle, width, thick);
    });
    if (isCut) cx.restore();
  }

  #drawBordersAndComments(): void {
    const { cx, sheet } = this;
    this.#eachCell((row, col) => {
      const look = sheet.cells.look(row, col);
      if (!look?.borders && !look?.comment) return;
      const box = this.#box(row, col);
      const right = box.x + box.width - 0.5;
      const bottom = box.y + box.height - 0.5;
      if (look.borders) {
        // Merged cells have lines around them, and none inside.
        const { rowStart, rowEnd, colStart, colEnd } = this.#blockAt(row, col) ?? { rowStart: row, rowEnd: row, colStart: col, colEnd: col };
        if (row === rowStart) this.#drawLine(look.borders.top, box.x - 1, box.y - 0.5, right + 0.5, box.y - 0.5);
        if (col === colStart) this.#drawLine(look.borders.left, box.x - 0.5, box.y - 1, box.x - 0.5, bottom + 0.5);
        if (row === rowEnd) this.#drawLine(look.borders.bottom, box.x - 1, bottom, right + 0.5, bottom);
        if (col === colEnd) this.#drawLine(look.borders.right, right, box.y - 1, right, bottom + 0.5);
      }
      if (look.comment) {
        const size = Math.round(6 * sheet.zoom);
        cx.fillStyle = sheet.colors.comment;
        cx.beginPath();
        cx.moveTo(right - 0.5 - size, box.y);
        cx.lineTo(right - 0.5, box.y);
        cx.lineTo(right - 0.5, box.y + size);
        cx.closePath();
        cx.fill();
      }
    });
  }

  #drawLine(line: NativeBorderLine | null | undefined, x1: number, y1: number, x2: number, y2: number): void {
    if (!line) return;
    const { cx } = this;
    const across = y1 === y2;
    const dash = LINE_DASH[line.style];
    cx.strokeStyle = line.color;
    cx.lineWidth = LINE_WIDTH[line.style];
    cx.setLineDash(dash ?? []);
    for (const shift of line.style === "double" ? [-1, 1] : [0]) {
      cx.beginPath();
      cx.moveTo(x1 + (across ? 0 : shift), y1 + (across ? shift : 0));
      cx.lineTo(x2 + (across ? 0 : shift), y2 + (across ? shift : 0));
      cx.stroke();
    }
    if (dash) cx.setLineDash([]);
  }
}
