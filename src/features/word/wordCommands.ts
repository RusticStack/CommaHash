import type { NativeWordStyle } from "commahash-native";
import {
  chain,
  setNode,
  setNodeAttribute,
  setTextSelection,
  type RichCommand,
  type RichEditorSession,
} from "nsh/base";
import { paragraphsIn, type PlacedNode } from "./docWalk";
import type { WordParagraphAttrs } from "./wordSchema";

/** Half an inch, what one press of the indent buttons moves a paragraph by. */
const INDENT_STEP = 36;

function selectedParagraphs(session: RichEditorSession): PlacedNode[] {
  const { doc, selection } = session;
  const { anchor, head } = selection as { anchor?: number; head?: number };
  if (anchor === undefined || head === undefined) return paragraphsIn(doc, 0, Number.POSITIVE_INFINITY);
  const [start, end] = anchor < head ? [anchor, head] : [head, anchor];
  // A caret is in the paragraph around it.
  return paragraphsIn(doc, start === end ? start - 0.5 : start, start === end ? end + 0.5 : end);
}

/** Sets what every selected paragraph says itself, over its style. One step to undo. */
export function setParagraphs(
  session: RichEditorSession,
  attrs: (current: WordParagraphAttrs) => WordParagraphAttrs,
): boolean {
  const steps = selectedParagraphs(session).flatMap(({ node, from }) =>
    Object.entries(attrs((node.attrs ?? {}) as WordParagraphAttrs)).map(([name, value]) =>
      setNodeAttribute(from, name, value),
    ),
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
  if (steps.length === 0) return false;
  const { anchor, head } = session.selection as { anchor?: number; head?: number };
  return session.run(chain(anchor === undefined ? steps : [...steps, setTextSelection(anchor, head)]));
}

/** Moves the selected paragraphs in (1) or out (-1) by a step, never past the margin. */
export function indentParagraphs(session: RichEditorSession, direction: 1 | -1): boolean {
  return setParagraphs(session, ({ indentLeft }) => ({
    indentLeft: Math.max(0, (indentLeft ?? 0) + direction * INDENT_STEP),
  }));
}
