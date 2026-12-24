import { computed } from "nsh";
import { expect, test } from "nsh/test";
import { OpenSheet } from "./openSheet";
import { autoSum, hasHeader, mergeCells, regionAround, sortTable, withDecimals } from "./sheetCommands";
import { parseRange, rangeName } from "./sheetGeometry";

async function sheetOf(rows: string[][]): Promise<OpenSheet> {
  const open = await OpenSheet.blank();
  open.change((book, sheet) =>
    book.setCells(sheet, rows.flatMap((cells, row) => cells.map((input, col) => ({ row, col, input })))),
  );
  return open;
}
const textsOf = (open: OpenSheet, name: string) => {
  const { rowStart, rowEnd, colStart, colEnd } = parseRange(name)!;
  return open.book.window(open.sheetId(), rowStart, rowEnd - rowStart + 1, colStart, colEnd - colStart + 1).texts;
};
const select = (open: OpenSheet, name: string) => {
  const range = parseRange(name)!;
  open.select({ row: range.rowStart, col: range.colStart }, { row: range.rowEnd, col: range.colEnd });
};
const selected = (open: OpenSheet) => rangeName(open.selection().range);

test("a number format gets more and fewer decimals in each of its parts", () => {
  expect(withDecimals("#,##0.00", 1)).toBe("#,##0.000");
  expect(withDecimals("#,##0.0", -1)).toBe("#,##0");
  expect(withDecimals("0%", 1)).toBe("0.0%");
  expect(withDecimals("#,##0.00 €", -1)).toBe("#,##0.0 €");
  expect(withDecimals("#,##0.00;(#,##0.00)", 1)).toBe("#,##0.000;(#,##0.000)");
  expect(withDecimals("general", 1)).toBe("0.0");
  expect(withDecimals("dd/mm/yyyy", 1)).toBeNull();
  expect(withDecimals("@", 1)).toBeNull();
});

test("sorting takes the table around the cell and leaves its header on top", async () => {
  const open = await sheetOf([["Name", "Age"], ["Rui", "41"], ["Ana", "29"], ["Bea", "35"], [""], ["Notes"]]);
  select(open, "B3");
  expect(rangeName(regionAround(open, { row: 2, col: 1 }))).toBe("A1:B4");
  expect(hasHeader(open, parseRange("A1:B4")!)).toBe(true);
  sortTable(open, true);
  expect(textsOf(open, "A1:B4")).toEqual([["Name", "Age"], ["Ana", "29"], ["Bea", "35"], ["Rui", "41"]]);
  expect(textsOf(open, "A6:A6")).toEqual([["Notes"]]);
  open.undo();
  expect(textsOf(open, "A2:B2")).toEqual([["Rui", "41"]]);
  open.dispose();
});

test("AutoSum takes the numbers above, and puts sums below selected columns", async () => {
  const open = await sheetOf([["1", "10"], ["2", "20"], ["3", "30"]]);
  select(open, "A4");
  autoSum(open);
  expect(open.draft()?.text).toBe("=SUM(A1:A3");
  open.commit();
  expect(textsOf(open, "A4:A4")).toEqual([["6"]]);
  open.undo();
  select(open, "A1:B3");
  autoSum(open, "AVERAGE");
  expect(textsOf(open, "A4:B4")).toEqual([["2", "20"]]);
  expect(selected(open)).toBe("A4:B4");
  open.dispose();
});

test("AutoSum of a part of a column goes under the filled cells, and over nothing", async () => {
  const open = await sheetOf([["1"], ["2"], ["3"], ["4"]]);
  select(open, "A1:A2");
  autoSum(open);
  expect(textsOf(open, "A1:A5")).toEqual([["1"], ["2"], ["3"], ["4"], ["3"]]);
  expect(selected(open)).toBe("A5");
  // Empty cells below the table have nothing to add up.
  select(open, "C10:C12");
  autoSum(open);
  expect(open.draft()?.text).toBe("=SUM(");
  open.dispose();
});

