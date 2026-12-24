import {
  TextView,
  type MarkdownExtension,
  type TextViewBlock,
  type TextViewCustomNode,
  type TextViewDocument,
  type TextViewInline,
} from "nsh/base";
import { findMatches } from "./find";
import { extractFrontmatter, preprocessObsidianForPreview } from "./obsidian";

const OBSIDIAN_EXTENSIONS: MarkdownExtension[] = [
  { name: "callout", container: "callout" },
  { name: "pagebreak", container: "pagebreak" },
  { name: "embed", pattern: "!\\[\\[([^\\]]+)\\]\\]" },
  { name: "wikilink", pattern: "\\[\\[([^\\]]+)\\]\\]" },
  { name: "obsTag", pattern: "(?:^|\\s)#([A-Za-z][A-Za-z0-9_/-]*)" },
];

/** A piece of text the reader sees as one: a paragraph, a heading, a table cell, a block of code, a callout's title. */
type Run = TextViewInline[];
type RunKind = "text" | "title" | "code";

interface Changes {
  run: (run: Run, kind: RunKind) => Run;
  /** Changes a block after its text: `changed()` gives it with its runs changed. */
  block?: (block: TextViewBlock, changed: () => TextViewBlock) => TextViewBlock;
}

function changeBlocks(blocks: TextViewBlock[], changes: Changes): TextViewBlock[] {
  const children = (inner: TextViewBlock[]) => changeBlocks(inner, changes);
  const cells = (row: { content: Run; colspan?: number }[]) =>
    row.map((cell) => ({ ...cell, content: changes.run(cell.content, "text") }));

  const change = (block: TextViewBlock): TextViewBlock => {
    switch (block.type) {
      case "paragraph":
      case "heading":
        return { ...block, content: changes.run(block.content, "text") };
      case "blockquote":
        return { ...block, children: children(block.children) };
      case "list":
        return { ...block, items: block.items.map((item) => ({ ...item, children: children(item.children) })) };
      case "table":
        return { ...block, head: cells(block.head), rows: block.rows?.map(cells) };
      case "details":
        return { ...block, summary: changes.run(block.summary, "text"), children: children(block.children) };
      case "codeBlock": {
        const code: Run = [{ type: "text", text: block.code }];
        const content = changes.run(code, "code");
        return content === code ? block : { ...block, content };
      }
      case "custom": {
        const label = block.name === "callout" ? block.attributes?.label : undefined;
        const written: Run = [{ type: "text", text: label ?? "" }];
        const title = label ? changes.run(written, "title") : written;
        return {
          ...block,
          ...(title === written ? {} : { data: { title } satisfies CalloutData }),
          ...(block.children ? { children: children(block.children) } : {}),
        };
      }
      default:
        return block;
    }
  };
  return blocks.map((block) => (changes.block ? changes.block(block, () => change(block)) : change(block)));
}

function changeDocument(document: TextViewDocument, changes: Changes): TextViewDocument {
  return {
    blocks: changeBlocks(document.blocks, changes),
    footnotes: document.footnotes?.map((note) => ({ ...note, children: changeBlocks(note.children, changes) })),
  };
}

/* ── ==Highlights== ── */

const MARK = "==";

/** Turns Obsidian's `==marks==` into highlights of the document: the text in them keeps its size and other marks. */
function withHighlights(run: Run, color: string): Run {
  // Marks and what is between them, one after another.
  const parts = run.flatMap((node): (TextViewInline | typeof MARK)[] => {
    if (node.type === "text") {
      return node.text
        .split(MARK)
        .flatMap((text, i) => [...(i > 0 ? [MARK as typeof MARK] : []), ...(text ? [{ type: "text" as const, text }] : [])]);
    }
    if (!("content" in node) || node.type === "custom") return [node];
    const content = withHighlights(node.content, color);
    return [node.type === "highlight" ? { ...node, color: node.color ?? color, content } : { ...node, content }];
  });
  if (!parts.includes(MARK)) return parts as Run;

  const result: Run = [];
  let i = 0;
  while (i < parts.length) {
    const part = parts[i++];
    if (part !== MARK) {
      result.push(part);
      continue;
    }
    const end = parts.indexOf(MARK, i);
    if (end > i) {
      result.push({ type: "highlight", color, content: parts.slice(i, end) as Run });
      i = end + 1;
    } else {
      result.push({ type: "text", text: MARK });
    }
  }
  return result;
}

