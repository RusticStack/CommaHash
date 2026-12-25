/**
 * Keeps a Markdown file intact while it is edited in the Live rich-text editor.
 *
 * The rich editor only knows standard Markdown: it writes the whole document back in its own style,
 * escaping `[[wikilinks]]`, `> [!callouts]`, HTML / MDX tags and math, and dropping footnote marks and
 * link definitions. Saving that text would rewrite every note a user touches. The bridge remembers which
 * source line each serialized line came from, so untouched lines keep the user's exact text and only
 * edited lines are converted, in Obsidian syntax.
 */

export interface LiveMarkdownOptions {
  /** What the rich editor's serializer writes for a piece of Markdown. */
  canonicalize: (markdown: string) => string;
  /** A URI the editor can load for an image source, or null to leave the source as it is. */
  resolveImage?: (src: string) => string | null;
}

interface SerializedLine {
  text: string;
  /** Blank lines before it (outside code). */
  gap: number;
  /** Inside (or delimiting) a fenced code block, where nothing is escaped. */
  code: boolean;
  /** The indentation of the fence the line belongs to. */
  fenceIndent: number;
  /** Inside a `$$` math block, where backslashes are the formula's own. */
  math: boolean;
}

interface SourceLine {
  text: string;
  /** The exact blank lines before it. */
  gap: string[];
  code: boolean;
}

/** A run of source lines and the serialized lines the editor writes for them. */
interface Unit {
  ser: SerializedLine[];
  src: string[];
  gap: string[];
  /** For an edited line: its source with every escape removed, as the line it replaces was written. */
  bare?: string;
}

const RE_FENCE = /^(\s*(?:>\s?)*\s*)(`{3,}|~{3,})(.*)$/;
const RE_LIST = /^(\s*)([-*+]|\d{1,9}[.)])(?=\s|$)/;
const RE_DEFINITION = /^\s{0,3}\[[^\]]+\]:\s*\S/;
const RE_TABLE_RULE = /^\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?$/;
const RE_IMAGE = /!\[((?:\\.|[^\]\\])*)\]\(\s*(<[^>]*>|[^\s()]+(?:\([^\s()]*\)[^\s()]*)*)((?:\s+"[^"]*")?)\s*\)/g;
/** Obsidian's embedded image: `![[picture.png|300]]`. */
const RE_IMAGE_EMBED = /!\[\[([^[\]|#\\]+\.(?:png|jpe?g|gif|webp|bmp|svg|avif))(?:\\?\|([^[\]]*))?\]\]/gi;
/** A space or tab at the edge of a line, as the editor's serializer writes it. */
const RE_SPACE_ENTITY = /(?<!\\)&#(32|9);/g;
const RE_ESCAPED_PUNCTUATION = /\\([!-/:-@[-`{-~])/g;

function restoreSpaces(text: string): string {
  return text.includes("&#") ? text.replace(RE_SPACE_ENTITY, (_all, code: string) => (code === "9" ? "\t" : " ")) : text;
}

function indentOf(text: string): number {
  let i = 0;
  while (i < text.length && (text[i] === " " || text[i] === "\t")) i++;
  return i;
}

/** Tracks fenced code blocks line by line. */
function fenceTracker() {
  let open: { mark: string; length: number; indent: number } | null = null;
  return (line: string): { code: boolean; indent: number } => {
    const m = RE_FENCE.exec(line);
    if (open) {
      const indent = open.indent;
      if (m && m[2][0] === open.mark && m[2].length >= open.length && m[3].trim() === "") open = null;
      return { code: true, indent };
    }
    if (m && !(m[2][0] === "`" && m[3].includes("`"))) {
      open = { mark: m[2][0], length: m[2].length, indent: indentOf(line) };
      return { code: true, indent: open.indent };
    }
    return { code: false, indent: 0 };
  };
}

