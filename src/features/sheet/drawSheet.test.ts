import type { NativeCellLook, NativeSheetWindow } from "commahash-native";
import type { CanvasRenderingContext2D } from "nsh";
import { expect, test } from "nsh/test";
import { CellBlocks, SheetPainter } from "./drawSheet";
import { COL_COUNT, parseRange, ROW_COUNT, SheetAxis, type CellRange } from "./sheetGeometry";
import { SheetView } from "./sheetView";

const colors = { page: "", text: "", line: "", link: "", error: "", comment: "" };

/** Draws cells, and returns the ends of every line around them. */
function linesOf(cells: CellBlocks, view: SheetView, merged: CellRange[] = []): string[] {
  const lines: string[] = [];
  let start = "";
  const known: Record<string, unknown> = {
    measureText: (text: string) => ({ width: text.length * 8 }),
    moveTo: (x: number, y: number) => (start = `${x},${y}`),
    lineTo: (x: number, y: number) => lines.push(`${start} ${x},${y}`),
  };
  const cx = new Proxy(known, { get: (own, name: string) => own[name] ?? (() => {}) }) as unknown as CanvasRenderingContext2D;
  new SheetPainter().draw(cx, view, { cells, merged, showGrid: true, zoom: 1, usualFont: { name: "Arial", size: 11 }, colors });
  return lines;
}

const viewOf = (columns: SheetAxis, rows: SheetAxis) =>
  new SheetView(columns, rows, { rows: 0, cols: 0 }, { x: 0, y: 0 }, { width: 640, height: 324 });

test("merged cells have lines around them and none inside", () => {
  const thin = { style: "thin" as const, color: "#000000" };
  const looks = [[1, 1], [1, 2], [2, 1], [2, 2]].map(
    ([row, col]): NativeCellLook => ({ row, col, align: "left", numeric: false, error: false, borders: { top: thin, right: thin, bottom: thin, left: thin } }),
  );
  const read = (_row: number, rows: number, _col: number, cols: number): NativeSheetWindow => ({
    texts: Array.from({ length: rows }, () => Array.from({ length: cols }, () => "")),
    looks: _row === 0 && _col === 0 ? looks : [],
  });
  const view = viewOf(new SheetAxis({ usual: 100, spans: [] }, 1), new SheetAxis({ usual: 20, spans: [] }, 1));
  expect(linesOf(new CellBlocks(read), view).length).toBe(16);
  expect(linesOf(new CellBlocks(read), view, [parseRange("B2:C3")!]).length).toBe(8);
});

test("cells hidden up to the edge of the sheet are not read", () => {
  let reads = 0;
  const cells = new CellBlocks((row, rows, col, cols) => {
    reads++;
    const texts = Array.from({ length: rows }, (_, r) =>
      Array.from({ length: cols }, (_, c) => (row + r < 4 && col + c === 1 ? "a text that is wider than its cell" : "")),
    );
    return { texts, looks: [] };
  });
  const columns = new SheetAxis({ usual: 100, spans: [{ first: 2, last: COL_COUNT - 1, size: 0 }] }, 1);
  const rows = new SheetAxis({ usual: 20, spans: [{ first: 4, last: ROW_COUNT - 1, size: 0 }] }, 1);
  linesOf(cells, viewOf(columns, rows));
  expect(reads).toBe(1);
});
