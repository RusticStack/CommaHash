import type { RichNodeJSON } from "nsh/base";

const HOLDS_TEXT = new Set(["paragraph", "heading", "codeBlock"]);

/** How many positions a node takes in the document. */
export function sizeOf(node: RichNodeJSON): number {
  if (node.type === "text") return node.text?.length ?? 0;
  // Without content it is a leaf (an image, a break), which counts one, or a line of text that is empty.
  if (!node.content) return HOLDS_TEXT.has(node.type) ? 2 : 1;
  return node.content.reduce((sum, child) => sum + sizeOf(child), 2);
}

export interface PlacedNode {
  node: RichNodeJSON;
  from: number;
  to: number;
}

/** The paragraphs and headings that a range of the document touches, wherever they are (a list, a table). */
export function paragraphsIn(doc: RichNodeJSON, start: number, end: number): PlacedNode[] {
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
  visit(doc, -1);
  return found;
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