function splitSerialized(markdown: string): SerializedLine[] {
  const out: SerializedLine[] = [];
  const track = fenceTracker();
  let math = false;
  let gap = 0;
  for (const text of markdown.split("\n")) {
    const { code, indent } = track(text);
    if (!code && text.trim() === "") {
      gap++;
      continue;
    }
    const delimiter = !code && text.trim() === "$$";
    out.push({ text, gap: out.length === 0 ? 0 : gap, code, fenceIndent: indent, math: math && !delimiter });
    if (delimiter) math = !math;
    gap = 0;
  }
  return out;
}

function splitSource(markdown: string): { lines: SourceLine[]; tail: string[] } {
  const lines: SourceLine[] = [];
  const track = fenceTracker();
  let gap: string[] = [];
  for (const text of markdown.split("\n")) {
    const { code } = track(text);
    if (!code && text.trim() === "") {
      gap.push(text);
      continue;
    }
    lines.push({ text, gap, code });
    gap = [];
  }
  return { lines, tail: gap };
}

function mapOutsideCodeSpans(line: string, fn: (part: string) => string): string {
  if (!line.includes("`")) return fn(line);
  let out = "";
  let last = 0;
  const re = /(`+)[^]*?[^`]\1(?!`)/g;
  for (let m = re.exec(line); m; m = re.exec(line)) {
    out += fn(line.slice(last, m.index)) + m[0];
    last = m.index + m[0].length;
  }
  return out + fn(line.slice(last));
}

/** The text of a line without what the serializer may write differently, to pair source and serialized lines. */
function fingerprint(text: string, code: boolean): string {
  if (code) return "c" + text.trim().replace(/^~{3,}/, "```");
  let t = text.trim();
  if (/^([*_-])(\s*\1){2,}$/.test(t)) return "hr";
  if (t.includes("|") && RE_TABLE_RULE.test(t)) return "tr" + t.replace(/^\||\|$/g, "").split("|").length;
  t = restoreSpaces(t)
    .replace(/^(>\s?)+/, (q) => ">".repeat(q.replace(/\s/g, "").length))
    .replace(/^(>*)\s*(?:[-*+]|\d{1,9}[.)])\s+/, "$1-")
    .replace(/^(>*-?)\s*#{1,6}\s+/, "$1")
    .replace(/\s#+$/, "")
    .replace(/\\?\[\^[^\]\\]+\\?\]:?/g, "")
    .replace(/<((?:https?|mailto):[^>\s]+)>/g, "$1")
    .replace(/(!?)\[([^\]]*)\](?:\([^)]*\)|\[[^\]]*\])/g, "$1$2")
    .replace(/&amp;/g, "&")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/^\||\|$/g, "");
  return "t" + t.replace(/[\\*_~\s]/g, "");
}

/** For each item of `b`, the index of the item of `a` it pairs with (in order), or -1. */
function matchSequences(a: string[], b: string[]): Int32Array {
  const map = new Int32Array(b.length).fill(-1);
  const walk = (a0: number, a1: number, b0: number, b1: number): void => {
    while (a0 < a1 && b0 < b1 && a[a0] === b[b0]) map[b0++] = a0++;
    while (a0 < a1 && b0 < b1 && a[a1 - 1] === b[b1 - 1]) map[--b1] = --a1;
    const n = a1 - a0;
    const m = b1 - b0;
    if (n === 0 || m === 0) return;

    if (n * m <= 160_000) {
      const width = m + 1;
      const table = new Uint16Array((n + 1) * width);
      for (let i = n - 1; i >= 0; i--) {
        for (let j = m - 1; j >= 0; j--) {
          table[i * width + j] =
            a[a0 + i] === b[b0 + j]
              ? table[(i + 1) * width + j + 1] + 1
              : Math.max(table[(i + 1) * width + j], table[i * width + j + 1]);
        }
      }
      let i = 0;
      let j = 0;
      while (i < n && j < m) {
        if (a[a0 + i] === b[b0 + j]) map[b0 + j++] = a0 + i++;
        else if (table[(i + 1) * width + j] >= table[i * width + j + 1]) i++;
        else j++;
      }
      return;
    }

    // Large rewrites: split at the lines that occur once on both sides.
    const seen = new Map<string, { a: number; b: number }>();
    for (let i = a0; i < a1; i++) seen.set(a[i], { a: seen.has(a[i]) ? -1 : i, b: -1 });
    for (let j = b0; j < b1; j++) {
      const s = seen.get(b[j]);
      if (s) s.b = s.b === -1 ? j : -2;
    }
    let anchorA = a0;
    let anchorB = b0;
    let found = false;
    for (let i = a0; i < a1; i++) {
      const s = seen.get(a[i])!;
      if (s.a !== i || s.b < anchorB) continue;
      found = true;
      map[s.b] = i;
      walk(anchorA, i, anchorB, s.b);
      anchorA = i + 1;
      anchorB = s.b + 1;
    }
    if (found) walk(anchorA, a1, anchorB, b1);
  };
  walk(0, a.length, 0, b.length);
  return map;
}

