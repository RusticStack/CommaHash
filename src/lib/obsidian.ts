import {
  MarkdownNative,
  type NativeExportBlock,
  type NativeFrontmatterProp,
  type NativeInlineRun,
} from "commahash-native";
import type { ColorToken, IconName } from "../ui/Icon";

/* ── Obsidian Callout Definitions (all 13 families + aliases) ── */

export type CalloutTone = "info" | "tip" | "success" | "warning" | "danger" | "example" | "quote";

export interface CalloutSpec {
  canonical: string;
  label: string;
  tone: CalloutTone;
  softToken: ColorToken;
  accentToken: ColorToken;
  icon: IconName;
}

const CALLOUT_DEFS: Record<string, CalloutSpec> = {
  note: { canonical: "note", label: "Note", tone: "info", softToken: "info-soft", accentToken: "info", icon: "edit" },
  abstract: { canonical: "abstract", label: "Abstract", tone: "tip", softToken: "tip-soft", accentToken: "tip", icon: "bookOpen" },
  summary: { canonical: "abstract", label: "Summary", tone: "tip", softToken: "tip-soft", accentToken: "tip", icon: "bookOpen" },
  tldr: { canonical: "abstract", label: "TL;DR", tone: "tip", softToken: "tip-soft", accentToken: "tip", icon: "bookOpen" },
  info: { canonical: "info", label: "Info", tone: "info", softToken: "info-soft", accentToken: "info", icon: "info" },
  todo: { canonical: "todo", label: "Todo", tone: "info", softToken: "info-soft", accentToken: "info", icon: "listChecks" },
  tip: { canonical: "tip", label: "Tip", tone: "tip", softToken: "tip-soft", accentToken: "tip", icon: "flame" },
  hint: { canonical: "tip", label: "Hint", tone: "tip", softToken: "tip-soft", accentToken: "tip", icon: "flame" },
  important: { canonical: "important", label: "Important", tone: "tip", softToken: "tip-soft", accentToken: "tip", icon: "sparkles" },
  success: { canonical: "success", label: "Success", tone: "success", softToken: "success-soft", accentToken: "success", icon: "checkCircle" },
  check: { canonical: "success", label: "Check", tone: "success", softToken: "success-soft", accentToken: "success", icon: "checkCircle" },
  done: { canonical: "success", label: "Done", tone: "success", softToken: "success-soft", accentToken: "success", icon: "checkCircle" },
  question: { canonical: "question", label: "Question", tone: "warning", softToken: "warning-soft", accentToken: "warning", icon: "helpCircle" },
  help: { canonical: "question", label: "Help", tone: "warning", softToken: "warning-soft", accentToken: "warning", icon: "helpCircle" },
  faq: { canonical: "question", label: "FAQ", tone: "warning", softToken: "warning-soft", accentToken: "warning", icon: "helpCircle" },
  warning: { canonical: "warning", label: "Warning", tone: "warning", softToken: "warning-soft", accentToken: "warning", icon: "alertTriangle" },
  caution: { canonical: "warning", label: "Caution", tone: "warning", softToken: "warning-soft", accentToken: "warning", icon: "alertTriangle" },
  attention: { canonical: "warning", label: "Attention", tone: "warning", softToken: "warning-soft", accentToken: "warning", icon: "alertTriangle" },
  failure: { canonical: "failure", label: "Failure", tone: "danger", softToken: "danger-soft", accentToken: "danger", icon: "xCircle" },
  fail: { canonical: "failure", label: "Fail", tone: "danger", softToken: "danger-soft", accentToken: "danger", icon: "xCircle" },
  missing: { canonical: "failure", label: "Missing", tone: "danger", softToken: "danger-soft", accentToken: "danger", icon: "xCircle" },
  danger: { canonical: "danger", label: "Danger", tone: "danger", softToken: "danger-soft", accentToken: "danger", icon: "alertCircle" },
  error: { canonical: "danger", label: "Error", tone: "danger", softToken: "danger-soft", accentToken: "danger", icon: "alertCircle" },
  bug: { canonical: "bug", label: "Bug", tone: "danger", softToken: "danger-soft", accentToken: "danger", icon: "bug" },
  example: { canonical: "example", label: "Example", tone: "example", softToken: "example-soft", accentToken: "example", icon: "list" },
  quote: { canonical: "quote", label: "Quote", tone: "quote", softToken: "quote-soft", accentToken: "quote", icon: "quote" },
  cite: { canonical: "quote", label: "Cite", tone: "quote", softToken: "quote-soft", accentToken: "quote", icon: "quote" },
};

