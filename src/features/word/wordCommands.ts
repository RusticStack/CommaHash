import type { NativeWordStyle } from "commahash-native";
import {
  chain,
  selectAll,
  setCellSelection,
  setNode,
  setNodeAttribute,
  setNodeSelection,
  setTextSelection,
  type RichCommand,
  type RichEditorSession,
  type RichNodeJSON,
  type RichSelectionJSON,
} from "nsh/base";
import { cellsBetween, paragraphsIn, sizeOf, type PlacedNode } from "./docWalk";
import { styleOf, type WordStyles } from "./wordLook";
import type { WordParagraphAttrs } from "./wordSchema";

/** Half an inch, what one press of the indent buttons moves a paragraph by. */
const INDENT_STEP = 36;

function selectedParagraphs(session: RichEditorSession): PlacedNode[] {
  const { doc, selection } = session;
  const { type, anchor = 0, head = anchor } = selection;
  if (type === "all") return paragraphsIn(doc, 0, Number.POSITIVE_INFINITY);
  if (type === "cell") {
    const { node: table, pos } = session.findParentNode("table", anchor) as { node: RichNodeJSON; pos: number };
    return cellsBetween(table, pos, anchor, head).flatMap(({ node, from, to }) => paragraphsIn(node, from, to, from));
  }
  // A picture is in a paragraph; what stands between two of them is in none.
  if (type === "node") return paragraphsIn(doc, anchor, anchor + sizeOf(session.nodeAt(anchor)!));
  if (type !== "text") return [];
  const [start, end] = anchor < head ? [anchor, head] : [head, anchor];
  // A caret is in the paragraph around it.
  return paragraphsIn(doc, start === end ? start - 0.5 : start, start === end ? end + 0.5 : end);
}

/** Selects what a selection was, after steps that moved the caret. */
function reselect({ type, anchor = 0, head }: RichSelectionJSON): RichCommand {
  if (type === "all") return selectAll();
  if (type === "cell") return setCellSelection({ anchorCell: anchor, headCell: head });
  if (type === "node") return setNodeSelection(anchor);
  return setTextSelection(anchor, head);
}

/** Sets what every selected paragraph says itself, over its style. One step to undo. */
export function setParagraphs(session: RichEditorSession, attrs: (paragraph: RichNodeJSON) => WordParagraphAttrs): boolean {
  const steps = selectedParagraphs(session).flatMap(({ node, from }) =>
    Object.entries(attrs(node)).map(([name, value]) => setNodeAttribute(from, name, value)),
  );
  return steps.length > 0 && session.run(chain(steps));
}

/**
 * Gives the selected paragraphs a style of the document. Each keeps what else it says, above all `src`, by which
 * saving finds its paragraph in the file.
 */
export function applyStyle(session: RichEditorSession, style: NativeWordStyle): boolean {
  const level = style.headingLevel;
  const isHeading = level >= 1 && level <= 6;
  const type = isHeading ? "heading" : "paragraph";
  const styleId = style.id || null;
  // From the last to the first: turning a list's line into a heading moves what is after it.
  const steps = selectedParagraphs(session)
    .reverse()
    .flatMap(({ node, from }): RichCommand[] => {
      if (node.type !== type) return [setTextSelection(from + 1), setNode(type, { styleId, ...(isHeading && { level }) })];
      return [setNodeAttribute(from, "styleId", styleId), ...(isHeading ? [setNodeAttribute(from, "level", level)] : [])];
    });
  return steps.length > 0 && session.run(chain([...steps, reselect(session.selection)]));
}

/** Moves the selected paragraphs in (1) or out (-1) by a step, never past the margin. */
export function indentParagraphs(session: RichEditorSession, styles: WordStyles, direction: 1 | -1): boolean {
  return setParagraphs(session, (paragraph) => {
    const own = (paragraph.attrs as WordParagraphAttrs | undefined)?.indentLeft;
    return { indentLeft: Math.max(0, (own ?? styleOf(styles, paragraph).indentLeft) + direction * INDENT_STEP) };
  });
}