function unescapePunctuation(text: string): string {
  return text.replace(RE_ESCAPED_PUNCTUATION, "$1");
}

/** Turns a line the serializer wrote back into the syntax of Obsidian, MDX and math. */
function restoreSyntax({ text: line, math }: SerializedLine, withMath: boolean): string {
  if (math && withMath) return unescapePunctuation(line);
  if (!line.includes("\\") && !line.includes("](http") && !line.includes("&#")) return line;
  if (/^\\-{3}pagebreak-{3}$/i.test(line)) return line.slice(1);
  if (/^\\\\pagebreak$/i.test(line)) return line.slice(1);
  const inTable = line.startsWith("|");
  return mapOutsideCodeSpans(line, (part) => {
    let t = restoreSpaces(part)
      .replace(/^((?:>\s?)+)\\\[!([\w-]+)\\\]/, "$1[!$2]")
      .replace(/(\\?!)?\\\[\\\[((?:(?!\\\]\\\]).)+)\\\]\\\]/g, (_all, bang: string | undefined, inner: string) => {
        const target = unescapePunctuation(inner);
        return (bang ? "!" : "") + "[[" + (inTable ? target.replace(/\|/g, "\\|") : target) + "]]";
      })
      .replace(/\\\[\^([^\]\\\s]+)\\\]/g, "[^$1]")
      .replace(/!\[([^\]]*?)\\\|(\d+(?:x\d+)?)\]\(/g, inTable ? "![$1\\|$2](" : "![$1|$2](")
      .replace(/\[((?:https?):\/\/[^\]\s]+)\]\(([^)\s]+)\)/g, (all, text: string, url: string) =>
        unescapePunctuation(text) === url ? url : all,
      )
      .replace(/\\<(?=[A-Za-z/!])(?!(?:https?|mailto|ftp):)/g, "<")
      .replace(/<[A-Za-z/!][^<>]*>/g, unescapePunctuation)
      .replace(/([A-Za-z0-9])\\_(?=[A-Za-z0-9])/g, "$1_")
      .replace(/^(\s*)\\#(?=[^\s#\\])/, "$1#");
    if (withMath) t = t.replace(/\$[^$]*\\[^$]*\$/g, unescapePunctuation);
    return t;
  });
}

/** Whether two serialized documents say the same: the size of a gap between blocks does not matter. */
function sameSerialized(a: SerializedLine[], b: SerializedLine[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (a[i].text.trimEnd() !== b[i].text.trimEnd()) return false;
    if (i > 0 && a[i].gap > 0 !== b[i].gap > 0) return false;
  }
  return true;
}

function blankLines(count: number): string[] {
  return new Array<string>(count).fill("");
}

export class LiveMarkdownBridge {
  /** What the editor loads: the source with loadable image URIs and footnote marks it keeps as text. */
  readonly editorText: string;