const RE_YAML_NEEDS_QUOTE_ARR = /[:[\]{}#,]/;
const RE_YAML_NEEDS_QUOTE_STR = /[:[\]{}#]/;
const RE_INLINE_SIGIL = /[*_=~`[]/;
const RE_INLINE_TOKENS =
  /(\*\*[^*]+\*\*|__[^_]+__|==[^=]+==|~~[^~]+~~|`[^`]+`|\[\[[^\]]+\]\]|\[[^\]]+\]\([^)]+\)|\*[^*\n]+\*|_[^_\n]+_)/g;
const RE_MD_LINK = /^\[([^\]]+)\]\(([^)]+)\)$/;

export function resolveCalloutSpec(rawType: string): CalloutSpec {
  const key = rawType.trim().toLowerCase();
  return (
    CALLOUT_DEFS[key] ?? {
      canonical: key || "note",
      label: rawType ? rawType.charAt(0).toUpperCase() + rawType.slice(1) : "Note",
      tone: "info",
      softToken: "info-soft",
      accentToken: "info",
      icon: "info",
    }
  );
}

/* ── YAML Frontmatter Extraction & Serialization ── */

export interface FrontmatterProperty {
  key: string;
  value: string | string[] | boolean | number;
}

export interface ExtractedFrontmatter {
  properties: FrontmatterProperty[];
  rawYaml: string | null;
  body: string;
}

function mapNativeProp(p: NativeFrontmatterProp): FrontmatterProperty {
  if (p.valueKind === "boolean") return { key: p.key, value: p.boolVal };
  if (p.valueKind === "number") return { key: p.key, value: p.numVal };
  if (p.valueKind === "array") return { key: p.key, value: p.listVal };
  return { key: p.key, value: p.strVal };
}

/** Fast O(header) slice returning only the raw YAML frontmatter header (or null) via Rust. */
export function extractRawFrontmatterYaml(markdown: string): string | null {
  return MarkdownNative.extractRawFrontmatterYaml(markdown);
}

export function parseYamlProperties(yamlText: string): FrontmatterProperty[] {
  const wrapped = `---\n${yamlText}\n---\n`;
  return MarkdownNative.extractFrontmatter(wrapped).properties.map(mapNativeProp);
}

export function extractFrontmatter(markdown: string): ExtractedFrontmatter {
  const res = MarkdownNative.extractFrontmatter(markdown);
  return {
    properties: res.properties.map(mapNativeProp),
    rawYaml: res.rawYaml ?? null,
    body: res.body,
  };
}

export function serializeFrontmatter(properties: FrontmatterProperty[]): string {
  if (properties.length === 0) return "";
  const lines: string[] = [];
  for (const prop of properties) {
    if (Array.isArray(prop.value)) {
      lines.push(`${prop.key}:`);
      for (const item of prop.value) {
        const needsQuote = RE_YAML_NEEDS_QUOTE_ARR.test(item);
        lines.push(`  - ${needsQuote ? JSON.stringify(item) : item}`);
      }
    } else if (typeof prop.value === "boolean" || typeof prop.value === "number") {
      lines.push(`${prop.key}: ${String(prop.value)}`);
    } else {
      const str = String(prop.value);
      const needsQuote = str.includes("[[") || RE_YAML_NEEDS_QUOTE_STR.test(str);
      lines.push(`${prop.key}: ${needsQuote ? JSON.stringify(str) : str}`);
    }
  }
  return lines.join("\n");
}

/** Sets one property in YAML text, or takes it out with `null`. Every other line stays as the user wrote it. */
export function editYamlProperty(yaml: string, key: string, value: FrontmatterProperty["value"] | null): string {
  const lines = yaml === "" ? [] : yaml.split("\n");
  const isKey = (line: string) => [key, `"${key}"`, `'${key}'`].some((k) => line.startsWith(k) && /^\s*:(\s|$)/.test(line.slice(k.length)));
  const start = lines.findIndex(isKey);
  const next = value === null ? [] : serializeFrontmatter([{ key, value }]).split("\n");
  if (start < 0) return [...lines, ...next].join("\n");

  // Its value goes on over the indented lines and list items below it.
  let end = start + 1;
  while (end < lines.length && /^(\s|-(\s|$)|$)/.test(lines[end])) end++;
  while (end > start + 1 && lines[end - 1].trim() === "") end--;
  lines.splice(start, end - start, ...next);
  return lines.join("\n");
}