test("a formula typed for all selected cells names other cells in each of them", async () => {
  const open = await sheetOf([["1", ""], ["2", ""], ["3", ""]]);
  select(open, "B1:B3");
  open.edit("cell", "=A1*$A$2");
  open.commit(true);
  expect(textsOf(open, "B1:B3")).toEqual([["2"], ["4"], ["6"]]);
  open.undo();
  expect(textsOf(open, "B1:B3")).toEqual([[""], [""], [""]]);
  open.selectRange(parseRange("A1:XFD1048576")!);
  open.edit("cell", "x");
  expect(open.commit(true)).toBe(false);
  open.dispose();
});

test("one undo takes a merged cell apart", async () => {
  const open = await sheetOf([["a", "b"]]);
  select(open, "A1:B1");
  mergeCells(open);
  expect(open.merged()).toEqual([parseRange("A1:B1")]);
  expect(open.activeCell().align).toBe("center");
  open.undo();
  expect(open.merged()).toEqual([]);
  expect(textsOf(open, "A1:B1")).toEqual([["a", "b"]]);
  open.dispose();
});

test("scrolling and zooming leave the selection alone, and the view at its cells", async () => {
  const open = await OpenSheet.blank();
  let changes = 0;
  const watched = computed(() => {
    changes++;
    return open.selection();
  });
  watched();
  open.scrollTo(0, open.rows().startOf(100));
  open.zoomBy(1);
  expect(open.zoom()).toBe(1.1);
  expect(open.scroll()).toEqual({ x: 0, y: open.rows().startOf(100) });
  watched();
  expect(changes).toBe(1);
  open.dispose();
});

test("undo on a hidden sheet does not show it", async () => {
  const open = await sheetOf([["1"]]);
  const first = open.sheetId();
  const other = open.change((book) => book.addSheet("Data"))!;
  open.change((book) => book.setSheetHidden(other, true));
  open.goTo({ sheet: other, range: parseRange("C3")! });
  expect(open.sheetId()).toBe(first);
  expect(selected(open)).toBe("A1");
  open.dispose();
});

test("the selection moves to the end of filled cells, over merged ones, and through a selected block", async () => {
  const open = await sheetOf([["a", "b", "c"], ["d"], ["e"], [""], ["f"]]);
  open.move(0, 1, { toEnd: true });
  expect(selected(open)).toBe("C1");
  select(open, "A1");
  open.move(1, 0, { toEnd: true });
  expect(selected(open)).toBe("A3");
  open.move(1, 0, { toEnd: true });
  expect(selected(open)).toBe("A5");
  open.move(1, 0, { toEnd: true });
  expect(selected(open)).toBe("A1048576");

  open.change((book, sheet) => book.merge(sheet, parseRange("B2:C3")!));
  select(open, "B1");
  open.move(1, 0);
  expect(selected(open)).toBe("B2:C3");
  open.move(1, 0);
  expect(selected(open)).toBe("B4");

  select(open, "D1:E2");
  const passed = [];
  for (let i = 0; i < 4; i++) {
    const { row, col } = open.selection().active;
    passed.push(rangeName({ rowStart: row, rowEnd: row, colStart: col, colEnd: col }));
    open.next(0, 1);
  }
  expect(passed).toEqual(["D1", "E1", "D2", "E2"]);
  expect(selected(open)).toBe("D1:E2");
  open.dispose();
});

test("Return after a row filled with Tab goes on under its first cell", async () => {
  const open = await OpenSheet.blank();
  select(open, "B2");
  open.next(0, 1);
  open.next(0, 1);
  open.next(1, 0);
  expect(selected(open)).toBe("B3");
  open.dispose();
});

test("pointing at cells names them in the formula, on another sheet too", async () => {
  const open = await sheetOf([["2"], ["3"]]);
  const first = open.sheetId();
  const other = open.change((book) => book.addSheet("My data"))!;
  open.change((book) => book.setCell(other, 0, 0, "10"));
  select(open, "B1");
  open.edit("cell", "=");
  open.caret.set(1);
  open.movePoint(0, -1);
  expect(open.draft()?.text).toBe("=A1");
  open.movePoint(1, 0);
  expect(open.draft()?.text).toBe("=A2");
  expect(open.canPoint()).toBe(true);
  open.type("=A2*");
  open.showSheet(other);
  open.point({ row: 0, col: 0 });
  expect(open.draft()?.text).toBe("=A2*'My data'!A1");
  open.commit();
  expect(open.sheetId()).toBe(first);
  expect(textsOf(open, "B1:B1")).toEqual([["30"]]);
  open.dispose();
});
