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

/* ── Hoisted Module-Level RegExps (never compiled inside loops) ── */

const RE_NUM_SCALAR = /^-?\d+(\.\d+)?$/;
const RE_YAML_KEY = /^([A-Za-z0-9_.-]+)\s*:\s*(.*)$/;
const RE_YAML_LIST_ITEM = /^\s+-\s+/;
const RE_YAML_NEEDS_QUOTE_ARR = /[:[\]{}#,]/;
const RE_YAML_NEEDS_QUOTE_STR = /[:[\]{}#]/;
const RE_INLINE_COMMENT = /%%[^%]*%%/g;
const RE_FENCE_START = /^(\s*)(`{3,}|~{3,})/;
const RE_FENCE_TRIMMED = /^(`{3,}|~{3,})(.*)$/;
const RE_FENCE_CLOSE_TICK = /^\s*`{3,}\s*$/;
const RE_FENCE_CLOSE_TILDE = /^\s*~{3,}\s*$/;
const RE_PAGEBREAK = /^\s*(?:---pagebreak---|<!--\s*pagebreak\s*-->|\\pagebreak)\s*$/i;
const RE_CALLOUT_PREVIEW = /^>\s*\[!([A-Za-z0-9_-]+)\]([+-])?(?:\s+(.*))?$/;
const RE_CALLOUT_BLOCK = /^>\s*\[!([A-Za-z0-9_-]+)\][+-]?(?:\s+(.*))?$/;
const RE_QUOTE_PREFIX = /^>\s?/;
const RE_INDENT_QUOTE_PREFIX = /^\s*>\s?/;
const RE_TASK_LINE = /^(\s*(?:[-*+]|\d+\.)\s+\[)([ xX])(\]\s.*)$/;
const RE_HEADING = /^(#{1,6})\s+(.+?)\s*#*$/;
const RE_HR = /^(?:[-*_]\s*){3,}$/;
const RE_MD_IMG = /^!\[([^\]]*)\]\(([^)\s]+)(?:\s+"[^"]*")?\)$/;
const RE_OBS_IMG = /^!\[\[([^\]|]+)(?:\|([^\]]+))?\]\]$/;
const RE_IMG_EXT = /\.(png|jpe?g|gif|webp|svg|bmp)$/i;
const RE_TABLE_SEP = /^\s*\|?\s*:?-{2,}:?\s*(?:\|\s*:?-{2,}:?\s*)+\|?\s*$/;
const RE_LIST_ITEM = /^(\s*)(?:([-*+])|(\d+)\.)\s+(.*)$/;
const RE_LIST_PREFIX = /^(?:[-*+]|\d+\.)\s+/;
const RE_TASK_PREFIX = /^\[([ xX])\]\s+(.*)$/;
const RE_WIDTH_DIGITS = /^(\d+)/;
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

interface FrontmatterBounds {
  startOffset: number;
  yamlStart: number;
  yamlEnd: number;
  bodyStart: number;
}

/** O(1) prefix + indexOf scanner for YAML frontmatter bounds (avoids regex over full file). */
function findFrontmatterBounds(markdown: string): FrontmatterBounds | null {
  const len = markdown.length;
  const start = len > 0 && markdown.charCodeAt(0) === 0xfeff ? 1 : 0;
  if (len - start < 7) return null;
  // Must start with "---"
  if (
    markdown.charCodeAt(start) !== 45 ||
    markdown.charCodeAt(start + 1) !== 45 ||
    markdown.charCodeAt(start + 2) !== 45
  ) {
    return null;
  }
  let yamlStart = start + 3;
  if (markdown.charCodeAt(yamlStart) === 13 && markdown.charCodeAt(yamlStart + 1) === 10) {
    yamlStart += 2;
  } else if (markdown.charCodeAt(yamlStart) === 10) {
    yamlStart += 1;
  } else {
    return null;
  }

  let searchPos = yamlStart;
  while (searchPos < len) {
    const nl = markdown.indexOf("\n", searchPos);
    const lineEnd = nl === -1 ? len : nl;
    const contentEnd = lineEnd > searchPos && markdown.charCodeAt(lineEnd - 1) === 13 ? lineEnd - 1 : lineEnd;
    if (
      contentEnd - searchPos === 3 &&
      markdown.charCodeAt(searchPos) === 45 &&
      markdown.charCodeAt(searchPos + 1) === 45 &&
      markdown.charCodeAt(searchPos + 2) === 45
    ) {
      // Closing "---" found; strip trailing newline before closing fence
      let yamlEnd = searchPos - 1;
      if (yamlEnd > yamlStart && markdown.charCodeAt(yamlEnd - 1) === 13) yamlEnd--;
      const bodyStart = nl === -1 ? len : nl + 1;
      return { startOffset: start, yamlStart, yamlEnd: Math.max(yamlStart, yamlEnd), bodyStart };
    }
    if (nl === -1) break;
    searchPos = nl + 1;
  }
  return null;
}

/** Fast O(1) slice returning only the raw YAML frontmatter header (or null) without slicing the body. */
export function extractRawFrontmatterYaml(markdown: string): string | null {
  const bounds = findFrontmatterBounds(markdown);
  if (!bounds) return null;
  return markdown.slice(bounds.yamlStart, bounds.yamlEnd);
}

function parseYamlScalar(raw: string): string | boolean | number {
  const trimmed = raw.trim();
  if (trimmed === "true") return true;
  if (trimmed === "false") return false;
  if (RE_NUM_SCALAR.test(trimmed)) return Number(trimmed);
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
    const trimmed = line.trim();
    if (!trimmed || trimmed.charCodeAt(0) === 35) {
      i++;
      continue;
    }
    const match = RE_YAML_KEY.exec(line);
    if (!match) {
      i++;
      continue;
    }
    const key = match[1];
    const rest = match[2].trim();

    if (rest.startsWith("[") && rest.endsWith("]")) {
      const inner = rest.slice(1, -1).trim();
      const items = inner ? inner.split(",").map((s) => String(parseYamlScalar(s))) : [];
      props.push({ key, value: items });
      i++;
    } else if (rest === "") {
      const items: string[] = [];
      let j = i + 1;
      while (j < lines.length && RE_YAML_LIST_ITEM.test(lines[j])) {
        const itemText = lines[j].replace(RE_YAML_LIST_ITEM, "");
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
  const bounds = findFrontmatterBounds(markdown);
  if (!bounds) {
    const body = markdown.length > 0 && markdown.charCodeAt(0) === 0xfeff ? markdown.slice(1) : markdown;
    return { properties: [], rawYaml: null, body };
  }
  const rawYaml = markdown.slice(bounds.yamlStart, bounds.yamlEnd);
  const body = markdown.slice(bounds.bodyStart);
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

export function combineFrontmatter(rawYaml: string | null, body: string): string {
  if (rawYaml === null || rawYaml.trim() === "") return body;
  const cleanBody =
    body.length > 0 && body.charCodeAt(0) === 13 && body.charCodeAt(1) === 10
      ? body.slice(2)
      : body.length > 0 && body.charCodeAt(0) === 10
        ? body.slice(1)
        : body;
  return `---\n${rawYaml.trim()}\n---\n\n${cleanBody}`;
}

/* ── Fast Line Splitting without Regex ── */

function splitLinesFast(text: string): string[] {
  const len = text.length;
  const lines: string[] = [];
  let start = 0;
  while (start <= len) {
    const nl = text.indexOf("\n", start);
    if (nl === -1) {
      lines.push(start < len && text.charCodeAt(len - 1) === 13 ? text.slice(start, len - 1) : text.slice(start));
      break;
    }
    const end = nl > start && text.charCodeAt(nl - 1) === 13 ? nl - 1 : nl;
    lines.push(text.slice(start, end));
    start = nl + 1;
  }
  return lines;
}

/* ── Obsidian Markdown Preprocessing for TextView ── */

/**
 * Strips Obsidian `%%comments%%`, converts Obsidian `> [!type](+|-)? Title` callouts
 * to `:::callout` containers (supporting all 13 Obsidian types + fold state),
 * and turns explicit page breaks into `:::pagebreak` blocks.
 * Respects fenced code blocks so code examples remain untouched.
 */
export function preprocessObsidianForPreview(markdown: string): string {
  // O(N) C-level indexOf fast path: if none of the Obsidian preprocessing markers appear, return as-is!
  if (
    markdown.indexOf("%%") === -1 &&
    markdown.indexOf("[!") === -1 &&
    markdown.indexOf("pagebreak") === -1 &&
    markdown.indexOf("PAGEBREAK") === -1
  ) {
    return markdown;
  }

  const lines = splitLinesFast(markdown);
  const lineCount = lines.length;
  const out = new Array<string>();
  let inFence = false;
  let fenceCharCode = 0;
  let inCommentBlock = false;
  let i = 0;

  while (i < lineCount) {
    const line = lines[i];

    // Check first non-whitespace char to avoid running regexes on plain lines
    let firstNonWs = 0;
    const lLen = line.length;
    while (firstNonWs < lLen && line.charCodeAt(firstNonWs) <= 32) firstNonWs++;
    const ch = firstNonWs < lLen ? line.charCodeAt(firstNonWs) : 0;

    // Fenced code blocks (` = 96, ~ = 126)
    if ((ch === 96 || ch === 126) && !inCommentBlock) {
      const fenceMatch = RE_FENCE_START.exec(line);
      if (fenceMatch) {
        const markerCode = fenceMatch[2].charCodeAt(0);
        if (!inFence) {
          inFence = true;
          fenceCharCode = markerCode;
        } else if (markerCode === fenceCharCode) {
          inFence = false;
          fenceCharCode = 0;
        }
        out.push(line);
        i++;
        continue;
      }
    }

    if (inFence) {
      out.push(line);
      i++;
      continue;
    }

    // Multiline Obsidian comments %% ... %%
    if (inCommentBlock) {
      if (line.indexOf("%%") !== -1) {
        inCommentBlock = false;
      }
      i++;
      continue;
    }
    if (ch === 37 && lLen - firstNonWs >= 2 && line.trim() === "%%") {
      inCommentBlock = true;
      i++;
      continue;
    }

    // Only run comment strip regex if "%%" is present on this line
    const cleaned = line.indexOf("%%") !== -1 ? line.replace(RE_INLINE_COMMENT, "") : line;

    // Explicit page break markers (- = 45, < = 60, \ = 92)
    if ((ch === 45 || ch === 60 || ch === 92) && RE_PAGEBREAK.test(cleaned)) {
      out.push(":::pagebreak", ":::");
      i++;
      continue;
    }

    // Obsidian callout block: starts with '>' (62)
    if (ch === 62 && cleaned.charCodeAt(0) === 62 && cleaned.indexOf("[!") !== -1) {
      const calloutStart = RE_CALLOUT_PREVIEW.exec(cleaned);
      if (calloutStart) {
        const rawType = calloutStart[1];
        const fold = calloutStart[2] ?? "";
        const customTitle = (calloutStart[3] ?? "").trim();
        const spec = resolveCalloutSpec(rawType);
        const title = (customTitle || spec.label).replace(/[[\]]/g, "");
        const rawLower = rawType.toLowerCase();
        const attrs = fold ? `{type=${rawLower} fold=${fold}}` : `{type=${rawLower}}`;
        out.push(`:::callout[${title}]${attrs}`);
        i++;
        while (i < lineCount && lines[i].charCodeAt(0) === 62) {
          let b = lines[i].replace(RE_QUOTE_PREFIX, "");
          if (b.indexOf("%%") !== -1) b = b.replace(RE_INLINE_COMMENT, "");
          out.push(b);
          i++;
        }
        out.push(":::");
        continue;
      }
    }

    out.push(cleaned);
    i++;
  }

  return out.join("\n");
}

