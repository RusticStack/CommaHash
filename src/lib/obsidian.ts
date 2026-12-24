import { MarkdownNative, type NativeFrontmatterProp } from "commahash-native";
import type { ColorToken, IconName } from "../ui/Icon";

/* ── Obsidian Callout Definitions (all 13 families + aliases) ── */

export type CalloutTone = "info" | "tip" | "success" | "warning" | "danger" | "example" | "quote";

export interface CalloutSpec {
  label: string;
  tone: CalloutTone;
  accentToken: ColorToken;
  icon: IconName;
}

const CALLOUT_DEFS: Record<string, CalloutSpec> = {
  note: { label: "Note", tone: "info", accentToken: "info", icon: "edit" },
  abstract: { label: "Abstract", tone: "tip", accentToken: "tip", icon: "bookOpen" },
  summary: { label: "Summary", tone: "tip", accentToken: "tip", icon: "bookOpen" },
  tldr: { label: "TL;DR", tone: "tip", accentToken: "tip", icon: "bookOpen" },
  info: { label: "Info", tone: "info", accentToken: "info", icon: "info" },
  todo: { label: "Todo", tone: "info", accentToken: "info", icon: "listChecks" },
  tip: { label: "Tip", tone: "tip", accentToken: "tip", icon: "flame" },
  hint: { label: "Hint", tone: "tip", accentToken: "tip", icon: "flame" },
  important: { label: "Important", tone: "tip", accentToken: "tip", icon: "sparkles" },
  success: { label: "Success", tone: "success", accentToken: "success", icon: "checkCircle" },
  check: { label: "Check", tone: "success", accentToken: "success", icon: "checkCircle" },
  done: { label: "Done", tone: "success", accentToken: "success", icon: "checkCircle" },
  question: { label: "Question", tone: "warning", accentToken: "warning", icon: "helpCircle" },
  help: { label: "Help", tone: "warning", accentToken: "warning", icon: "helpCircle" },
  faq: { label: "FAQ", tone: "warning", accentToken: "warning", icon: "helpCircle" },
  warning: { label: "Warning", tone: "warning", accentToken: "warning", icon: "alertTriangle" },
  caution: { label: "Caution", tone: "warning", accentToken: "warning", icon: "alertTriangle" },
  attention: { label: "Attention", tone: "warning", accentToken: "warning", icon: "alertTriangle" },
  failure: { label: "Failure", tone: "danger", accentToken: "danger", icon: "xCircle" },
  fail: { label: "Fail", tone: "danger", accentToken: "danger", icon: "xCircle" },
  missing: { label: "Missing", tone: "danger", accentToken: "danger", icon: "xCircle" },
  danger: { label: "Danger", tone: "danger", accentToken: "danger", icon: "alertCircle" },
  error: { label: "Error", tone: "danger", accentToken: "danger", icon: "alertCircle" },
  bug: { label: "Bug", tone: "danger", accentToken: "danger", icon: "bug" },
  example: { label: "Example", tone: "example", accentToken: "example", icon: "list" },
  quote: { label: "Quote", tone: "quote", accentToken: "quote", icon: "quote" },
  cite: { label: "Cite", tone: "quote", accentToken: "quote", icon: "quote" },
};

/** Text that YAML would take for something else, or cut, if it stood without quotes. */
const RE_YAML_NEEDS_QUOTES = /^[*&@!|>%`"']|^[-?](\s|$)|^\s|\s$|[:[\]{}#\r\n]/;

export function resolveCalloutSpec(rawType: string): CalloutSpec {
  const key = rawType.trim().toLowerCase();
  return (
    CALLOUT_DEFS[key] ?? {
      label: rawType ? rawType.charAt(0).toUpperCase() + rawType.slice(1) : "Note",
      tone: "info",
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

const yamlText = (text: string) => (RE_YAML_NEEDS_QUOTES.test(text) ? JSON.stringify(text) : text);

export function serializeFrontmatter(properties: FrontmatterProperty[]): string {
  const lines = properties.flatMap(({ key, value }) =>
    Array.isArray(value)
      ? [`${yamlText(key)}:`, ...value.map((item) => `  - ${yamlText(item)}`)]
      : [`${yamlText(key)}: ${typeof value === "string" ? yamlText(value) : value}`],
  );
  return lines.join("\n");
}

/** Sets one property in YAML text, or takes it out with `null`. Every other line stays as the user wrote it. */
export function editYamlProperty(yaml: string, key: string, value: FrontmatterProperty["value"] | null): string {
  const lines = yaml === "" ? [] : yaml.split("\n");
  const written = [key, JSON.stringify(key), `'${key.replaceAll("'", "''")}'`];
  const isKey = (line: string) => written.some((k) => line.startsWith(k) && /^\s*:(\s|$)/.test(line.slice(k.length)));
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

/* ── Reading Statistics (Native Rust) ── */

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