/** The document with one property set, or taken out with `null`. */
export function withProperty(source: string, key: string, value: FrontmatterProperty["value"] | null): string {
  const { rawYaml, body } = extractFrontmatter(source);
  const yaml = editYamlProperty(rawYaml ?? "", key, value);
  if (yaml.trim() === "") return rawYaml === null ? source : body.replace(/^\n/, "");
  if (rawYaml === null || rawYaml.trim() === "") return `---\n${yaml}\n---\n${body.startsWith("\n") ? "" : "\n"}${body}`;
  const at = source.indexOf(rawYaml);
  return source.slice(0, at) + yaml + source.slice(at + rawYaml.length);
}

/* ── Obsidian Markdown Preprocessing & Task Toggling (Native Rust) ── */

/**
 * Strips Obsidian `%%comments%%`, converts Obsidian `> [!type](+|-)? Title` callouts
 * to `:::callout` containers, and turns explicit page breaks into `:::pagebreak` blocks.
 */
export function preprocessObsidianForPreview(markdown: string): string {
  return MarkdownNative.preprocessObsidianForPreview(markdown);
}

/** Toggles the N-th Markdown task checkbox (`- [ ]` <-> `- [x]`) in source text via Rust. */
export function toggleTaskInMarkdown(markdown: string, targetIndex: number, checked: boolean): string {
  return MarkdownNative.toggleTaskInMarkdown(markdown, targetIndex, checked);
}

/* ── Document Outline & Reading Statistics (Native Rust) ── */

export interface DocumentHeading {
  level: number;
  text: string;
  anchor: string;
  line: number;
}

export function slugifyHeading(text: string): string {
  return text
    .toLowerCase()
    .replace(/[^\w\s-]/g, "")
    .trim()
    .replace(/\s+/g, "-");
}

export function extractHeadings(markdown: string): DocumentHeading[] {
  return MarkdownNative.extractHeadings(markdown);
}

export interface DocumentStats {
  words: number;
  characters: number;
  lines: number;
  readingMinutes: number;
}

/** Single-pass UTF-8 word, line, and character counter executed natively in Rust. */
export function computeDocumentStats(source: string): DocumentStats {
  return MarkdownNative.computeDocumentStats(source);
}

export interface ReadingSectionChunk {
  key: string;
  markdown: string;
  taskOffset: number;
  hasFrontmatter: boolean;
}

/**
 * Splits large Markdown/Obsidian documents into virtualizable top-level heading/section chunks
 * natively in Rust while preserving exact global task-checkbox offsets and fenced code blocks.
 */
export function splitMarkdownIntoReadingChunks(source: string, targetChunkChars = 3200): ReadingSectionChunk[] {
  return MarkdownNative.splitMarkdownIntoReadingChunks(source, targetChunkChars);
}

/* ── Structured Export & A4 Pagination AST (Native Rust) ── */

export interface InlineRun {
  text: string;
  bold?: boolean;
  italic?: boolean;
  code?: boolean;
  strike?: boolean;
  highlight?: boolean;
  link?: string;
}

export type ExportBlock =
  | { kind: "frontmatter"; properties: FrontmatterProperty[] }
  | { kind: "heading"; level: number; runs: InlineRun[]; raw: string }
  | { kind: "paragraph"; runs: InlineRun[]; raw: string }
  | { kind: "blockquote"; lines: string[] }
  | { kind: "callout"; calloutType: string; title: string; lines: string[] }
  | { kind: "code"; language: string; code: string }
  | { kind: "list"; ordered: boolean; items: { text: string; runs: InlineRun[]; checked?: boolean; indent: number }[] }
  | { kind: "table"; headers: string[]; rows: string[][]; alignments: ("left" | "center" | "right")[] }
  | { kind: "image"; src: string; alt: string; width?: number }
  | { kind: "rule" }
  | { kind: "pagebreak" };

function mapNativeRun(r: NativeInlineRun): InlineRun {
  const out: InlineRun = { text: r.text };
  if (r.bold) out.bold = true;
  if (r.italic) out.italic = true;
  if (r.code) out.code = true;
  if (r.strike) out.strike = true;
  if (r.highlight) out.highlight = true;
  if (r.link) out.link = r.link;
  return out;
}

