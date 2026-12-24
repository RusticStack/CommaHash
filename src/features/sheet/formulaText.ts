import type { NativeFormulaFunction } from "commahash-native";
import { rangeName, type CellRange } from "./sheetGeometry";

export const isFormula = (text: string): boolean => text.startsWith("=");

/** Whether a place in a formula is inside a text of it: `="a|b"`. */
const isInText = (formula: string, caret: number): boolean => formula.slice(0, caret).split('"').length % 2 === 0;

/** Whether a cell can be named at the caret: after the `=`, an operator, a bracket or a separator. */
export function takesReference(text: string, caret: number): boolean {
  return isFormula(text) && /[=(,;:+\-*/^&<>\s]$/.test(text.slice(0, caret)) && !isInText(text, caret);
}

/** A sheet as formulas name it, with quotes when it needs them. */
export function sheetReference(name: string): string {
  const isPlain = /^[\p{L}_][\p{L}\d_.]*$/u.test(name) && !/^([a-z]{1,3}\d+|r\d*c?\d*|c\d*)$/i.test(name);
  return `${isPlain ? name : `'${name.replaceAll("'", "''")}'`}!`;
}

/** Cells as a formula names them, on another sheet with its name in front. */
export function cellReference(range: CellRange, otherSheet: string | null): string {
  return (otherSheet === null ? "" : sheetReference(otherSheet)) + rangeName(range);
}

/** The name of a function that is being typed at the caret. */
export function typedName(text: string, caret: number): { start: number; name: string } | null {
  if (!isFormula(text) || isInText(text, caret) || /^[\w.(]/.test(text.slice(caret))) return null;
  const name = /(?:^|[^\w.!'$])([a-z][a-z0-9.]*)$/i.exec(text.slice(1, caret))?.[1];
  return name ? { start: caret - name.length, name } : null;
}

/** The functions whose name starts with what is typed, the shortest names first. */
export function suggestedFunctions(all: NativeFormulaFunction[], typed: string, count = 8): NativeFormulaFunction[] {
  const start = typed.toUpperCase();
  return all
    .filter(({ name }) => name.startsWith(start))
    .sort((a, b) => Number(!a.purpose) - Number(!b.purpose) || a.name.length - b.name.length || a.name.localeCompare(b.name))
    .slice(0, count);
}

/** The function whose arguments the caret is in, and which one of them. */
export function callAround(text: string, caret: number): { name: string; argument: number } | null {
  if (!isFormula(text)) return null;
  const open: { name: string; argument: number }[] = [];
  let isQuoted = false;
  for (let i = 1; i < caret; i++) {
    const letter = text[i];
    if (letter === '"') isQuoted = !isQuoted;
    else if (isQuoted) continue;
    else if (letter === "(") open.push({ name: /[\w.]*$/.exec(text.slice(0, i))![0].toUpperCase(), argument: 0 });
    else if (letter === ")") open.pop();
    else if (letter === "," && open.length > 0) open[open.length - 1].argument++;
  }
  return open.findLast(({ name }) => name !== "") ?? null;
}

/** The next way to fix a reference in place when formulas are copied: A1, $A$1, A$1, $A1. */
export function nextFixed(reference: string): string {
  // The name of a sheet can look like a cell: Sheet2!A1.
  const start = reference.lastIndexOf("!") + 1;
  const cells = reference.slice(start);
  const fixed = cells.replace(/(\$?)([a-z]{1,3})(\$?)(\d+)/gi, (_, fixedCol: string, col: string, fixedRow: string, row: string) => {
    if (!fixedCol && !fixedRow) return `$${col}$${row}`;
    if (fixedCol && fixedRow) return `${col}$${row}`;
    return fixedRow ? `$${col}${row}` : `${col}${row}`;
  });
  return reference.slice(0, start) + fixed;
}

/** Closes the brackets the user left open, as spreadsheets do. */
export function closeBrackets(text: string): string {
  if (!isFormula(text)) return text;
  let open = 0;
  let isQuoted = false;
  for (const letter of text) {
    if (letter === '"') isQuoted = !isQuoted;
    else if (!isQuoted && letter === "(") open++;
    else if (!isQuoted && letter === ")") open--;
  }
  return isQuoted || open <= 0 ? text : text + ")".repeat(open);
}