/** Toggles the N-th Markdown task checkbox (`- [ ]` <-> `- [x]`) in source text. */
export function toggleTaskInMarkdown(markdown: string, targetIndex: number, checked: boolean): string {
  const lines = splitLinesFast(markdown);
  let inFence = false;
  let count = 0;

  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    let p = 0;
    while (p < line.length && line.charCodeAt(p) <= 32) p++;
    if (p >= line.length) continue;
    const c = line.charCodeAt(p);
    if (c === 96 || c === 126) {
      if (RE_FENCE_START.test(line)) {
        inFence = !inFence;
        continue;
      }
    }
    if (inFence) continue;
    // Task line must start with -, *, +, or digit and contain '['
    if ((c === 45 || c === 42 || c === 43 || (c >= 48 && c <= 57)) && line.indexOf("[", p) !== -1) {
      const match = RE_TASK_LINE.exec(line);
      if (match) {
        if (count === targetIndex) {
          lines[i] = `${match[1]}${checked ? "x" : " "}${match[3]}`;
          return lines.join("\n");
        }
        count++;
      }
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
  const bounds = findFrontmatterBounds(markdown);
  const startOffset = bounds
    ? bounds.bodyStart
    : markdown.length > 0 && markdown.charCodeAt(0) === 0xfeff
      ? 1
      : 0;
  const headings: DocumentHeading[] = [];
  const len = markdown.length;
  let inFence = false;
  let lineNum = 1;
  let pos = startOffset;

  while (pos < len) {
    const nl = markdown.indexOf("\n", pos);
    const lineEnd = nl === -1 ? len : nl;
    const end = lineEnd > pos && markdown.charCodeAt(lineEnd - 1) === 13 ? lineEnd - 1 : lineEnd;

    let p = pos;
    while (p < end && markdown.charCodeAt(p) <= 32) p++;
    if (p < end) {
      const c = markdown.charCodeAt(p);
      if (c === 96 || c === 126) {
        if (p + 2 < end && markdown.charCodeAt(p + 1) === c && markdown.charCodeAt(p + 2) === c) {
          inFence = !inFence;
        }
      } else if (!inFence && p === pos && c === 35) {
        // Starts with '#' at column 0
        const line = markdown.slice(pos, end);
        const match = RE_HEADING.exec(line);
        if (match) {
          const text = match[2].trim();
          headings.push({
            level: match[1].length,
            text,
            anchor: slugifyHeading(text),
            line: lineNum,
          });
        }
      }
    }

    if (nl === -1) break;
    pos = nl + 1;
    lineNum++;
  }
  return headings;
}

export interface DocumentStats {
  words: number;
  characters: number;
  lines: number;
  readingMinutes: number;
}

const RE_NON_WS_RUN = /\S+/g;

/**
 * C-native regex/split word, line, and character counter optimized for QuickJS.
 * Counts words and lines in compiled C (~9ms for 232KB docs vs 172ms legacy).
 */
export function computeDocumentStats(source: string): DocumentStats {
  const len = source.length;
  if (len === 0) {
    return { words: 0, characters: 0, lines: 0, readingMinutes: 1 };
  }

  const bounds = findFrontmatterBounds(source);
  const bodyStart = bounds
    ? bounds.bodyStart
    : source.charCodeAt(0) === 0xfeff
      ? 1
      : 0;
  const body = bodyStart === 0 ? source : source.slice(bodyStart);
  const matches = body.match(RE_NON_WS_RUN);
  const words = matches ? matches.length : 0;
  const lines = source.split("\n").length;
  const characters = len - bodyStart;
  const readingMinutes = Math.max(1, Math.ceil(words / 220));
  return { words, characters, lines, readingMinutes };
}

export interface ReadingSectionChunk {
  key: string;
  markdown: string;
  taskOffset: number;
  hasFrontmatter: boolean;
}

/**
 * Splits large Markdown/Obsidian documents into virtualizable top-level heading/section chunks
 * for `<List>` rendering in Reading View while preserving exact global task-checkbox indices
 * and fenced code block boundaries.
 */
export function splitMarkdownIntoReadingChunks(source: string, targetChunkChars = 3200): ReadingSectionChunk[] {
  const bounds = findFrontmatterBounds(source);
  const bodyStart = bounds ? bounds.bodyStart : 0;
  const lines = splitLinesFast(source);
  const lineCount = lines.length;

  // Locate the line index where body begins (after frontmatter)
  let bodyStartLine = 0;
  if (bodyStart > 0) {
    let charAcc = 0;
    for (let i = 0; i < lineCount; i++) {
      charAcc += lines[i].length + 1;
      if (charAcc >= bodyStart) {
        bodyStartLine = i + 1;
        break;
      }
    }
  }

  const chunks: ReadingSectionChunk[] = [];
  let chunkLines: string[] = [];
  let chunkChars = 0;
  let chunkTaskOffset = 0;
  let globalTaskCount = 0;
  let inFence = false;
  let fenceCharCode = 0;

  const flushChunk = () => {
    if (chunkLines.length === 0) return;
    const isFirst = chunks.length === 0;
    chunks.push({
      key: `sec-${chunks.length}`,
      markdown: chunkLines.join("\n"),
      taskOffset: chunkTaskOffset,
      hasFrontmatter: isFirst && bounds !== null,
    });
    chunkLines = [];
    chunkChars = 0;
    chunkTaskOffset = globalTaskCount;
  };

  for (let i = 0; i < lineCount; i++) {
    const line = lines[i];
    if (i < bodyStartLine) {
      chunkLines.push(line);
      chunkChars += line.length + 1;
      continue;
    }

    let p = 0;
    while (p < line.length && line.charCodeAt(p) <= 32) p++;
    const ch = p < line.length ? line.charCodeAt(p) : 0;

    if (ch === 96 || ch === 126) {
      const m = RE_FENCE_START.exec(line);
      if (m) {
        const mc = m[2].charCodeAt(0);
        if (!inFence) {
          inFence = true;
          fenceCharCode = mc;
        } else if (mc === fenceCharCode) {
          inFence = false;
          fenceCharCode = 0;
        }
      }
    }

    // Split cleanly before top-level/secondary headings once chunk reaches target size
    if (
      !inFence &&
      chunkChars >= targetChunkChars &&
      p === 0 &&
      ch === 35 &&
      RE_HEADING.test(line)
    ) {
      flushChunk();
    }

    // Track task checkboxes outside fences so chunk clicks toggle the exact global task index
    if (!inFence && (ch === 45 || ch === 42 || ch === 43 || (ch >= 48 && ch <= 57)) && line.indexOf("[", p) !== -1) {
      if (RE_TASK_LINE.test(line)) {
        globalTaskCount++;
      }
    }

    chunkLines.push(line);
    chunkChars += line.length + 1;
  }

  flushChunk();
  return chunks.length > 0
    ? chunks
    : [{ key: "sec-0", markdown: source, taskOffset: 0, hasFrontmatter: bounds !== null }];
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
  // Fast path: plain text with no Markdown inline sigils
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

function splitTableRow(line: string): string[] {
  let start = 0;
  let end = line.length;
  while (start < end && line.charCodeAt(start) <= 32) start++;
  while (end > start && line.charCodeAt(end - 1) <= 32) end--;
  if (start < end && line.charCodeAt(start) === 124) start++;
  if (end > start && line.charCodeAt(end - 1) === 124) end--;

  // Fast path: no escaped pipes
  if (line.indexOf("\\|", start) === -1) {
    const cells: string[] = [];
    let seg = start;
    while (seg <= end) {
      const pipe = line.indexOf("|", seg);
      if (pipe === -1 || pipe >= end) {
        cells.push(line.slice(seg, end).trim());
        break;
      }
      cells.push(line.slice(seg, pipe).trim());
      seg = pipe + 1;
    }
    return cells;
  }

  const cells: string[] = [];
  let cur = "";
  for (let i = start; i < end; i++) {
    const c = line.charCodeAt(i);
    if (c === 92 && i + 1 < end && line.charCodeAt(i + 1) === 124) {
      cur += "|";
      i++;
    } else if (c === 124) {
      cells.push(cur.trim());
      cur = "";
    } else {
      cur += line[i];
    }
  }
  cells.push(cur.trim());
  return cells;
}

const EMPTY_RUNS: InlineRun[] = [];

/** Parses Markdown + Obsidian conventions into clean blocks for A4 Pagination, PDF Export, and DOCX Export. */
export function parseMarkdownBlocks(
  source: string,
  options?: { includeFrontmatter?: boolean; parseInline?: boolean },
): ExportBlock[] {
  const { properties, body } = extractFrontmatter(source);
  const doInline = options?.parseInline !== false;
  const blocks: ExportBlock[] = [];
  if (options?.includeFrontmatter && properties.length > 0) {
    blocks.push({ kind: "frontmatter", properties });
  }

  const lines = splitLinesFast(body);
  const lineCount = lines.length;
  let i = 0;
  let inComment = false;

  while (i < lineCount) {
    const rawLine = lines[i];

    if (inComment) {
      if (rawLine.indexOf("%%") !== -1) inComment = false;
      i++;
      continue;
    }

    const hasComment = rawLine.indexOf("%%") !== -1;
    if (hasComment && rawLine.trim() === "%%") {
      inComment = true;
      i++;
      continue;
    }

    const line = hasComment ? rawLine.replace(RE_INLINE_COMMENT, "") : rawLine;
    const trimmed = line.trim();

    if (trimmed.length === 0) {
      i++;
      continue;
    }

    const c0 = trimmed.charCodeAt(0);

    // Explicit page break (- = 45, < = 60, \ = 92)
    if ((c0 === 45 || c0 === 60 || c0 === 92) && RE_PAGEBREAK.test(trimmed)) {
      blocks.push({ kind: "pagebreak" });
      i++;
      continue;
    }

    // Fenced code block (` = 96, ~ = 126)
    if (c0 === 96 || c0 === 126) {
      const fence = RE_FENCE_TRIMMED.exec(trimmed);
      if (fence) {
        const closeRe = c0 === 96 ? RE_FENCE_CLOSE_TICK : RE_FENCE_CLOSE_TILDE;
        const restLang = fence[2].trim();
        const sp = restLang.search(/\s/);
        const language = sp === -1 ? restLang : restLang.slice(0, sp);
        const codeLines: string[] = [];
        i++;
        while (i < lineCount && !closeRe.test(lines[i])) {
          codeLines.push(lines[i]);
          i++;
        }
        i++; // skip closing fence
        blocks.push({ kind: "code", language, code: codeLines.join("\n") });
        continue;
      }
    }

    // Heading (# = 35)
    if (c0 === 35) {
      const headingMatch = RE_HEADING.exec(trimmed);
      if (headingMatch) {
        const text = headingMatch[2].trim();
        blocks.push({
          kind: "heading",
          level: headingMatch[1].length,
          runs: doInline ? parseInlineRuns(text) : EMPTY_RUNS,
          raw: text,
        });
        i++;
        continue;
      }
    }

    // Horizontal rule (- = 45, * = 42, _ = 95)
    if ((c0 === 45 || c0 === 42 || c0 === 95) && trimmed.length >= 3 && RE_HR.test(trimmed)) {
      blocks.push({ kind: "rule" });
      i++;
      continue;
    }

    // Standalone image (! = 33)
    if (c0 === 33) {
      const mdImg = RE_MD_IMG.exec(trimmed);
      if (mdImg) {
        const altParts = mdImg[1].split("|");
        const widthMatch = altParts[1] ? RE_WIDTH_DIGITS.exec(altParts[1].trim()) : null;
        blocks.push({
          kind: "image",
          alt: altParts[0].trim(),
          src: mdImg[2].trim(),
          width: widthMatch ? Number(widthMatch[1]) : undefined,
        });
        i++;
        continue;
      }
      const obsImg = RE_OBS_IMG.exec(trimmed);
      if (obsImg) {
        const target = obsImg[1].trim();
        const opt = obsImg[2]?.trim();
        const widthMatch = opt ? RE_WIDTH_DIGITS.exec(opt) : null;
        if (RE_IMG_EXT.test(target)) {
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
    }

    // Callout or Blockquote (> = 62)
    if (c0 === 62) {
      const calloutStart = trimmed.indexOf("[!") !== -1 ? RE_CALLOUT_BLOCK.exec(trimmed) : null;
      if (calloutStart) {
        const rawType = calloutStart[1];
        const spec = resolveCalloutSpec(rawType);
        const title = (calloutStart[2] ?? "").trim() || spec.label;
        const calloutLines: string[] = [];
        i++;
        while (i < lineCount && lines[i].trimStart().charCodeAt(0) === 62) {
          calloutLines.push(lines[i].replace(RE_INDENT_QUOTE_PREFIX, ""));
          i++;
        }
        blocks.push({ kind: "callout", calloutType: rawType.toLowerCase(), title, lines: calloutLines });
        continue;
      }

      const quoteLines: string[] = [];
      while (i < lineCount && lines[i].trimStart().charCodeAt(0) === 62) {
        quoteLines.push(lines[i].replace(RE_INDENT_QUOTE_PREFIX, ""));
        i++;
      }
      blocks.push({ kind: "blockquote", lines: quoteLines });
      continue;
    }

    // GFM Table (header row + separator row)
    if (
      trimmed.indexOf("|") !== -1 &&
      i + 1 < lineCount &&
      lines[i + 1].indexOf("-") !== -1 &&
      RE_TABLE_SEP.test(lines[i + 1])
    ) {
      const headers = splitTableRow(line);
      const alignCells = splitTableRow(lines[i + 1]);
      const colCount = headers.length;
      const alignments = new Array<"left" | "center" | "right">(colCount);
      for (let c = 0; c < colCount; c++) {
        const cell = alignCells[c] ?? "---";
        if (cell.startsWith(":") && cell.endsWith(":")) alignments[c] = "center";
        else if (cell.endsWith(":")) alignments[c] = "right";
        else alignments[c] = "left";
      }
      const rows: string[][] = [];
      i += 2;
      while (i < lineCount) {
        const rowLine = lines[i];
        if (rowLine.indexOf("|") === -1) break;
        if (rowLine.trim().length === 0) break;
        const r = splitTableRow(rowLine);
        while (r.length < colCount) r.push("");
        rows.push(r.length > colCount ? r.slice(0, colCount) : r);
        i++;
      }
      blocks.push({ kind: "table", headers, rows, alignments });
      continue;
    }

    // List (bullet, ordered, or task list: -, *, +, or digit)
    if (c0 === 45 || c0 === 42 || c0 === 43 || (c0 >= 48 && c0 <= 57)) {
      const listMatch = RE_LIST_ITEM.exec(line);
      if (listMatch) {
        const ordered = Boolean(listMatch[3]);
        const items: { text: string; runs: InlineRun[]; checked?: boolean; indent: number }[] = [];
        while (i < lineCount) {
          const m = RE_LIST_ITEM.exec(lines[i]);
          if (!m) break;
          const indent = Math.floor(m[1].length / 2);
          let itemText = m[4];
          let checked: boolean | undefined;
          if (itemText.charCodeAt(0) === 91) {
            const task = RE_TASK_PREFIX.exec(itemText);
            if (task) {
              checked = task[1] === "x" || task[1] === "X";
              itemText = task[2];
            }
          }
          items.push({
            text: itemText,
            runs: doInline ? parseInlineRuns(itemText) : EMPTY_RUNS,
            checked,
            indent,
          });
          i++;
        }
        blocks.push({ kind: "list", ordered, items });
        continue;
      }
    }

    // Paragraph (accumulate consecutive plain lines)
    const paraLines: string[] = [trimmed];
    i++;
    while (i < lineCount) {
      const nextRaw = lines[i];
      const nextCleaned = nextRaw.indexOf("%%") !== -1 ? nextRaw.replace(RE_INLINE_COMMENT, "") : nextRaw;
      const next = nextCleaned.trim();
      if (next.length === 0) break;
      const nc = next.charCodeAt(0);
      if (
        nc === 35 || // #
        nc === 62 || // >
        ((nc === 96 || nc === 126) && RE_FENCE_TRIMMED.test(next)) ||
        ((nc === 45 || nc === 42 || nc === 95) && next.length >= 3 && RE_HR.test(next)) ||
        ((nc === 45 || nc === 42 || nc === 43 || (nc >= 48 && nc <= 57)) && RE_LIST_PREFIX.test(next)) ||
        (nc === 33 && next.charCodeAt(1) === 91) ||
        ((nc === 45 || nc === 60 || nc === 92) && RE_PAGEBREAK.test(next))
      ) {
        break;
      }
      paraLines.push(next);
      i++;
    }
    const raw = paraLines.length === 1 ? paraLines[0] : paraLines.join(" ");
    blocks.push({ kind: "paragraph", runs: doInline ? parseInlineRuns(raw) : EMPTY_RUNS, raw });
  }

  return blocks;
}

function countNewlines(text: string): number {
  let count = 1;
  let idx = text.indexOf("\n");
  while (idx !== -1) {
    count++;
    idx = text.indexOf("\n", idx + 1);
  }
  return count;
}

/** Splits Markdown into A4 page chunks (respecting explicit breaks + realistic content budget). */
export function paginateMarkdownForA4(
  source: string,
  options: { marginMm: number; includeFrontmatter: boolean },
): string[] {
  const rawYaml = extractRawFrontmatterYaml(source);
  const blocks = parseMarkdownBlocks(source, {
    includeFrontmatter: options.includeFrontmatter,
    parseInline: false,
  });
  if (blocks.length === 0) return [source];

  // Usable A4 height in pt (841.89pt - 2 * margin - header/footer)
  const marginPt = (options.marginMm / 25.4) * 72;
  const usableHeight = Math.max(420, 841.89 - marginPt * 2 - 48);

  const pages: ExportBlock[][] = [[]];
  let currentHeight = 0;

  for (let bi = 0; bi < blocks.length; bi++) {
    const block = blocks[bi];
    if (block.kind === "pagebreak") {
      if (pages[pages.length - 1].length > 0) {
        pages.push([]);
        currentHeight = 0;
      }
      continue;
    }

    let h = 22;
    switch (block.kind) {
      case "frontmatter":
        h = 36 + block.properties.length * 20;
        break;
      case "heading":
        h = block.level === 1 ? 46 : block.level === 2 ? 36 : 28;
        break;
      case "paragraph":
        h = Math.max(1, Math.ceil(block.raw.length / 76)) * 18 + 12;
        break;
      case "blockquote":
        h = Math.max(1, block.lines.length) * 18 + 18;
        break;
      case "callout":
        h = 34 + Math.max(1, block.lines.length) * 18 + 16;
        break;
      case "code":
        h = 26 + countNewlines(block.code) * 15 + 16;
        break;
      case "list":
        h = block.items.length * 22 + 12;
        break;
      case "table":
        h = 34 + block.rows.length * 26 + 16;
        break;
      case "image":
        h = Math.min(320, block.width ? Math.round(block.width * 0.62) : 220) + 20;
        break;
      case "rule":
        h = 22;
        break;
    }

    if (currentHeight > 0 && currentHeight + h > usableHeight) {
      pages.push([block]);
      currentHeight = h;
    } else {
      pages[pages.length - 1].push(block);
      currentHeight += h;
    }
  }

  // Reconstruct clean Markdown per A4 page so TextView renders each sheet faithfully
  const result: string[] = [];
  for (let idx = 0; idx < pages.length; idx++) {
    const pageBlocks = pages[idx];
    if (pageBlocks.length === 0) continue;
    const mdParts: string[] = [];
    for (let j = 0; j < pageBlocks.length; j++) {
      const b = pageBlocks[j];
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
              .map((item, k) => {
                const pad = item.indent > 0 ? "  ".repeat(item.indent) : "";
                const marker = b.ordered ? `${k + 1}. ` : "- ";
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
    if (mdParts.length > 0) result.push(mdParts.join("\n\n"));
  }
  return result.length > 0 ? result : [source];
}