  private readonly options: LiveMarkdownOptions;
  /** Image URIs shown in the editor and the sources they stand for. */
  private readonly imageSources = new Map<string, string>();
  /** The images that stand for Obsidian's embeds in the editor, and how the note writes each. */
  private readonly embeds = new Map<string, string>();
  private source: string;
  private baseline: string | null = null;
  private units: Unit[] | null = null;
  private tail: string[] = [];

  constructor(source: string, options: LiveMarkdownOptions) {
    this.options = options;
    this.source = source;
    this.editorText = this.encode(source);
  }

  /** The serialized form of the document as it was loaded, when the caller already has it. */
  setBaseline(serialized: string): void {
    if (this.units === null) this.baseline = serialized;
  }

  /** Records that the editor shows `uri` for the image the document names `src`. */
  registerImage(uri: string, src: string): void {
    this.imageSources.set(uri, markdownTarget(src));
  }

  /** The Markdown source of the document the editor serialized as `serialized`. */
  merge(serialized: string): string {
    const units = this.units ?? this.align();
    const next = splitSerialized(serialized);
    const old: SerializedLine[] = [];
    const owner: number[] = [];
    for (let u = 0; u < units.length; u++) {
      for (const line of units[u].ser) {
        old.push(line);
        owner.push(u);
      }
    }

    const key = (l: SerializedLine) => (l.code ? "c" : "t") + l.text;
    const map = matchSequences(old.map(key), next.map(key));

    const result: Unit[] = [];
    /** For each result unit: the old unit it is, or -1 for a converted one. */
    const origin: number[] = [];
    let nextOld = 0;
    const flushSilent = (until: number) => {
      // Lines the editor never shows (link and footnote definitions) stay where they are.
      for (; nextOld < until; nextOld++) {
        if (units[nextOld].ser.length === 0) {
          result.push(units[nextOld]);
          origin.push(nextOld);
        }
      }
    };

    let i = 0;
    while (i < next.length) {
      const u = map[i] >= 0 ? owner[map[i]] : -1;
      if (u >= nextOld && this.isIntact(units[u], old, map, next, i)) {
        flushSilent(u);
        const sameGap = next[i].gap === units[u].ser[0].gap;
        result.push(sameGap ? units[u] : { ...units[u], ser: next.slice(i, i + units[u].ser.length), gap: blankLines(next[i].gap) });
        origin.push(u);
        nextOld = u + 1;
        i += units[u].ser.length;
        continue;
      }
      result.push({ ser: [next[i]], src: [], gap: blankLines(next[i].gap) });
      origin.push(-1);
      i++;
    }
    flushSilent(units.length);

    this.convertEdited(result, origin, units);
    this.units = result;
    const lines: string[] = [];
    for (const unit of result) lines.push(...unit.gap, ...unit.src);
    this.source = [...lines, ...this.tail].join("\n");
    return this.source;
  }

  private isIntact(unit: Unit, old: SerializedLine[], map: Int32Array, next: SerializedLine[], at: number): boolean {
    const first = map[at];
    if (old[first] !== unit.ser[0] || at + unit.ser.length > next.length) return false;
    for (let k = 1; k < unit.ser.length; k++) {
      if (map[at + k] !== first + k || next[at + k].gap !== unit.ser[k].gap) return false;
    }
    return true;
  }

