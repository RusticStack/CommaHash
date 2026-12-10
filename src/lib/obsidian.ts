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

function parseYamlScalar(raw: string): string | boolean | number {
  const trimmed = raw.trim();
  if (trimmed === "true") return true;
  if (trimmed === "false") return false;
  if (/^-?\d+(\.\d+)?$/.test(trimmed)) return Number(trimmed);
  if (
    (trimmed.startsWith('"') && trimmed.endsWith('"')) ||
    (trimmed.startsWith("'") && trimmed.endsWith("'"))
  ) {
    return trimmed.slice(1, -1);
  }
  return trimmed;
}

export function parseYamlProperties(yamlText: string): FrontmatterProperty[] {
  const lines = yamlText.split(/\r?\n/);
  const props: FrontmatterProperty[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim() || line.trim().startsWith("#")) {
      i++;
      continue;
    }
    const match = /^([A-Za-z0-9_.-]+)\s*:\s*(.*)$/.exec(line);
    if (!match) {
      i++;
      continue;
    }
    const key = match[1];
    const rest = match[2].trim();

    if (rest.startsWith("[") && rest.endsWith("]")) {
      const inner = rest.slice(1, -1).trim();
      const items = inner
        ? inner.split(",").map((s) => String(parseYamlScalar(s)))
        : [];
      props.push({ key, value: items });
      i++;
    } else if (rest === "") {
      const items: string[] = [];
      let j = i + 1;
      while (j < lines.length && /^\s+-\s+/.test(lines[j])) {
        const itemText = lines[j].replace(/^\s+-\s+/, "");
        items.push(String(parseYamlScalar(itemText)));
        j++;
      }
      props.push({ key, value: items.length > 0 ? items : "" });
      i = j;
    } else {
      props.push({ key, value: parseYamlScalar(rest) });
      i++;
    }
  }
  return props;
}

export function extractFrontmatter(markdown: string): ExtractedFrontmatter {
  const normalized = markdown.replace(/^\uFEFF/, "");
  const match = /^---\r?\n([\s\S]*?)\r?\n---(?:\r?\n|$)/.exec(normalized);
  if (!match) {
    return { properties: [], rawYaml: null, body: normalized };
  }
  const rawYaml = match[1];
  const body = normalized.slice(match[0].length);
  return {
    properties: parseYamlProperties(rawYaml),
    rawYaml,
    body,
  };
}

