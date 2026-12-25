import type { NativeWordStyle } from "commahash-native";
import type { RichDecoration, RichNodeJSON } from "nsh/base";
import { isLeaf, paragraphsIn } from "./docWalk";
import type { WordParagraphAttrs } from "./wordSchema";

/** Points of the screen (1/96 inch) in a point of print (1/72 inch), at 100%. */
export const SCREEN_PER_PRINT = 96 / 72;

/** The styles of a document, by what a paragraph names. */
export interface WordStyles {
  base: NativeWordStyle;
  byId: Map<string, NativeWordStyle>;
  headings: Map<number, NativeWordStyle>;
  /** How text without a style is set in the cells of a table, by the style of the table. */
  tables: Map<string, NativeWordStyle>;
  /** What saving gives a list and a table made here. */
  newList?: NativeWordStyle;
  newTable?: NativeWordStyle;
}

export function indexStyles(styles: NativeWordStyle[]): WordStyles {
  const byId = new Map<string, NativeWordStyle>();
  const headings = new Map<number, NativeWordStyle>();
  const tables = new Map<string, NativeWordStyle>();
  const named = (kind: string, name: string) => styles.find((style) => style.kind === kind && style.name.toLowerCase() === name);
  for (const style of styles) {
    if (style.kind === "table") tables.set(style.id, style);
    if (style.kind === "character" || style.kind === "table") continue;
    if (style.id) byId.set(style.id, style);
    if (style.headingLevel > 0 && !headings.has(style.headingLevel)) headings.set(style.headingLevel, style);
  }
  return { base: styles[0], byId, headings, tables, newList: named("paragraph", "list paragraph"), newTable: named("table", "table grid") };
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
export function paragraphLook(styles: WordStyles, node: RichNodeJSON, style = styleOf(styles, node)): ParagraphLook {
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

/** How wide a letter is, in the size of its text, where nothing can be measured. */
function letterWidth(c: string): number {
  if (c === " ") return 0.23;
  if (/[\u1100-\uffef]/.test(c)) return 1;
  if (/[il.,;:'|!jtfr()[\]\-/]/.test(c)) return 0.3;
  if (/[mwMW@%]/.test(c)) return 0.82;
  return /[A-ZÀ-Þ&]/.test(c) ? 0.6 : 0.5;
}

/** About how wide a text is. */
export function roughWidth(text: string, size: number, bold: boolean): number {
  let width = 0;
  for (const c of text) width += letterWidth(c);
  return width * size * (bold ? 1.05 : 1);
}

/** The number in front of a heading: the text keeps this much room for it on the left. */
export interface HeadingMark {
  from: number;
  text: string;
  look: ParagraphLook;
  room: number;
}

/** The numbers of the headings, given in their order. The text of a heading starts in one line, as Word hangs it. */
export function headingMarks(doc: RichNodeJSON, styles: WordStyles, numbers: readonly string[]): HeadingMark[] {
  if (!numbers.some(Boolean)) return [];
  const headings = paragraphsIn(doc, 0, Number.MAX_SAFE_INTEGER).filter(({ node }) => node.type === "heading");
  return headings.flatMap(({ node, from }, index) => {
    const text = numbers[index];
    if (!text) return [];
    const look = paragraphLook(styles, node);
    return [{ from, text, look, room: rounded(roughWidth(text, look.fontSize, true) * 1.1 + look.fontSize * 0.5) }];
  });
}

/** Room that a page adds to a block: above it, or inside it at its top or bottom. */
export interface Room {
  above?: number;
  top?: number;
  bottom?: number;
}

const roomClasses = ({ top, bottom }: Room): string[] => [
  ...(top ? [`pt-[${rounded(top)}px]`] : []),
  ...(bottom ? [`pb-[${rounded(bottom)}px]`] : []),
];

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
 * The look as classes: the editor reads a decoration's `class` and leaves its `style` out (longbridge/nsh#7670), though its
 * types name both. No platform hangs a first line out, so such a paragraph lies whole where its other lines do.
 */
function paragraphClasses(look: ParagraphLook, room: Room, indent: number, isInside: boolean): string {
  const spaces = isInside
    ? ["my-0", ...roomClasses({ top: look.marginTop + (room.top ?? 0), bottom: look.marginBottom + (room.bottom ?? 0) })]
    : [`mt-[${rounded(look.marginTop + (room.above ?? 0))}px]`, ...roomClasses(room), `mb-[${look.marginBottom}px]`];
  return [
    ...classValue("font-[family-name:", look.fontFamily),
    `text-[length:${look.fontSize}px]`,
    `leading-[${look.lineHeight}]`,
    look.bold ? "font-bold" : "font-normal",
    ...(look.italic ? ["italic"] : []),
    ...(look.underline ? ["underline"] : []),
    ...classValue("text-[color:", look.color),
    ALIGN_CLASS[look.textAlign] ?? "text-left",
    ...spaces,
    `ml-[${rounded(look.marginLeft + indent)}px]`,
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

/** What a paragraph is in: the indent of its list, and how its table sets text. */
interface Inside {
  listIndent: number | null;
  table: NativeWordStyle | undefined;
}
const OUTSIDE: Inside = { listIndent: null, table: undefined };

/** What paragraphs follow each other through, as if nothing were there. */
const THROUGH = new Set(["doc", "listItem", "taskItem", ...LISTS]);
const INLINE = new Set(["image", "hardBreak", "docxInline"]);

function tableStyle(styles: WordStyles, table: RichNodeJSON): NativeWordStyle | undefined {
  const { src, styleId } = (table.attrs ?? {}) as { src?: number | null; styleId?: string | null };
  if (styleId) return styles.tables.get(styleId);
  return src == null ? styles.newTable : undefined;
}

/** The style of a paragraph where it is: a table sets text without one, and a new list has its own. */
function styleInside(styles: WordStyles, node: RichNodeJSON, inside: Inside): NativeWordStyle {
  const style = styleOf(styles, node);
  if (style !== styles.base) return style;
  const isNew = (node.attrs as WordParagraphAttrs | undefined)?.src == null;
  if (inside.listIndent !== null && isNew && styles.newList) return styles.newList;
  return inside.table ?? style;
}

/**
 * The look of every paragraph of the document, wherever it is (in the text, a list or a table), and of the runs with
 * one of their own. Between two paragraphs lies the larger of the space below the one and above the other, as Word
 * and the PDF have it. `rooms` is what pages add to the blocks, by where they are, and `indents` what the headings
 * with a number are set in for it.
 *
 * With `spaces` the document's own blocks have no room between them: the space above and below a paragraph is inside it,
 * and is put into `spaces`.
 */
export function wordDecorations(
  doc: RichNodeJSON,
  styles: WordStyles,
  rooms: ReadonlyMap<number, Room> = new Map(),
  indents: ReadonlyMap<number, number> = new Map(),
  spaces?: Map<number, { before: number; after: number }>,
): RichDecoration[] {
  const paragraphs: { from: number; to: number; look: ParagraphLook; isInside: boolean }[] = [];
  const drawn: RichDecoration[] = [];
  /** The paragraph right above, with nothing but the text's own space between the two. */
  let above: { look: ParagraphLook; style: NativeWordStyle } | null = null;
  // Gives back the position after the node, which starts at `at`.
  const visit = (node: RichNodeJSON, at: number, textSize: number, inside: Inside = OUTSIDE, depth = 0): number => {
    const isInside = spaces !== undefined && depth === 1;
    if (node.type === "text") {
      const to = at + (node.text?.length ?? 0);
      const own = runClasses(node, textSize);
      if (own) drawn.push({ from: at, to, kind: "inline", attrs: { class: own } });
      return to;
    }
    const isParagraph = node.type === "paragraph" || node.type === "heading";
    if (isLeaf(node)) {
      if (!INLINE.has(node.type)) above = null;
      return at + 1;
    }
    const style = isParagraph ? styleInside(styles, node, inside) : null;
    const look = style && paragraphLook(styles, node, style);
    if (style && look) {
      // The marker stands in the list's own indent, and its lines have none on top of that.
      if (inside.listIndent !== null) look.marginLeft = look.textIndent = 0;
      if (above && above.style.id === style.id && above.style.kind === style.kind) {
        if (above.style.contextualSpacing) above.look.marginBottom = 0;
        if (style.contextualSpacing) look.marginTop = 0;
      }
      look.marginTop = Math.max(0, rounded(look.marginTop - (above?.look.marginBottom ?? 0)));
      above = { look, style };
      paragraphs.push({ from: at, to: 0, look, isInside });
    } else if (!THROUGH.has(node.type)) above = null;
    const drawnAt = paragraphs.length - 1;
    const indent = LISTS.has(node.type) ? listLook(styles, node) : null;
    let within = inside;
    if (indent !== null) within = { ...inside, listIndent: indent };
    if (node.type === "table") within = { listIndent: null, table: tableStyle(styles, node) };
    let next = at + 1;
    for (const child of node.content ?? []) next = visit(child, next, look?.fontSize ?? textSize, within, depth + 1);
    if (look) paragraphs[drawnAt].to = next + 1;
    else if (!THROUGH.has(node.type)) above = null;
    const room = (look ? undefined : rooms.get(at)) ?? {};
    const own = [
      ...(isInside && !look ? ["my-0"] : []),
      ...(room.above ? [`mt-[${rounded(room.above)}px]`] : []),
      ...roomClasses(room),
      ...(indent === null ? [] : [`pl-[${rounded(Math.max(MARKER_ROOM, indent - (inside.listIndent ?? 0)))}px]`]),
    ];
    if (own.length) drawn.push({ from: at, to: next + 1, kind: "node", attrs: { class: own.join(" ") } });
    return next + 1;
  };
  visit(doc, -1, 0);
  for (const { from, to, look, isInside } of paragraphs) {
    if (isInside) spaces?.set(from, { before: look.marginTop, after: look.marginBottom });
    const classes = paragraphClasses(look, rooms.get(from) ?? {}, indents.get(from) ?? 0, isInside);
    drawn.push({ from, to, kind: "node", attrs: { class: classes } });
  }
  return drawn;
}
