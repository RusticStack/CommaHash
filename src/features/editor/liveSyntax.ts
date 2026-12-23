import type { RichDecoration, RichNodeJSON, RichRange } from "nsh/base";
import { resolveCalloutSpec } from "../../lib/obsidian";
import { CALLOUT_LOOK } from "../preview/calloutLook";

/** A line of text of the editor's document. */
export interface TextLine {
  from: number;
  text: string;
  /** A line of a code block. */
  inCode: boolean;
  /** The pieces of code in the line. */
  code: RichRange[];
}

/** Every line of text in the document and where it starts: images and line breaks end one. */
export function textLines(doc: RichNodeJSON): TextLine[] {
  const lines: TextLine[] = [];
  walkDocument(doc, (line) => lines.push(line));
  return lines;
}

/** Tells every line of text, and the bounds of every quotation with its first line. */
function walkDocument(
  doc: RichNodeJSON,
  onLine: (line: TextLine) => void,
  onQuote?: (range: RichRange, firstLine: TextLine | null) => void,
): void {
  // Gives back the position after the node, which starts at `at`.
  const visit = (node: RichNodeJSON, at: number, report: (line: TextLine) => void): number => {
    if (node.type === "image" || node.type === "hardBreak" || node.type === "horizontalRule") return at + 1;
    let tell = report;
    let first: TextLine | null = null;
    if (node.type === "blockquote" && onQuote) {
      tell = (line) => {
        first ??= line;
        report(line);
      };
    }
    const inCode = node.type === "codeBlock";
    let next = at + 1;
    let open: TextLine | null = null;
    const close = () => {
      if (open) tell(open);
      open = null;
    };
    for (const child of node.content ?? []) {
      if (child.type !== "text") {
        close();
        next = visit(child, next, tell);
        continue;
      }
      (child.text ?? "").split("\n").forEach((text, i) => {
        if (i > 0) {
          next++;
          close();
        }
        const line: TextLine = (open ??= { from: next, text: "", inCode, code: [] });
        line.text += text;
        if (child.marks?.some((mark) => mark.type === "code")) line.code.push({ from: next, to: next + text.length });
        next += text.length;
      });
    }
    close();
    if (node.type === "blockquote") onQuote?.({ from: at, to: next + 1 }, first);
    return next + 1;
  };
  visit(doc, -1, onLine);
}

/** Obsidian syntax in the note: how it looks, and the marks that only show while the caret is in it. */
export interface SyntaxToken extends RichRange {
  marks: RichRange[];
  shown: (RichRange & { class: string })[];
  /** The note a wikilink leads to. */
  link?: string;
}

export interface LiveSyntax {
  tokens: SyntaxToken[];
  /** Looks of whole blocks, which no caret changes. */
  blocks: RichDecoration[];
}

const LINK_CLASS = "text-page-wikilink underline";
const MISSING_LINK_CLASS = "text-page-muted-foreground underline";
const TAG_CLASS = "rounded-(--radius-sm) bg-page-wikilink-bg text-page-wikilink";
const HIGHLIGHT_CLASS = "rounded-(--radius-sm) bg-page-highlight text-page-highlight-foreground";
const QUIET_CLASS = "text-page-muted-foreground/75";

const RE_WIKILINK = /!?\[\[([^[\]|]*?)(?:\|([^[\]]*))?\]\]/g;
const RE_HIGHLIGHT = /==([^\s=](?:[^=]*[^\s=])?)==/g;
const RE_TAG = /(?<![^\s(])#[\p{L}\p{N}_/-]*[\p{L}_][\p{L}\p{N}_/-]*/gu;
const RE_FOOTNOTE = /\[\^([^\]\s]+)\]/g;
const RE_COMMENT = /%%.+?%%/g;
const RE_HTML = /<(u|sub|sup|mark|kbd|ins)>(.*?)<\/\1>/gi;
const RE_MATH = /(?<![\\$\p{L}\p{N}])\$(?=\S)([^$]*[^\s$])\$(?![\p{N}$])/gu;
const RE_BLOCK_ID = /\s\^[\w-]+$/g;
const RE_CALLOUT = /^\s*\[!([\w-]+)\]([+-]?)/;
const RE_PAGE_BREAK = /^(?:-{3}pagebreak-{3}|\\pagebreak)$/i;

const HTML_CLASS: Record<string, string> = {
  u: "underline",
  ins: "underline",
  mark: HIGHLIGHT_CLASS,
  kbd: "rounded-(--radius-sm) bg-page-code font-mono",
  sub: "text-xs",
  sup: "text-xs",
};