export function serializeFrontmatter(properties: FrontmatterProperty[]): string {
  if (properties.length === 0) return "";
  const lines: string[] = [];
  for (const prop of properties) {
    if (Array.isArray(prop.value)) {
      lines.push(`${prop.key}:`);
      for (const item of prop.value) {
        const needsQuote = /[:[\]{}#,]/.test(item);
        lines.push(`  - ${needsQuote ? JSON.stringify(item) : item}`);
      }
    } else if (typeof prop.value === "boolean" || typeof prop.value === "number") {
      lines.push(`${prop.key}: ${String(prop.value)}`);
    } else {
      const str = String(prop.value);
      const needsQuote = str.includes("[[") || /[:[\]{}#]/.test(str);
      lines.push(`${prop.key}: ${needsQuote ? JSON.stringify(str) : str}`);
    }
  }
  return lines.join("\n");
}

export function combineFrontmatter(rawYaml: string | null, body: string): string {
  if (rawYaml === null || rawYaml.trim() === "") return body;
  const cleanBody = body.replace(/^\r?\n/, "");
  return `---\n${rawYaml.trim()}\n---\n\n${cleanBody}`;
}

/* ── Obsidian Markdown Preprocessing for TextView ── */

/**
 * Strips Obsidian `%%comments%%`, converts Obsidian `> [!type](+|-)? Title` callouts
 * to `:::obsidian-callout` containers (supporting all 13 Obsidian types + fold state),
 * and turns explicit page breaks into `:::pagebreak` blocks.
 * Respects fenced code blocks so code examples remain untouched.
 */
export function preprocessObsidianForPreview(markdown: string): string {
  const lines = markdown.split(/\r?\n/);
  const out: string[] = [];
  let inFence = false;
  let fenceChar = "";
  let inCommentBlock = false;
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    // Track fenced code blocks
    const fenceMatch = /^(\s*)(`{3,}|~{3,})/.exec(line);
    if (fenceMatch && !inCommentBlock) {
      const marker = fenceMatch[2][0];
      if (!inFence) {
        inFence = true;
        fenceChar = marker;
      } else if (marker === fenceChar) {
        inFence = false;
        fenceChar = "";
      }
      out.push(line);
      i++;
      continue;
    }

    if (inFence) {
      out.push(line);
      i++;
      continue;
    }

    // Handle Obsidian multiline comments %% ... %%
    if (inCommentBlock) {
      if (line.includes("%%")) {
        inCommentBlock = false;
      }
      i++;
      continue;
    }
    if (line.trim() === "%%") {
      inCommentBlock = true;
      i++;
      continue;
    }

    // Strip inline %%...%% comments
    const cleaned = line.replace(/%%[^%]*%%/g, "");

    // Explicit page break markers
    if (/^\s*(?:---pagebreak---|<!--\s*pagebreak\s*-->|\\pagebreak)\s*$/i.test(cleaned)) {
      out.push(":::pagebreak");
      out.push(":::");
      i++;
      continue;
    }

    // Obsidian callout block: > [!type](+|-) Optional Title
    const calloutStart = /^>\s*\[!([A-Za-z0-9_-]+)\]([+-])?(?:\s+(.*))?$/.exec(cleaned);
    if (calloutStart) {
      const rawType = calloutStart[1];
      const fold = calloutStart[2] ?? "";
      const customTitle = (calloutStart[3] ?? "").trim();
      const spec = resolveCalloutSpec(rawType);
      const title = (customTitle || spec.label).replace(/[\[\]]/g, "");
      const bodyLines: string[] = [];
      i++;
      while (i < lines.length && /^>\s?/.test(lines[i])) {
        bodyLines.push(lines[i].replace(/^>\s?/, "").replace(/%%[^%]*%%/g, ""));
        i++;
      }
      const attrs = fold ? `{type=${rawType.toLowerCase()} fold=${fold}}` : `{type=${rawType.toLowerCase()}}`;
      out.push(`:::callout[${title}]${attrs}`);
      for (const b of bodyLines) out.push(b);
      out.push(":::");
      continue;
    }

    out.push(cleaned);
    i++;
  }

  return out.join("\n");
}

/** Toggles the N-th Markdown task checkbox (`- [ ]` <-> `- [x]`) in source text. */
export function toggleTaskInMarkdown(markdown: string, targetIndex: number, checked: boolean): string {
  const lines = markdown.split(/\r?\n/);
  let inFence = false;
  let count = 0;

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (/^\s*(?:`{3,}|~{3,})/.test(line)) {
      inFence = !inFence;
      continue;
    }
    if (inFence) continue;
    const match = /^(\s*(?:[-*+]|\d+\.)\s+\[)([ xX])(\]\s.*)$/.exec(line);
    if (match) {
      if (count === targetIndex) {
        lines[i] = `${match[1]}${checked ? "x" : " "}${match[3]}`;
        return lines.join("\n");
      }
      count++;
    }
  }
  return markdown;
}

