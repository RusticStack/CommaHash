import type { NativeWordStyle } from "commahash-native";
import type { RichDecoration, RichNodeJSON } from "nsh/base";
import type { WordParagraphAttrs } from "./wordSchema";

/** Points of the screen (1/96 inch) in a point of print (1/72 inch), at 100%. */
export const SCREEN_PER_PRINT = 96 / 72;

/** The styles of a document, by what a paragraph names. */
export interface WordStyles {
  base: NativeWordStyle;
  byId: Map<string, NativeWordStyle>;
  headings: Map<number, NativeWordStyle>;
}

export function indexStyles(styles: NativeWordStyle[]): WordStyles {
  const byId = new Map<string, NativeWordStyle>();
  const headings = new Map<number, NativeWordStyle>();
  for (const style of styles) {
    if (style.kind === "character") continue;
    if (style.id) byId.set(style.id, style);
    if (style.headingLevel > 0 && !headings.has(style.headingLevel)) headings.set(style.headingLevel, style);
  }
  return { base: styles[0], byId, headings };
}

/** The style a paragraph has: the one it names, a heading's own, else the document's normal text. */
export function styleOf(styles: WordStyles, node: RichNodeJSON): NativeWordStyle {
  const { styleId, level } = (node.attrs ?? {}) as WordParagraphAttrs & { level?: number };
  return (
    (styleId ? styles.byId.get(styleId) : undefined) ??
    (node.type === "heading" ? styles.headings.get(level ?? 1) : undefined) ??
    styles.base
  );
}

const LISTS = new Set(["bulletList", "orderedList", "taskList"]);
/** What a list's marker needs before the text. */
const MARKER_ROOM = 24;

/** Where the text of a list starts: what its first line says, or half an inch for one just made. */
function listLook(styles: WordStyles, list: RichNodeJSON): number {
  const line = list.content?.[0]?.content?.[0];
  const own = line && paragraphLook(styles, line).marginLeft;
  return own || 36 * SCREEN_PER_PRINT;
}

/** How a paragraph looks on the page, in points of the screen. */
export interface ParagraphLook {
  fontFamily: string;
  fontSize: number;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  color: string | null;
  textAlign: string;
  /** Times the size of the text. */
  lineHeight: number;
  marginTop: number;
  marginBottom: number;
  marginLeft: number;
  textIndent: number;
}

const rounded = (value: number) => Math.round(value * 100) / 100;

/** What its style says, and over it what the paragraph itself sets. */
export function paragraphLook(styles: WordStyles, node: RichNodeJSON): ParagraphLook {
  const style = styleOf(styles, node);
  const own = (node.attrs ?? {}) as WordParagraphAttrs;
  const scaled = (points: number) => rounded(points * SCREEN_PER_PRINT);
  return {
    fontFamily: style.fontFamily,
    fontSize: scaled(style.fontSizePt),
    bold: style.bold,
    italic: style.italic,
    underline: style.underline,
    color: style.color ?? null,
    textAlign: own.textAlign ?? style.textAlign,
    // A font's own line is about a fifth more than its size.
    lineHeight: rounded(1.2 * (own.lineHeight ?? style.lineHeight)),
    marginTop: scaled(own.spaceBefore ?? style.spaceBefore),
    marginBottom: scaled(own.spaceAfter ?? style.spaceAfter),
    marginLeft: scaled(own.indentLeft ?? style.indentLeft),
    // Negative when the first line hangs out to the left of the others.
    textIndent: scaled(own.indentFirst ?? style.indentFirst),
  };
}

/** A value of the document in a class: `_` stands for a space there, and brackets would end it. */
function classValue(prefix: string, value: string | null | undefined): string[] {
  if (!value || /[[\]\\]/.test(value)) return [];
  return [`${prefix}${value.trim().replace(/_/g, "\\_").replace(/\s+/g, "_")}]`];
}

const ALIGN_CLASS: Record<string, string> = {
  left: "text-left",
  center: "text-center",
  right: "text-right",
  justify: "text-justify",
};

/**
 * The look as classes: the editor reads a decoration's `class` and leaves its `style` out (NSH 0.9.0), though its
 * types name both. No platform hangs a first line out, so such a paragraph lies whole where its other lines do.
 */
function paragraphClasses(look: ParagraphLook, room: number): string {
  return [
    ...classValue("font-[family-name:", look.fontFamily),
    `text-[length:${look.fontSize}px]`,
    `leading-[${look.lineHeight}]`,
    look.bold ? "font-bold" : "font-normal",
    ...(look.italic ? ["italic"] : []),
    ...(look.underline ? ["underline"] : []),
    ...classValue("text-[color:", look.color),
    ALIGN_CLASS[look.textAlign] ?? "text-left",
    `mt-[${rounded(look.marginTop + room)}px]`,
    `mb-[${look.marginBottom}px]`,
    `ml-[${look.marginLeft}px]`,
    ...(look.textIndent > 0 ? [`indent-[${look.textIndent}px]`] : []),
  ].join(" ");
}

