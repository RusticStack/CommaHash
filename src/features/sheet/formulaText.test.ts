import type { NativeFormulaFunction } from "commahash-native";
import { expect, test } from "nsh/test";
import {
  callAround,
  cellReference,
  closeBrackets,
  nextFixed,
  sheetReference,
  suggestedFunctions,
  takesReference,
  typedName,
} from "./formulaText";

const end = (text: string) => text.length;

test("a cell can be named after an operator, a bracket or a separator of a formula", () => {
  for (const text of ["=", "=A1+", "=SUM(", "=SUM(A1,", "=A1 "]) expect(takesReference(text, end(text))).toBe(true);
  for (const text of ["", "a+", "=A1", "=SUM(A1)", '="a+']) expect(takesReference(text, end(text))).toBe(false);
});

test("a sheet is named with quotes when its name needs them", () => {
  expect(sheetReference("Data")).toBe("Data!");
  expect(sheetReference("Vendas de março")).toBe("'Vendas de março'!");
  expect(sheetReference("Año")).toBe("Año!");
  expect(sheetReference("Bob's")).toBe("'Bob''s'!");
  expect(sheetReference("Q1")).toBe("'Q1'!");
  expect(cellReference({ rowStart: 1, colStart: 1, rowEnd: 3, colEnd: 2 }, "Data")).toBe("Data!B2:C4");
});

test("the function being typed is suggested, those with an explanation first", () => {
  expect(typedName("=su", 3)).toEqual({ start: 1, name: "su" });
  expect(typedName("=1+su", 5)).toEqual({ start: 3, name: "su" });
  expect(typedName('="su', 4)).toBeNull();
  expect(typedName("su", 2)).toBeNull();
  const all = ["SUBTOTAL", "SUMIF", "SUM", "SUMXMY2", "AVERAGE"].map(
    (name) => ({ name, arguments: "", purpose: name === "SUMXMY2" ? "" : "Does something" }) as NativeFormulaFunction,
  );
  expect(suggestedFunctions(all, "su").map(({ name }) => name)).toEqual(["SUM", "SUMIF", "SUBTOTAL", "SUMXMY2"]);
});

test("the argument at the caret is known, also in a function inside another one", () => {
  expect(callAround("=IF(A1>2,", 9)).toEqual({ name: "IF", argument: 1 });
  expect(callAround("=IF(SUM(A1,B1", 13)).toEqual({ name: "SUM", argument: 1 });
  expect(callAround("=IF(SUM(A1,B1),", 15)).toEqual({ name: "IF", argument: 1 });
  expect(callAround('=IF("a,b(",', 11)).toEqual({ name: "IF", argument: 1 });
  expect(callAround("=SUM(A1)", 8)).toBeNull();
});

test("F4 goes through the ways to fix a reference", () => {
  const steps = ["A1"];
  for (let i = 0; i < 4; i++) steps.push(nextFixed(steps[i]));
  expect(steps).toEqual(["A1", "$A$1", "A$1", "$A1", "A1"]);
  expect(nextFixed("B2:C4")).toBe("$B$2:$C$4");
  expect(nextFixed("Sheet2!A1")).toBe("Sheet2!$A$1");
  expect(nextFixed("'Q1 A2'!A1:B2")).toBe("'Q1 A2'!$A$1:$B$2");
});

test("brackets left open are closed", () => {
  expect(closeBrackets("=SUM(A1:A3")).toBe("=SUM(A1:A3)");
  expect(closeBrackets("=IF(SUM(A1,2)>1,1,2")).toBe("=IF(SUM(A1,2)>1,1,2)");
  expect(closeBrackets('=LEN("(")')).toBe('=LEN("(")');
  expect(closeBrackets("(a")).toBe("(a");
});