  /** Pairs the lines of the source with the lines the editor writes for it. */
  private align(): Unit[] {
    const { lines, tail } = splitSource(this.source);
    this.tail = tail;
    const encoded = splitSource(this.editorText).lines;
    const ser = splitSerialized(this.baseline ?? this.options.canonicalize(this.editorText));
    this.baseline = null;
    const map = matchSequences(
      encoded.map((l) => fingerprint(l.text, l.code)),
      ser.map((l) => fingerprint(l.text, l.code)),
    );

    const units: Unit[] = [];
    let srcAt = 0;
    let pending: SerializedLine[] = [];
    const addSource = (unit: Unit, line: SourceLine) => {
      if (unit.src.length > 0) unit.src.push(...line.gap);
      unit.src.push(line.text);
    };
    const between = (until: number) => {
      const skipped = lines.slice(srcAt, until);
      srcAt = until;
      if (pending.length > 0 && skipped.length > 0) {
        const unit: Unit = { ser: pending, src: [], gap: skipped[0].gap };
        for (const line of skipped) addSource(unit, line);
        units.push(unit);
      } else if (pending.length > 0) {
        // A line only the editor writes (a fence around indented code) belongs to the line before it.
        const last = units[units.length - 1];
        if (last && last.ser.length > 0) last.ser.push(...pending);
        else units.push({ ser: pending, src: [], gap: [] });
      } else {
        for (const line of skipped) {
          const last = units[units.length - 1];
          if (last && last.ser.length > 0 && !RE_DEFINITION.test(line.text)) addSource(last, line);
          else units.push({ ser: [], src: [line.text], gap: line.gap });
        }
      }
      pending = [];
    };
    for (let j = 0; j < ser.length; j++) {
      if (map[j] < 0) {
        pending.push(ser[j]);
        continue;
      }
      between(map[j]);
      units.push({ ser: [ser[j]], src: [lines[map[j]].text], gap: lines[map[j]].gap });
      srcAt = map[j] + 1;
    }
    between(lines.length);
    return units;
  }

  /** Writes the source of the units the user edited, then checks each edited block reads back the same. */
  private convertEdited(result: Unit[], origin: number[], old: Unit[]): void {
    for (let k = 0; k < result.length; k++) {
      if (origin[k] !== -1) continue;
      let end = k;
      while (end < result.length && origin[end] === -1) end++;
      const from = k > 0 ? origin[k - 1] + 1 : 0;
      const to = end < result.length ? origin[end] : old.length;
      const replaced = old.slice(from, to).filter((u) => u.ser.length > 0);
      const paired = replaced.length === end - k;
      for (let n = k; n < end; n++) {
        this.convertUnit(result, origin, n, paired ? replaced[n - k] : (replaced[n - k] ?? null));
      }
      k = end - 1;
    }

    const isStart = (n: number) => {
      const line = result[n].ser[0];
      return n === 0 || (line !== undefined && line.gap > 0 && !line.code && indentOf(line.text) === 0 && !RE_LIST.test(line.text));
    };
    // A fence starts a block too, but its later lines do not.
    const isFenceStart = (n: number) => {
      const line = result[n].ser[0];
      return line !== undefined && line.code && line.gap > 0 && line.fenceIndent === 0 && RE_FENCE.test(line.text);
    };
    const edited = (n: number) => origin[n] === -1 || result[n] !== old[origin[n]];
    for (let k = 0; k < result.length; k++) {
      if (!edited(k)) continue;
      let start = k;
      while (start > 0 && !isStart(start) && !isFenceStart(start)) start--;
      let end = k + 1;
      while (end < result.length && !(isStart(end) || isFenceStart(end))) end++;
      this.verifyBlock(result, start, end);
      k = end - 1;
    }
  }