/** An MDX file is no Markdown while a tag in it is still open: until then it is read without its components. */
function readMdx(read: (mdx: boolean) => TextViewDocument): TextViewDocument {
  try {
    return read(true);
  } catch {
    return read(false);
  }
}

/**
 * What Reading view and the A4 pages show for a piece of a note, its highlights in `highlightColor`.
 * `isStart` is false for a piece from the middle, where a rule at the top starts no properties.
 */
export function parseNote(source: string, isMdx: boolean, highlightColor: string, isStart = true): TextViewDocument {
  const markdown = preprocessObsidianForPreview(source);
  const frontmatter = isStart && extractFrontmatter(source).rawYaml !== null;
  const read = (mdx: boolean) =>
    TextView.parse(markdown, { frontmatter, alerts: true, math: true, mdx, html: !mdx }, OBSIDIAN_EXTENSIONS);
  let document: TextViewDocument;
  try {
    document = isMdx ? readMdx(read) : read(false);
  } catch {
    // The parser fails on a few notes, such as ones with lists in lists that nobody would write. Their text shows.
    document = { blocks: [{ type: "codeBlock", code: source }] };
  }
  return changeDocument(document, { run: (run, kind) => (kind === "text" ? withHighlights(run, highlightColor) : run) });
}

/* ── Links ── */

/** The note a `[[wikilink]]` goes to and the text it shows. */
export function wikilinkParts(node: TextViewCustomNode): { target: string; label: string } {
  const [target, label] = (node.attributes?.["1"] ?? "").split("|");
  return { target: target.trim(), label: (label ?? target).trim() };
}

/* ── Find ── */

/** Which text to mark, and how. */
export interface FindMarks {
  query: string;
  /** The match the user is at: its place among those of this document. */
  current: number | null;
  /** Changes whenever that match is to come into view. */
  step: number;
  matchColor: string;
  currentColor: string;
}

/** The view that shows where the current match is: `line` lines of code under its top. */
export interface FoundData {
  step: number;
  line: number;
}

/** Whether a match is in a link, a tag, an expression or code in a line. They are marked as a whole. */
export interface MatchData {
  match: "match" | "current";
}

export interface CalloutData {
  title?: Run;
  /** The current match is in it, so it has to be open. */
  holdsCurrent?: boolean;
}

/** Stands for what is no text: it keeps what is before and after it apart. */
const NO_TEXT = "\uFFFC";

function textOf(node: TextViewInline): string {
  switch (node.type) {
    case "text":
    case "keyboard":
      return node.text;
    case "code":
      return node.code;
    case "break":
      return "\n";
    case "image":
    case "math":
    case "footnoteReference":
      return NO_TEXT;
    case "custom":
      if (node.name === "wikilink") return wikilinkParts(node).label;
      return node.name === "obsTag" || node.name === "expression" ? (node.text ?? NO_TEXT) : NO_TEXT;
    default:
      return node.content.map(textOf).join("");
  }
}

/** The document's text as find sees it, run by run. */
export function runTexts(document: TextViewDocument): string[] {
  const texts: string[] = [];
  changeDocument(document, {
    run: (run) => {
      texts.push(run.map(textOf).join(""));
      return run;
    },
  });
  return texts;
}

