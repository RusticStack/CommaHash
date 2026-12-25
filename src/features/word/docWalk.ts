import type { RichNodeJSON } from "nsh/base";

/** What can be empty: a line of text, and a row whose cells all go on from the row above. */
const CAN_BE_EMPTY = new Set(["paragraph", "heading", "codeBlock", "tableRow"]);

/** Whether nothing can be in a node (an image, a break). */
export const isLeaf = (node: RichNodeJSON) => !node.content && !CAN_BE_EMPTY.has(node.type);

/** How many positions a node takes in the document. */
export function sizeOf(node: RichNodeJSON): number {
  if (node.type === "text") return node.text?.length ?? 0;
  if (isLeaf(node)) return 1;
  if (!node.content) return 2;
  return node.content.reduce((sum, child) => sum + sizeOf(child), 2);
}

export interface PlacedNode {
  node: RichNodeJSON;
  from: number;
  to: number;
}

/**
 * The paragraphs and headings that a range of the document touches, wherever they are (a list, a table). `at` is where
 * `doc` starts when it is only a part of the document.
 */
export function paragraphsIn(doc: RichNodeJSON, start: number, end: number, at = -1): PlacedNode[] {
  const found: PlacedNode[] = [];
  const visit = (node: RichNodeJSON, from: number) => {
    const to = from + sizeOf(node);
    if (to <= start || from >= end) return;
    if (node.type === "paragraph" || node.type === "heading") {
      found.push({ node, from, to });
      return;
    }
    let next = from + 1;
    for (const child of node.content ?? []) {
      visit(child, next);
      next += sizeOf(child);
    }
  };
  visit(doc, at);
  return found;
}

/** The cells in the rectangle that two cells of a table span. `from` is where the table starts. */
export function cellsBetween(table: RichNodeJSON, from: number, one: number, other: number): PlacedNode[] {
  const cells: (PlacedNode & { top: number; left: number; bottom: number; right: number })[] = [];
  /** The first row that each column is free in again, below the cells so far. */
  const free: number[] = [];
  let rowAt = from + 1;
  (table.content ?? []).forEach((row, top) => {
    let at = rowAt + 1;
    let left = 0;
    for (const node of row.content ?? []) {
      const { colspan, rowspan } = { colspan: 1, rowspan: 1, ...node.attrs } as { colspan: number; rowspan: number };
      while (free[left] > top) left++;
      const cell = { node, from: at, to: at + sizeOf(node), top, left, bottom: top + rowspan, right: left + colspan };
      cells.push(cell);
      while (left < cell.right) free[left++] = cell.bottom;
      at = cell.to;
    }
    rowAt += sizeOf(row);
  });
  const corners = cells.filter((cell) => cell.from === one || cell.from === other);
  const top = Math.min(...corners.map((cell) => cell.top));
  const left = Math.min(...corners.map((cell) => cell.left));
  const bottom = Math.max(...corners.map((cell) => cell.bottom));
  const right = Math.max(...corners.map((cell) => cell.right));
  return cells.filter((cell) => cell.top >= top && cell.top < bottom && cell.left >= left && cell.left < right);
}

/** The pieces of text of the document that nothing comes between, for finding text in it. */
export function textRuns(doc: RichNodeJSON): { from: number; text: string }[] {
  const runs: { from: number; text: string }[] = [];
  const visit = (node: RichNodeJSON, from: number) => {
    let next = from + 1;
    let open: { from: number; text: string } | null = null;
    for (const child of node.content ?? []) {
      if (child.type === "text") {
        if (!open) runs.push((open = { from: next, text: "" }));
        open.text += child.text ?? "";
      } else {
        open = null;
        visit(child, next);
      }
      next += sizeOf(child);
    }
  };
  visit(doc, -1);
  return runs;
}