/* ── Document Outline & Reading Statistics ── */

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
  const { body } = extractFrontmatter(markdown);
  const lines = body.split(/\r?\n/);
  const headings: DocumentHeading[] = [];
  let inFence = false;

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (/^\s*(?:`{3,}|~{3,})/.test(line)) {
      inFence = !inFence;
      continue;
    }
    if (inFence) continue;
    const match = /^(#{1,6})\s+(.+?)\s*#*$/.exec(line);
    if (match) {
      const text = match[2].trim();
      headings.push({
        level: match[1].length,
        text,
        anchor: slugifyHeading(text),
        line: i + 1,
      });
    }
  }
  return headings;
}

export interface DocumentStats {
  words: number;
  characters: number;
  lines: number;
  readingMinutes: number;
}

export function computeDocumentStats(source: string): DocumentStats {
  const { body } = extractFrontmatter(source);
  const trimmed = body.trim();
  const words = trimmed ? trimmed.split(/\s+/).filter(Boolean).length : 0;
  const characters = body.length;
  const lines = source ? source.split(/\r?\n/).length : 0;
  const readingMinutes = Math.max(1, Math.ceil(words / 220));
  return { words, characters, lines, readingMinutes };
}

/* ── Structured Export & A4 Pagination AST ── */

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

/** Parses inline Markdown/Obsidian runs (bold, italic, code, strike, highlight, links, wikilinks). */
export function parseInlineRuns(input: string): InlineRun[] {
  const runs: InlineRun[] = [];
  const tokenRegex =
    /(\*\*[^*]+\*\*|__[^_]+__|==[^=]+==|~~[^~]+~~|`[^`]+`|\[\[[^\]]+\]\]|\[[^\]]+\]\([^)]+\)|\*[^*\n]+\*|_[^_\n]+_)/g;

  let last = 0;
  let match: RegExpExecArray | null;
  while ((match = tokenRegex.exec(input)) !== null) {
    if (match.index > last) {
      runs.push({ text: input.slice(last, match.index) });
    }
    const tok = match[0];
    if ((tok.startsWith("**") && tok.endsWith("**")) || (tok.startsWith("__") && tok.endsWith("__"))) {
      runs.push({ text: tok.slice(2, -2), bold: true });
    } else if (tok.startsWith("==") && tok.endsWith("==")) {
      runs.push({ text: tok.slice(2, -2), highlight: true });
    } else if (tok.startsWith("~~") && tok.endsWith("~~")) {
      runs.push({ text: tok.slice(2, -2), strike: true });
    } else if (tok.startsWith("`") && tok.endsWith("`")) {
      runs.push({ text: tok.slice(1, -1), code: true });
    } else if (tok.startsWith("[[") && tok.endsWith("]]")) {
      const inner = tok.slice(2, -2);
      const parts = inner.split("|");
      const target = parts[0].trim();
      const label = (parts[1] ?? target).trim();
      runs.push({ text: label, link: target });
    } else if (tok.startsWith("[")) {
      const linkMatch = /^\[([^\]]+)\]\(([^)]+)\)$/.exec(tok);
      if (linkMatch) {
        runs.push({ text: linkMatch[1], link: linkMatch[2] });
      } else {
        runs.push({ text: tok });
      }
    } else if ((tok.startsWith("*") && tok.endsWith("*")) || (tok.startsWith("_") && tok.endsWith("_"))) {
      runs.push({ text: tok.slice(1, -1), italic: true });
    } else {
      runs.push({ text: tok });
    }
    last = tokenRegex.lastIndex;
  }
  if (last < input.length) {
    runs.push({ text: input.slice(last) });
  }
  return runs.length > 0 ? runs : [{ text: input }];
}

function splitTableRow(line: string): string[] {
  const trimmed = line.trim().replace(/^\|/, "").replace(/\|$/, "");
  // Handle escaped pipes inside wikilinks `[[Note\|Alias]]`
  const cells: string[] = [];
  let cur = "";
  for (let i = 0; i < trimmed.length; i++) {
    if (trimmed[i] === "\\" && trimmed[i + 1] === "|") {
      cur += "|";
      i++;
    } else if (trimmed[i] === "|") {
      cells.push(cur.trim());
      cur = "";
    } else {
      cur += trimmed[i];
    }
  }
  cells.push(cur.trim());
  return cells;
}