/** The checkboxes of a document with the text behind each, in the order in which `TextView` counts them. */
export function tasksOf(document: TextViewDocument): { text: string; checked: boolean }[] {
  const tasks: { text: string; checked: boolean }[] = [];
  const walk = (blocks: TextViewBlock[]) => {
    for (const block of blocks) {
      if (block.type === "blockquote" || block.type === "details") walk(block.children);
      if (block.type !== "list") continue;
      for (const { checked, children } of block.items) {
        const [first] = children;
        const text = first?.type === "paragraph" ? first.content.map(textOf).join("") : "";
        if (checked !== undefined) tasks.push({ text, checked });
        walk(children);
      }
    }
  };
  walk(document.blocks);
  document.footnotes?.forEach((note) => walk(note.children));
  return tasks;
}

/** The document with every match marked, and a `found` node where the current one is. */
export function markMatches(document: TextViewDocument, marks: FindMarks): TextViewDocument {
  let seen = 0;
  // Where the current match is, once the walk through the document has come to it.
  const place: { line: number | null } = { line: null };

  const run = (nodes: Run, kind: RunKind): Run => {
    const runText = nodes.map(textOf).join("");
    const matches = findMatches(runText, marks.query).map((from) => ({
      from,
      to: from + marks.query.length,
      isCurrent: seen++ === marks.current,
    }));
    if (matches.length === 0) return nodes;
    const at = matches.find((match) => match.isCurrent);
    if (at) place.line = runText.slice(0, at.from).split("\n").length - 1;
    const found: TextViewInline = { type: "custom", name: "found", data: { step: marks.step, line: 0 } satisfies FoundData };
    const color = (isCurrent: boolean) => (isCurrent ? marks.currentColor : marks.matchColor);

    let end = 0;
    const mark = (node: TextViewInline): Run => {
      if ("content" in node && node.type !== "custom") return [{ ...node, content: node.content.flatMap(mark) }];
      const text = textOf(node);
      const start = end;
      end += text.length;
      const inNode = matches.filter((match) => match.from < end && match.to > start);
      if (inNode.length === 0) return [node];
      const holdsCurrent = inNode.some((match) => match.isCurrent);
      // After the match: the text behind a view starts a box of its own.
      const endsHere = (match: (typeof matches)[number]) => match.isCurrent && match.to <= end;

      if (node.type === "text") {
        const piece = (from: number, to: number): TextViewInline => ({ type: "text", text: text.slice(from, to) });
        const pieces: Run = [];
        let done = 0;
        for (const match of inNode) {
          const from = Math.max(match.from - start, 0);
          const to = Math.min(match.to - start, text.length);
          if (from > done) pieces.push(piece(done, from));
          pieces.push({ type: "highlight", color: color(match.isCurrent), content: [piece(from, to)] });
          if (endsHere(match) && kind !== "code") pieces.push(found);
          done = to;
        }
        if (done < text.length) pieces.push(piece(done, text.length));
        return pieces;
      }
      const data: MatchData = { match: holdsCurrent ? "current" : "match" };
      let marked: TextViewInline;
      if (node.type === "custom") marked = { ...node, data };
      else if (node.type === "code") marked = { type: "custom", name: "matchedCode", text: node.code, data };
      else marked = { type: "highlight", color: color(holdsCurrent), content: [node] };
      return inNode.some(endsHere) ? [marked, found] : [marked];
    };
    return nodes.flatMap(mark);
  };

  return changeDocument(document, {
    run,
    block: (block, changed) => {
      const isPast = place.line !== null;
      const next = changed();
      if (isPast || place.line === null) return next;
      // The current match is in this block.
      if (next.type === "details") return { ...next, open: true };
      if (next.type === "custom" && next.name === "callout") {
        return { ...next, data: { ...(next.data as CalloutData | undefined), holdsCurrent: true } satisfies CalloutData };
      }
      // Code shows marks only: the view around it tells where it is.
      if (next.type === "codeBlock") {
        return { type: "custom", name: "found", data: { step: marks.step, line: place.line } satisfies FoundData, children: [next] };
      }
      return next;
    },
  });
}