/** Finds the syntax the editor has no marks of its own for. `isKnown` tells whether a wikilink leads somewhere. */
export function readLiveSyntax(doc: RichNodeJSON, isKnown: (target: string) => boolean): LiveSyntax {
  const tokens: SyntaxToken[] = [];
  const blocks: RichDecoration[] = [];

  const readLine = (line: TextLine) => {
    if (line.inCode || line.text === "") return;
    const taken: RichRange[] = [...line.code];
    const add = (at: number, length: number, look: (from: number) => Omit<SyntaxToken, "from" | "to">) => {
      const from = line.from + at;
      const to = from + length;
      if (taken.some((piece) => piece.from < to && piece.to > from)) return;
      taken.push({ from, to });
      tokens.push({ from, to, ...look(from) });
    };
    /** A mark before the text and one after it. */
    const wrapped = (text: string, open: number, close: number, className: string) => (from: number) => ({
      marks: [
        { from, to: from + open },
        { from: from + text.length - close, to: from + text.length },
      ],
      shown: [{ from: from + open, to: from + text.length - close, class: className }],
    });

    const text = line.text;
    if (RE_PAGE_BREAK.test(text.trim())) {
      blocks.push({
        from: line.from,
        to: line.from + text.length,
        kind: "inline",
        attrs: { class: "font-mono text-xs text-page-muted-foreground" },
      });
      return;
    }
    if (text.includes("[[")) {
      for (const found of text.matchAll(RE_WIKILINK)) {
        const [all, target, alias] = found;
        const lead = all.indexOf("[[") + 2;
        const open = alias ? all.length - 2 - alias.length : lead;
        add(found.index, all.length, (from) => ({
          ...wrapped(all, open, 2, isKnown(target.split("#")[0].trim()) ? LINK_CLASS : MISSING_LINK_CLASS)(from),
          link: target,
        }));
      }
    }
    if (text.includes("%%")) {
      for (const found of text.matchAll(RE_COMMENT)) {
        add(found.index, found[0].length, (from) => ({
          marks: [],
          shown: [{ from, to: from + found[0].length, class: QUIET_CLASS }],
        }));
      }
    }
    if (text.includes("==")) {
      for (const found of text.matchAll(RE_HIGHLIGHT)) {
        add(found.index, found[0].length, wrapped(found[0], 2, 2, HIGHLIGHT_CLASS));
      }
    }
    if (text.includes("</")) {
      for (const found of text.matchAll(RE_HTML)) {
        const tag = found[1].length;
        add(found.index, found[0].length, wrapped(found[0], tag + 2, tag + 3, HTML_CLASS[found[1].toLowerCase()]));
      }
    }
    if (text.includes("$")) {
      for (const found of text.matchAll(RE_MATH)) {
        add(found.index, found[0].length, wrapped(found[0], 1, 1, "font-serif italic"));
      }
    }
    if (text.includes("[^")) {
      for (const found of text.matchAll(RE_FOOTNOTE)) {
        add(found.index, found[0].length, wrapped(found[0], 2, 1, "text-xs text-page-primary"));
      }
    }
    if (text.includes("#")) {
      for (const found of text.matchAll(RE_TAG)) {
        add(found.index, found[0].length, (from) => ({
          marks: [],
          shown: [{ from, to: from + found[0].length, class: TAG_CLASS }],
        }));
      }
    }
    if (text.includes("^")) {
      for (const found of text.matchAll(RE_BLOCK_ID)) {
        add(found.index, found[0].length, (from) => ({
          marks: [],
          shown: [{ from, to: from + found[0].length, class: QUIET_CLASS }],
        }));
      }
    }
  };

  const readQuote = (range: RichRange, line: TextLine | null) => {
    const callout = line && RE_CALLOUT.exec(line.text);
    if (!line || !callout) return;
    const tone = CALLOUT_LOOK[resolveCalloutSpec(callout[1]).tone];
    const start = line.from + callout[0].indexOf("[");
    const name = start + 2;
    const end = line.from + callout[0].length;
    blocks.push({ ...range, kind: "node", attrs: { class: `${tone.box} text-page-foreground` } });
    tokens.push({
      from: start,
      to: end,
      marks: [
        { from: start, to: name },
        { from: name + callout[1].length, to: end },
      ],
      shown: [
        { from: name, to: name + callout[1].length, class: `text-xs font-semibold uppercase ${tone.title}` },
        { from: end, to: line.from + line.text.length, class: "font-semibold" },
      ],
    });
  };

  walkDocument(doc, readLine, readQuote);
  return { tokens, blocks };
}

/**
 * Marks out of the caret's way: too small to see, and still in the text for the caret and for copying. No class of
 * the scale is that small, and a line's height must not come from them either.
 */
const HIDDEN_CLASS = "text-[0.01px] leading-[0.01px] text-transparent";

/** What to draw while the selection is `selection` (null: the editor does not have the focus). */
export function syntaxDecorations(syntax: LiveSyntax, selection: RichRange | null): RichDecoration[] {
  const drawn: RichDecoration[] = [...syntax.blocks];
  for (const token of syntax.tokens) {
    for (const { from, to, class: className } of token.shown) {
      if (from < to) drawn.push({ from, to, kind: "inline", attrs: { class: className } });
    }
    const touched = isTouched(token, selection);
    for (const mark of token.marks) {
      drawn.push({
        ...mark,
        kind: "inline",
        attrs: { class: touched ? QUIET_CLASS : HIDDEN_CLASS },
      });
    }
  }
  return drawn;
}

/** Whether the selection is in the token or at its edge: its marks show then. */
export function isTouched(token: RichRange, selection: RichRange | null): boolean {
  return selection !== null && selection.from <= token.to && selection.to >= token.from;
}
