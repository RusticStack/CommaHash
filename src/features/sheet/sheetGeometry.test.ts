import { expect, test } from "nsh/test";
import { COL_COUNT, columnName, growOverMerged, parseRange, rangeName, rangeOf, scrollAtZoom, SheetAxis } from "./sheetGeometry";

const axis = new SheetAxis(
  {
    usual: 20,
    spans: [
      { first: 2, last: 3, size: 50 },
      { first: 5, last: 6, size: 0 },
      { first: 7, last: 7, size: 10 },
    ],
  },
  1,
);

test("starts and sizes add up, column after column", () => {
  let start = 0;
  for (let i = 0; i < 40; i++) {
    expect(axis.startOf(i)).toBe(start);
    start += axis.sizeOf(i);
    expect(axis.endOf(i)).toBe(start);
  }
  expect([0, 2, 4, 5, 7, 8].map((i) => axis.sizeOf(i))).toEqual([20, 50, 20, 0, 10, 20]);
});

test("every place belongs to the column that is drawn there, never to a hidden one", () => {
  for (let place = 0; place < 400; place++) {
    const i = axis.at(place);
    expect(axis.startOf(i) <= place && place < axis.endOf(i)).toBe(true);
  }
  expect(axis.at(-5)).toBe(0);
  expect(axis.at(160)).toBe(7);
});

test("sizes follow the zoom in whole points, so nothing drifts far down a sheet", () => {
  const zoomed = new SheetAxis({ usual: 21, spans: [{ first: 1, last: 1, size: 33 }] }, 1.25);
  expect(zoomed.sizeOf(0)).toBe(26);
  expect(zoomed.sizeOf(1)).toBe(41);
  expect(zoomed.startOf(100_000)).toBe(99_999 * 26 + 41);
  expect(zoomed.at(zoomed.startOf(100_000))).toBe(100_000);
});

test("steps go over hidden columns and stop at the edges", () => {
  expect(axis.step(4, 1, 20)).toBe(7);
  expect(axis.step(7, -1, 20)).toBe(4);
  expect(axis.step(0, -1, 20)).toBe(0);
  expect(axis.step(19, 1, 20)).toBe(19);
  expect(axis.range(45, 200, 10, 1)).toEqual({ first: 1, last: 9 });
});

test("hidden columns up to the edge of the sheet are passed at once", () => {
  const hidden = new SheetAxis({ usual: 20, spans: [{ first: 1, last: 1, size: 0 }, { first: 4, last: COL_COUNT - 1, size: 0 }] }, 1);
  expect(hidden.shown({ first: 0, last: COL_COUNT - 1 })).toEqual([0, 2, 3]);
  expect(hidden.step(3, 1, COL_COUNT)).toBe(3);
  expect(hidden.step(2, -1, COL_COUNT)).toBe(0);
});

test("the view starts at the same cell after zooming", () => {
  const sizes = { usual: 21, spans: [{ first: 3, last: 3, size: 100 }] };
  const scroll = new SheetAxis(sizes, 1).startOf(5000) - new SheetAxis(sizes, 1).startOf(2);
  const zoomed = scrollAtZoom(sizes, 2, scroll, 1, 1.3);
  const after = new SheetAxis(sizes, 1.3);
  expect(zoomed).toBe(after.startOf(5000) - after.startOf(2));
  expect(scrollAtZoom(sizes, 2, zoomed, 1.3, 1)).toBe(scroll);
  expect(scrollAtZoom(sizes, 0, 0, 1, 2)).toBe(0);
});

test("cells are named and found as in every spreadsheet", () => {
  expect([0, 25, 26, 701, 702, 16383].map(columnName)).toEqual(["A", "Z", "AA", "ZZ", "AAA", "XFD"]);
  expect(rangeName(rangeOf({ row: 8, col: 3 }, { row: 1, col: 1 }))).toBe("B2:D9");
  expect(rangeName(parseRange(" $b$2 ")!)).toBe("B2");
  expect(rangeName(parseRange("d9:B2")!)).toBe("B2:D9");
  for (const wrong of ["", "B", "B0", "2", "XFE1", "A1048577", "A1:B2:C3", "A1:", "sum(A1)"]) expect(parseRange(wrong)).toBe(null);
});

test("a selection takes in the whole of every merged cell it touches", () => {
  const merged = [rangeOf({ row: 1, col: 1 }, { row: 2, col: 2 }), rangeOf({ row: 2, col: 3 }, { row: 5, col: 3 })];
  // The first makes it reach the second.
  const range = rangeOf({ row: 0, col: 2 }, { row: 1, col: 3 });
  expect(growOverMerged(range, merged)).toEqual({ rowStart: 0, colStart: 1, rowEnd: 5, colEnd: 3 });
  expect(growOverMerged(rangeOf({ row: 9, col: 9 }, { row: 9, col: 9 }), merged)).toEqual(rangeOf({ row: 9, col: 9 }, { row: 9, col: 9 }));
});