function mapNativeBlock(b: NativeExportBlock): ExportBlock {
  switch (b.kind) {
    case "frontmatter":
      return { kind: "frontmatter", properties: b.properties.map(mapNativeProp) };
    case "heading":
      return { kind: "heading", level: b.level, raw: b.raw, runs: b.runs.map(mapNativeRun) };
    case "paragraph":
      return { kind: "paragraph", raw: b.raw, runs: b.runs.map(mapNativeRun) };
    case "blockquote":
      return { kind: "blockquote", lines: b.lines };
    case "callout":
      return { kind: "callout", calloutType: b.calloutType, title: b.title, lines: b.lines };
    case "code":
      return { kind: "code", language: b.language, code: b.code };
    case "list":
      return {
        kind: "list",
        ordered: b.ordered,
        items: b.items.map((it) => ({
          text: it.text,
          runs: it.runs.map(mapNativeRun),
          checked: it.checked === null || it.checked === undefined ? undefined : it.checked,
          indent: it.indent,
        })),
      };
    case "table":
      return {
        kind: "table",
        headers: b.headers,
        rows: b.rows,
        alignments: b.alignments.map((a) =>
          a === "center" ? "center" : a === "right" ? "right" : "left",
        ),
      };
    case "image":
      return {
        kind: "image",
        src: b.src,
        alt: b.alt,
        width: b.width === null || b.width === undefined ? undefined : b.width,
      };
    case "rule":
      return { kind: "rule" };
    case "pagebreak":
    default:
      return { kind: "pagebreak" };
  }
}

/** Parses inline Markdown/Obsidian runs (bold, italic, code, strike, highlight, links, wikilinks). */
export function parseInlineRuns(input: string): InlineRun[] {
  if (!RE_INLINE_SIGIL.test(input)) {
    return [{ text: input }];
  }

  const runs: InlineRun[] = [];
  RE_INLINE_TOKENS.lastIndex = 0;
  let last = 0;
  let match: RegExpExecArray | null;

  while ((match = RE_INLINE_TOKENS.exec(input)) !== null) {
    if (match.index > last) {
      runs.push({ text: input.slice(last, match.index) });
    }
    const tok = match[0];
    const c0 = tok.charCodeAt(0);
    const tLen = tok.length;

    if ((c0 === 42 && tok.charCodeAt(1) === 42) || (c0 === 95 && tok.charCodeAt(1) === 95)) {
      runs.push({ text: tok.slice(2, tLen - 2), bold: true });
    } else if (c0 === 61) {
      runs.push({ text: tok.slice(2, tLen - 2), highlight: true });
    } else if (c0 === 126) {
      runs.push({ text: tok.slice(2, tLen - 2), strike: true });
    } else if (c0 === 96) {
      runs.push({ text: tok.slice(1, tLen - 1), code: true });
    } else if (c0 === 91 && tok.charCodeAt(1) === 91) {
      const inner = tok.slice(2, tLen - 2);
      const pipe = inner.indexOf("|");
      if (pipe === -1) {
        const t = inner.trim();
        runs.push({ text: t, link: t });
      } else {
        const target = inner.slice(0, pipe).trim();
        const label = inner.slice(pipe + 1).trim() || target;
        runs.push({ text: label, link: target });
      }
    } else if (c0 === 91) {
      const linkMatch = RE_MD_LINK.exec(tok);
      if (linkMatch) {
        runs.push({ text: linkMatch[1], link: linkMatch[2] });
      } else {
        runs.push({ text: tok });
      }
    } else if (c0 === 42 || c0 === 95) {
      runs.push({ text: tok.slice(1, tLen - 1), italic: true });
    } else {
      runs.push({ text: tok });
    }
    last = RE_INLINE_TOKENS.lastIndex;
  }

  if (last < input.length) {
    runs.push({ text: input.slice(last) });
  }
  return runs.length > 0 ? runs : [{ text: input }];
}

/** Parses Markdown + Obsidian conventions natively in Rust for PDF and DOCX export. */
export function parseMarkdownBlocks(
  source: string,
  options?: { includeFrontmatter?: boolean; parseInline?: boolean },
): ExportBlock[] {
  const nativeBlocks = MarkdownNative.parseMarkdownBlocks(
    source,
    Boolean(options?.includeFrontmatter),
    options?.parseInline !== false,
  );
  const out = new Array<ExportBlock>(nativeBlocks.length);
  for (let i = 0; i < nativeBlocks.length; i++) {
    out[i] = mapNativeBlock(nativeBlocks[i]);
  }
  return out;
}

/** Splits Markdown into realistic A4 page chunks natively in Rust. */
export function paginateMarkdownForA4(
  source: string,
  options: { marginMm: number; includeFrontmatter: boolean },
): string[] {
  return MarkdownNative.paginateMarkdownForA4(source, options.marginMm, options.includeFrontmatter);
}
