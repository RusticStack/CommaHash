import { expect, test } from "nsh/test";
import { SheetAxis } from "./sheetGeometry";
import { HEAD_HEIGHT, SheetView } from "./sheetView";

const columns = new SheetAxis({ usual: 100, spans: [] }, 1);
const rows = new SheetAxis({ usual: 20, spans: [] }, 1);
const viewAt = (scroll: { x: number; y: number }, frozen = { rows: 0, cols: 0 }) =>
  new SheetView(columns, rows, frozen, scroll, { width: 540, height: 224 });

test("a place in the view belongs to a cell, also when it is scrolled", () => {
  const view = viewAt({ x: 250, y: 100 });
  expect(view.headWidth).toBe(40);
  expect(view.partAt(41, HEAD_HEIGHT + 1)).toEqual({ part: "cell", row: 5, col: 2 });
  expect(view.x(3)).toBe(90);
  expect(view.y(6)).toBe(HEAD_HEIGHT + 20);
  expect(view.partAt(120, 5)).toMatchObject({ part: "columnHead", col: 3 });
  expect(view.partAt(10, HEAD_HEIGHT + 30)).toMatchObject({ part: "rowHead", row: 6 });
  expect(view.partAt(10, 5).part).toBe("corner");
});

test("an edge between two letters belongs to the column before it", () => {
  const view = viewAt({ x: 0, y: 0 });
  expect(view.partAt(138, 5)).toMatchObject({ part: "columnEdge", col: 0 });
  expect(view.partAt(142, 5)).toMatchObject({ part: "columnEdge", col: 0 });
  expect(view.partAt(10, HEAD_HEIGHT + 21)).toMatchObject({ part: "rowEdge", row: 0 });
});

test("frozen rows and columns stay, and the others scroll behind them", () => {
  const view = viewAt({ x: 100, y: 40 }, { rows: 1, cols: 1 });
  expect(view.panes().map(({ cols, rows: shown }) => [cols, shown])).toEqual([
    [{ first: 0, last: 0 }, { first: 0, last: 0 }],
    [{ first: 2, last: 5 }, { first: 0, last: 0 }],
    [{ first: 0, last: 0 }, { first: 3, last: 11 }],
    [{ first: 2, last: 5 }, { first: 3, last: 11 }],
  ]);
  expect(view.partAt(50, HEAD_HEIGHT + 5)).toEqual({ part: "cell", row: 0, col: 0 });
  expect(view.partAt(145, HEAD_HEIGHT + 25)).toEqual({ part: "cell", row: 3, col: 2 });
});

test("scrolling brings a cell into the view with the shortest way", () => {
  const view = viewAt({ x: 200, y: 100 });
  expect(view.scrollFor(6, 3)).toEqual({ x: 200, y: 100 });
  expect(view.scrollFor(0, 0)).toEqual({ x: 0, y: 0 });
  expect(view.scrollFor(20, 9)).toEqual({ x: 500, y: 220 });
  expect(viewAt({ x: 200, y: 100 }, { rows: 1, cols: 1 }).scrollFor(0, 0)).toEqual({ x: 200, y: 100 });
});