/** Parses Markdown + Obsidian conventions into clean blocks for A4 Pagination, PDF Export, and DOCX Export. */
export function parseMarkdownBlocks(source: string, options?: { includeFrontmatter?: boolean }): ExportBlock[] {
  const { properties, body } = extractFrontmatter(source);
  const blocks: ExportBlock[] = [];
  if (options?.includeFrontmatter && properties.length > 0) {
    blocks.push({ kind: "frontmatter", properties });
  }

  const lines = body.split(/\r?\n/);
  let i = 0;
  let inComment = false;

  while (i < lines.length) {
    const rawLine = lines[i];

    if (inComment) {
      if (rawLine.includes("%%")) inComment = false;
      i++;
      continue;
    }
    if (rawLine.trim() === "%%") {
      inComment = true;
      i++;
      continue;
    }

    const line = rawLine.replace(/%%[^%]*%%/g, "");
    const trimmed = line.trim();

    if (trimmed === "") {
      i++;
      continue;
    }

    // Explicit page break
    if (/^(?:---pagebreak---|<!--\s*pagebreak\s*-->|\\pagebreak)$/i.test(trimmed)) {
      blocks.push({ kind: "pagebreak" });
      i++;
      continue;
    }

    // Fenced code block
    const fence = /^(`{3,}|~{3,})(.*)$/.exec(trimmed);
    if (fence) {
      const marker = fence[1][0];
      const language = fence[2].trim().split(/\s+/)[0] ?? "";
      const codeLines: string[] = [];
      i++;
      while (i < lines.length && !new RegExp(`^\\s*${marker}{3,}\\s*$`).test(lines[i])) {
        codeLines.push(lines[i]);
        i++;
      }
      i++; // skip closing fence
      blocks.push({ kind: "code", language, code: codeLines.join("\n") });
      continue;
    }

    // Heading
    const headingMatch = /^(#{1,6})\s+(.+?)\s*#*$/.exec(trimmed);
    if (headingMatch) {
      const text = headingMatch[2].trim();
      blocks.push({
        kind: "heading",
        level: headingMatch[1].length,
        runs: parseInlineRuns(text),
        raw: text,
      });
      i++;
      continue;
    }

    // Horizontal rule
    if (/^(?:[-*_]\s*){3,}$/.test(trimmed)) {
      blocks.push({ kind: "rule" });
      i++;
      continue;
    }

    // Standalone image (Markdown or Obsidian embed)
    const mdImg = /^!\[([^\]]*)\]\(([^)\s]+)(?:\s+"[^"]*")?\)$/.exec(trimmed);
    if (mdImg) {
      const altParts = mdImg[1].split("|");
      const widthMatch = altParts[1] ? /^(\d+)/.exec(altParts[1].trim()) : null;
      blocks.push({
        kind: "image",
        alt: altParts[0].trim(),
        src: mdImg[2].trim(),
        width: widthMatch ? Number(widthMatch[1]) : undefined,
      });
      i++;
      continue;
    }
    const obsImg = /^!\[\[([^\]|]+)(?:\|([^\]]+))?\]\]$/.exec(trimmed);
    if (obsImg) {
      const target = obsImg[1].trim();
      const opt = obsImg[2]?.trim();
      const widthMatch = opt ? /^(\d+)/.exec(opt) : null;
      if (/\.(png|jpe?g|gif|webp|svg|bmp)$/i.test(target)) {
        blocks.push({
          kind: "image",
          alt: target,
          src: target,
          width: widthMatch ? Number(widthMatch[1]) : undefined,
        });
        i++;
        continue;
      }
    }

    // Callout or Blockquote
    if (trimmed.startsWith(">")) {
      const calloutStart = /^>\s*\[!([A-Za-z0-9_-]+)\][+-]?(?:\s+(.*))?$/.exec(trimmed);
      if (calloutStart) {
        const rawType = calloutStart[1];
        const spec = resolveCalloutSpec(rawType);
        const title = (calloutStart[2] ?? "").trim() || spec.label;
        const calloutLines: string[] = [];
        i++;
        while (i < lines.length && lines[i].trim().startsWith(">")) {
          calloutLines.push(lines[i].replace(/^\s*>\s?/, ""));
          i++;
        }
        blocks.push({ kind: "callout", calloutType: rawType.toLowerCase(), title, lines: calloutLines });
        continue;
      }

      const quoteLines: string[] = [];
      while (i < lines.length && lines[i].trim().startsWith(">")) {
        quoteLines.push(lines[i].replace(/^\s*>\s?/, ""));
        i++;
      }
      blocks.push({ kind: "blockquote", lines: quoteLines });
      continue;
    }

    // GFM Table (header row + separator row)
    if (
      trimmed.includes("|") &&
      i + 1 < lines.length &&
      /^\s*\|?\s*:?-{2,}:?\s*(?:\|\s*:?-{2,}:?\s*)+\|?\s*$/.test(lines[i + 1])
    ) {
      const headers = splitTableRow(line);
      const alignCells = splitTableRow(lines[i + 1]);
      const alignments = headers.map((_, idx) => {
        const cell = alignCells[idx] ?? "---";
        if (cell.startsWith(":") && cell.endsWith(":")) return "center" as const;
        if (cell.endsWith(":")) return "right" as const;
        return "left" as const;
      });
      const rows: string[][] = [];
      i += 2;
      while (i < lines.length && lines[i].trim().includes("|") && lines[i].trim() !== "") {
        const r = splitTableRow(lines[i]);
        while (r.length < headers.length) r.push("");
        rows.push(r.slice(0, headers.length));
        i++;
      }
      blocks.push({ kind: "table", headers, rows, alignments });
      continue;
    }

    // List (bullet, ordered, or task list)
    const listMatch = /^(\s*)(?:([-*+])|(\d+)\.)\s+(.*)$/.exec(line);
    if (listMatch) {
      const ordered = Boolean(listMatch[3]);
      const items: { text: string; runs: InlineRun[]; checked?: boolean; indent: number }[] = [];
      while (i < lines.length) {
        const m = /^(\s*)(?:([-*+])|(\d+)\.)\s+(.*)$/.exec(lines[i]);
        if (!m) break;
        const indent = Math.floor(m[1].length / 2);
        let itemText = m[4];
        let checked: boolean | undefined;
        const task = /^\[([ xX])\]\s+(.*)$/.exec(itemText);
        if (task) {
          checked = task[1].toLowerCase() === "x";
          itemText = task[2];
        }
        items.push({ text: itemText, runs: parseInlineRuns(itemText), checked, indent });
        i++;
      }
      blocks.push({ kind: "list", ordered, items });
      continue;
    }

    // Paragraph (accumulate consecutive plain lines)
    const paraLines: string[] = [trimmed];
    i++;
    while (i < lines.length) {
      const next = lines[i].replace(/%%[^%]*%%/g, "").trim();
      if (
        next === "" ||
        next.startsWith("#") ||
        next.startsWith(">") ||
        /^(`{3,}|~{3,})/.test(next) ||
        /^(?:[-*_]\s*){3,}$/.test(next) ||
        /^(?:[-*+]|\d+\.)\s+/.test(next) ||
        /^!\[/.test(next) ||
        /^(?:---pagebreak---|<!--\s*pagebreak\s*-->|\\pagebreak)$/i.test(next)
      ) {
        break;
      }
      paraLines.push(next);
      i++;
    }
    const raw = paraLines.join(" ");
    blocks.push({ kind: "paragraph", runs: parseInlineRuns(raw), raw });
  }

  return blocks;
}