  private convertUnit(result: Unit[], origin: number[], at: number, replaced: Unit | null): void {
    const unit = result[at];
    const line = unit.ser[0];
    const list = RE_LIST.exec(line.text);
    const quoted = line.text.startsWith(">");

    const sameShape = (other: Unit): boolean => {
      const o = other.ser[0];
      if (!o || other.src.length === 0 || o.code !== line.code) return false;
      if (line.code) return o.fenceIndent === line.fenceIndent;
      const m = RE_LIST.exec(o.text);
      return Boolean(m) === Boolean(list) && indentOf(o.text) === indentOf(line.text) && (!m || !list || /\d/.test(m[2]) === /\d/.test(list[2]));
    };
    const inPlace = replaced !== null && sameShape(replaced);
    const donor = inPlace ? replaced : this.findDonor(result, origin, at, sameShape);

    const inSourceStyle = (converted: string): string => {
      let text = converted;
      if (quoted) return text;
      const serIndent = line.code ? line.fenceIndent : indentOf(restoreSpaces(line.text));
      if (serIndent > 0 || (inPlace && !line.code)) {
        const indent = donor ? donor.src[0].slice(0, indentOf(donor.src[0])) : this.parentIndent(result, at, serIndent);
        if (indent !== null) text = indent + text.slice(Math.min(serIndent, indentOf(text)));
      }
      if (list && donor) {
        const style = RE_LIST.exec(donor.src[0]);
        if (style) {
          const mark = /\d/.test(list[2]) ? list[2].slice(0, -1) + style[2].slice(-1) : style[2];
          text = text.replace(RE_LIST, (_all, indent: string) => indent + mark);
        }
      }
      return text;
    };

    // The serializer spreads out nested lists: keep the spacing the list has in the source.
    if (replaced && inPlace && replaced.ser[0].gap === line.gap) unit.gap = replaced.gap;
    else if (list && line.gap === 1 && donor && donor.ser[0].gap === 1 && donor.gap.length === 0) unit.gap = [];
    unit.src = [line.code ? inSourceStyle(line.text) : inSourceStyle(this.decodeImages(restoreSyntax(line, true)))];
    if (!line.code && inPlace && replaced.src.length === 1 && !replaced.src[0].includes("\\") && line.text.includes("\\")) {
      const bare = mapOutsideCodeSpans(line.text, (part) => {
        const spaced = restoreSpaces(part);
        return line.text.startsWith("|") ? spaced.replace(/\\([!-/:-@[-`{}~])/g, "$1") : unescapePunctuation(spaced);
      });
      unit.bare = inSourceStyle(this.decodeImages(bare));
    }
  }

  /** The nearest untouched line of the same list (or fence) with the same shape. */
  private findDonor(result: Unit[], origin: number[], at: number, sameShape: (u: Unit) => boolean): Unit | null {
    const leaves = (u: Unit) => {
      const l = u.ser[0];
      return l !== undefined && !l.code && l.gap > 0 && indentOf(l.text) === 0 && !RE_LIST.test(l.text);
    };
    for (let k = at; k > 0 && at - k < 200; k--) {
      if (leaves(result[k])) break;
      if (origin[k - 1] >= 0 && sameShape(result[k - 1])) return result[k - 1];
    }
    for (let k = at + 1; k < result.length && k - at < 200; k++) {
      if (leaves(result[k])) break;
      if (origin[k] >= 0 && sameShape(result[k])) return result[k];
    }
    return null;
  }

  /** The indentation of a line nested in the line above it, in the source's own steps. */
  private parentIndent(result: Unit[], at: number, serIndent: number): string | null {
    for (let k = at - 1; k >= 0 && at - k < 200; k--) {
      const u = result[k];
      const l = u.ser[0];
      if (!l || l.code || u.src.length === 0) continue;
      const parent = indentOf(l.text);
      if (parent >= serIndent) continue;
      return u.src[0].slice(0, indentOf(u.src[0])) + " ".repeat(serIndent - parent);
    }
    return null;
  }

  /** Falls back to the editor's own text for a block whose converted source would read differently. */
  private verifyBlock(result: Unit[], start: number, end: number): void {
    const expected: SerializedLine[] = [];
    for (let k = start; k < end; k++) expected.push(...result[k].ser);
    if (expected.length === 0) return;
    const reads = (source: string[]) =>
      sameSerialized(splitSerialized(this.options.canonicalize(this.encode(source.join("\n")))), expected);

    const merged = (bare: boolean): string[] => {
      const lines: string[] = [];
      for (let k = start; k < end; k++) {
        const unit = result[k];
        lines.push(...(k > start ? unit.gap : []), ...(bare && unit.bare !== undefined ? [unit.bare] : unit.src));
      }
      return lines;
    };
    if (result.slice(start, end).some((u) => u.bare !== undefined) && reads(merged(true))) {
      for (let k = start; k < end; k++) {
        const { bare, ...unit } = result[k];
        if (bare !== undefined) result[k] = { ...unit, src: [bare] };
      }
      return;
    }
    if (reads(merged(false))) return;

    const plain = (restore: (line: SerializedLine) => string) => {
      const units: string[][] = [];
      for (let k = start; k < end; k++) {
        const own: string[] = [];
        result[k].ser.forEach((l, n) => {
          if (n > 0) own.push(...blankLines(l.gap));
          own.push(l.code ? l.text : this.decodeImages(restore(l)));
        });
        units.push(own);
      }
      return units;
    };
    const join = (units: string[][]) =>
      units.flatMap((own, n) => (own.length === 0 ? [] : [...(n > 0 ? blankLines(result[start + n].ser[0].gap) : []), ...own]));

    let units = plain((l) => restoreSyntax(l, true));
    if (!reads(join(units))) units = plain((l) => restoreSyntax(l, false));
    if (!reads(join(units))) units = plain((l) => l.text);
    units.forEach((own, n) => {
      const unit = result[start + n];
      if (unit.ser.length === 0) return;
      result[start + n] = { ser: unit.ser, src: own, gap: n > 0 ? blankLines(unit.ser[0].gap) : unit.gap };
    });
  }

  private encode(markdown: string): string {
    if (!markdown.includes("![") && !markdown.includes("[^")) return markdown;
    const track = fenceTracker();
    return markdown
      .split("\n")
      .map((line) => {
        if (track(line).code) return line;
        return mapOutsideCodeSpans(line, (part) =>
          part
            .replace(/(^|[^\\!])\[\^([^\]\s\\]+)\]/g, "$1\\[^$2\\]")
            .replace(RE_IMAGE_EMBED, (all, target: string, size: string | undefined) => this.encodeEmbed(all, target.trim(), size))
            .replace(RE_IMAGE, (all, alt: string, target: string, title: string) => {
              const src = target.startsWith("<") ? target.slice(1, -1) : target;
              const uri = this.options.resolveImage?.(src);
              if (!uri || uri === src) return all;
              const safe = linkSafe(uri);
              this.imageSources.set(safe, target);
              return "![" + alt + "](" + safe + title + ")";
            }),
        );
      })
      .join("\n");
  }

  /** The image to show for an embed: its text tells it from an image the note writes as Markdown. */
  private encodeEmbed(embed: string, target: string, size: string | undefined): string {
    const uri = this.options.resolveImage?.(target);
    if (!uri) return embed;
    const name = [target.split(/[\\/]/).pop() ?? target, size ?? ""].join(" ").replace(/[^\p{L}\p{N}.]+/gu, " ").trim();
    for (let i = 1; ; i++) {
      const image = `![${i === 1 ? name : `${name} ${i}`}](${linkSafe(uri)})`;
      const known = this.embeds.get(image);
      if (known !== undefined && known !== embed) continue;
      this.embeds.set(image, embed);
      return image;
    }
  }

  private decodeImages(text: string): string {
    if (!text.includes("](")) return text;
    const line =
      this.embeds.size === 0
        ? text
        : text.replace(/!\[[^\]]*\]\([^()\s]*\)/g, (image) => this.embeds.get(image) ?? image);
    if (this.imageSources.size === 0) return line;
    return line.replace(/\]\((<[^>]*>|[^\s()]+)/g, (all, target: string) => {
      const src = this.imageSources.get(target.startsWith("<") ? target.slice(1, -1) : target);
      return src === undefined ? all : "](" + src;
    });
  }
}

function linkSafe(uri: string): string {
  return uri.replace(/[()\s]/g, (c) => (c === "(" ? "%28" : c === ")" ? "%29" : "%20"));
}

/** The address of a link or an image as Markdown has it. */
export function markdownTarget(address: string): string {
  return /[\s()]/.test(address) ? `<${address}>` : address;
}