/** A size as a mark has it (`18pt`, `14px`), in points of the screen at 100%. */
export function screenSize(size: unknown): number | null {
  const [, value, unit] = /^\s*(\d+(?:\.\d+)?)\s*(pt|px)?\s*$/.exec(String(size ?? "")) ?? [];
  if (!value) return null;
  return Number(value) * (unit === "pt" ? SCREEN_PER_PRINT : 1);
}

/** What a run of text sets itself: the editor draws no font, size or color of a mark on its own. */
function runClasses(node: RichNodeJSON, paragraphSize: number): string {
  const classes: string[] = [];
  let size: number | null = null;
  let isRaised = false;
  for (const mark of node.marks ?? []) {
    const attrs = (mark.attrs ?? {}) as Record<string, string | null>;
    if (mark.type === "textStyle") {
      classes.push(
        ...classValue("font-[family-name:", attrs.fontFamily),
        ...classValue("text-[color:", attrs.color),
        ...classValue("bg-[", attrs.backgroundColor),
      );
      size = screenSize(attrs.fontSize) ?? size;
    }
    if (mark.type === "highlight") classes.push(...classValue("bg-[", attrs.color ?? "#ffff00"));
    if (mark.type === "subscript" || mark.type === "superscript") isRaised = true;
  }
  if (isRaised) size = (size ?? paragraphSize) * 0.65;
  if (size) classes.push(`text-[length:${rounded(size)}px]`);
  return classes.join(" ");
}

/**
 * The look of every paragraph of the document, wherever it is (in the text, a list or a table), and of the runs with
 * one of their own. Between two paragraphs lies the larger of the space below the one and above the other, as Word
 * and the PDF have it. `rooms` is what to add above the blocks that start a page, by where they are.
 */
export function wordDecorations(
  doc: RichNodeJSON,
  styles: WordStyles,
  rooms: ReadonlyMap<number, number> = new Map(),
): RichDecoration[] {
  const paragraphs: { from: number; to: number; look: ParagraphLook }[] = [];
  const drawn: RichDecoration[] = [];
  // Gives back the position after the node, which starts at `at`.
  const visit = (node: RichNodeJSON, at: number, textSize: number, listIndent: number | null = null): number => {
    if (node.type === "text") {
      const to = at + (node.text?.length ?? 0);
      const own = runClasses(node, textSize);
      if (own) drawn.push({ from: at, to, kind: "inline", attrs: { class: own } });
      return to;
    }
    const isParagraph = node.type === "paragraph" || node.type === "heading";
    // Without content it is a leaf (an image, a break), which counts one, or a line of text that is empty.
    if (!node.content && !isParagraph && node.type !== "codeBlock") return at + 1;
    const look = isParagraph ? paragraphLook(styles, node) : null;
    // The marker stands in the list's own indent, and its lines have none on top of that.
    if (look && listIndent !== null) look.marginLeft = look.textIndent = 0;
    const isList = LISTS.has(node.type);
    const indent = isList ? listLook(styles, node) : null;
    let next = at + 1;
    let below = 0;
    for (const child of node.content ?? []) {
      const from = next;
      next = visit(child, next, look?.fontSize ?? textSize, node.type === "tableCell" ? null : (indent ?? listIndent));
      const last = paragraphs[paragraphs.length - 1];
      if ((child.type !== "paragraph" && child.type !== "heading") || last?.from !== from) {
        below = 0;
        continue;
      }
      last.look.marginTop = Math.max(0, rounded(last.look.marginTop - below));
      below = last.look.marginBottom;
    }
    if (look) paragraphs.push({ from: at, to: next + 1, look });
    const room = look ? 0 : (rooms.get(at) ?? 0);
    const own = [
      ...(room ? [`mt-[${rounded(room)}px]`] : []),
      ...(indent === null ? [] : [`pl-[${rounded(Math.max(MARKER_ROOM, indent - (listIndent ?? 0)))}px]`]),
    ];
    if (own.length) drawn.push({ from: at, to: next + 1, kind: "node", attrs: { class: own.join(" ") } });
    return next + 1;
  };
  visit(doc, -1, 0);
  for (const { from, to, look } of paragraphs) {
    drawn.push({ from, to, kind: "node", attrs: { class: paragraphClasses(look, rooms.get(from) ?? 0) } });
  }
  return drawn;
}