/** Splits Markdown into A4 page chunks (respecting explicit breaks + realistic content budget). */
export function paginateMarkdownForA4(
  source: string,
  options: { marginMm: number; includeFrontmatter: boolean },
): string[] {
  const { rawYaml, body } = extractFrontmatter(source);
  const blocks = parseMarkdownBlocks(source, { includeFrontmatter: options.includeFrontmatter });
  if (blocks.length === 0) return [source];

  // Usable A4 height in pt (841.89pt - 2 * margin - header/footer)
  const marginPt = (options.marginMm / 25.4) * 72;
  const usableHeight = Math.max(420, 841.89 - marginPt * 2 - 48);

  const pages: ExportBlock[][] = [[]];
  let currentHeight = 0;

  const estimateBlockHeight = (block: ExportBlock): number => {
    switch (block.kind) {
      case "frontmatter":
        return 36 + block.properties.length * 20;
      case "heading":
        return block.level === 1 ? 46 : block.level === 2 ? 36 : 28;
      case "paragraph": {
        const lines = Math.max(1, Math.ceil(block.raw.length / 76));
        return lines * 18 + 12;
      }
      case "blockquote":
        return Math.max(1, block.lines.length) * 18 + 18;
      case "callout":
        return 34 + Math.max(1, block.lines.length) * 18 + 16;
      case "code":
        return 26 + block.code.split("\n").length * 15 + 16;
      case "list":
        return block.items.length * 22 + 12;
      case "table":
        return 34 + block.rows.length * 26 + 16;
      case "image":
        return Math.min(320, block.width ? Math.round(block.width * 0.62) : 220) + 20;
      case "rule":
        return 22;
      case "pagebreak":
        return usableHeight;
    }
  };

  for (const block of blocks) {
    if (block.kind === "pagebreak") {
      if (pages[pages.length - 1].length > 0) {
        pages.push([]);
        currentHeight = 0;
      }
      continue;
    }
    const h = estimateBlockHeight(block);
    if (currentHeight > 0 && currentHeight + h > usableHeight) {
      pages.push([block]);
      currentHeight = h;
    } else {
      pages[pages.length - 1].push(block);
      currentHeight += h;
    }
  }

  // Reconstruct clean Markdown per A4 page so TextView renders each sheet faithfully
  return pages
    .filter((p) => p.length > 0)
    .map((pageBlocks, idx) => {
      const mdParts: string[] = [];
      for (const b of pageBlocks) {
        switch (b.kind) {
          case "frontmatter":
            if (idx === 0 && rawYaml) {
              mdParts.push(`---\n${rawYaml}\n---`);
            }
            break;
          case "heading":
            mdParts.push(`${"#".repeat(b.level)} ${b.raw}`);
            break;
          case "paragraph":
            mdParts.push(b.raw);
            break;
          case "blockquote":
            mdParts.push(b.lines.map((l) => `> ${l}`).join("\n"));
            break;
          case "callout":
            mdParts.push([`> [!${b.calloutType}] ${b.title}`, ...b.lines.map((l) => `> ${l}`)].join("\n"));
            break;
          case "code":
            mdParts.push(`\`\`\`${b.language}\n${b.code}\n\`\`\``);
            break;
          case "list":
            mdParts.push(
              b.items
                .map((item, j) => {
                  const pad = "  ".repeat(item.indent);
                  const marker = b.ordered ? `${j + 1}. ` : "- ";
                  const box = item.checked !== undefined ? (item.checked ? "[x] " : "[ ] ") : "";
                  return `${pad}${marker}${box}${item.text}`;
                })
                .join("\n"),
            );
            break;
          case "table": {
            const header = `| ${b.headers.join(" | ")} |`;
            const sep = `| ${b.alignments.map((a) => (a === "center" ? ":---:" : a === "right" ? "---:" : "---")).join(" | ")} |`;
            const rows = b.rows.map((r) => `| ${r.join(" | ")} |`);
            mdParts.push([header, sep, ...rows].join("\n"));
            break;
          }
          case "image":
            mdParts.push(b.width ? `![${b.alt}|${b.width}](${b.src})` : `![${b.alt}](${b.src})`);
            break;
          case "rule":
            mdParts.push("---");
            break;
          case "pagebreak":
            break;
        }
      }
      return mdParts.join("\n\n") || body;
    });
}
