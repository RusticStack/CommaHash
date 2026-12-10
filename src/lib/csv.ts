export type CsvDelimiter = "," | "\t" | ";";

export interface CsvColumnMeta {
  key: string;
  index: number;
  title: string;
  isNumeric: boolean;
  suggestedWidth: number;
}

export interface CsvDocument {
  delimiter: CsvDelimiter;
  headers: string[];
  rows: string[][];
  columns: CsvColumnMeta[];
}

export interface CsvSortSpec {
  columnIndex: number;
  direction: "asc" | "desc";
}

const ASCII_COLLATOR =
  typeof Intl !== "undefined" && typeof Intl.Collator === "function"
    ? new Intl.Collator(undefined, { numeric: true, sensitivity: "base" })
    : null;

/** Lazy lowercased per-row search haystack cache keyed by rows array identity. */
const rowSearchCache = new WeakMap<string[][], string[]>();

function getRowSearchHaystack(rows: string[][]): string[] {
  let cached = rowSearchCache.get(rows);
  if (cached && cached.length === rows.length) return cached;
  const n = rows.length;
  cached = new Array<string>(n);
  for (let i = 0; i < n; i++) {
    const cells = rows[i];
    const m = cells.length;
    if (m === 0) {
      cached[i] = "";
    } else if (m === 1) {
      cached[i] = cells[0].toLowerCase();
    } else {
      cached[i] = cells.join("\u0000").toLowerCase();
    }
  }
  rowSearchCache.set(rows, cached);
  return cached;
}

/** Detects whether a CSV/TSV file uses comma, tab, or semicolon delimiter in O(1) time (first 5 non-empty lines only). */
export function detectCsvDelimiter(text: string, filePath?: string | null): CsvDelimiter {
  if (filePath && filePath.length >= 4) {
    const tail = filePath.slice(-4).toLowerCase();
    if (tail === ".tsv") return "\t";
  }

  const len = text.length;
  let i = len > 0 && text.charCodeAt(0) === 0xfeff ? 1 : 0;
  let commas = 0;
  let tabs = 0;
  let semis = 0;
  let nonEmptyLines = 0;

  while (i < len && nonEmptyLines < 5) {
    let lineEnd = text.indexOf("\n", i);
    if (lineEnd === -1) lineEnd = len;
    let end = lineEnd;
    if (end > i && text.charCodeAt(end - 1) === 13) end--;

    // Check if line has non-whitespace
    let p = i;
    while (p < end && text.charCodeAt(p) <= 32) p++;
    if (p < end) {
      nonEmptyLines++;
      let inQuotes = false;
      for (let k = i; k < end; k++) {
        const c = text.charCodeAt(k);
        if (c === 34) {
          inQuotes = !inQuotes;
        } else if (!inQuotes) {
          if (c === 44) commas++;
          else if (c === 9) tabs++;
          else if (c === 59) semis++;
        }
      }
    }
    i = lineEnd + 1;
  }

  if (nonEmptyLines === 0) return ",";
  if (tabs > commas && tabs >= semis) return "\t";
  if (semis > commas && semis > tabs) return ";";
  return ",";
}

/**
 * Parses a single RFC 4180 record containing quotes using native indexOf scanning.
 * Returns null if a quote remains unclosed (multiline quoted field spanning into the next line).
 */
function parseQuotedCsvRecord(line: string, delimiter: CsvDelimiter): string[] | null {
  const row: string[] = [];
  const len = line.length;
  const delimCode = delimiter.charCodeAt(0);
  let i = 0;

  while (i <= len) {
    if (i === len) {
      row.push("");
      break;
    }
    if (line.charCodeAt(i) === 34) {
      i++; // skip opening "
      let built: string | null = null;
      let segStart = i;
      let closed = false;
      while (i < len) {
        const q = line.indexOf('"', i);
        if (q === -1) return null; // unclosed quote -> multiline record
        if (q + 1 < len && line.charCodeAt(q + 1) === 34) {
          if (built === null) built = line.slice(segStart, q + 1);
          else built += line.slice(segStart, q + 1);
          i = q + 2;
          segStart = i;
        } else {
          const tail = line.slice(segStart, q);
          row.push(built === null ? tail : built + tail);
          i = q + 1;
          closed = true;
          break;
        }
      }
      if (!closed) return null;
      if (i === len) break;
      if (line.charCodeAt(i) === delimCode) {
        i++;
        continue;
      }
      const nextDelim = line.indexOf(delimiter, i);
      if (nextDelim === -1) {
        row[row.length - 1] += line.slice(i);
        break;
      }
      row[row.length - 1] += line.slice(i, nextDelim);
      i = nextDelim + 1;
    } else {
      const nextDelim = line.indexOf(delimiter, i);
      if (nextDelim === -1) {
        row.push(line.slice(i));
        break;
      }
      row.push(line.slice(i, nextDelim));
      i = nextDelim + 1;
    }
  }
  return row;
}

/**
 * RFC 4180 compliant CSV/TSV parser using QuickJS C-native `split()` fast path for unquoted lines
 * and `indexOf()` quoted scanning with full multiline field support (stack-safe on 100k+ rows).
 */
export function parseCsv(
  rawText: string,
  explicitDelimiter?: CsvDelimiter,
  filePath?: string | null,
): CsvDocument {
  const len = rawText.length;
  const text = len > 0 && rawText.charCodeAt(0) === 0xfeff ? rawText.slice(1) : rawText;
  const delimiter = explicitDelimiter ?? detectCsvDelimiter(text, filePath);

  // Fast blank check without allocating trimmed copy
  let firstNonWs = 0;
  const tLen = text.length;
  while (firstNonWs < tLen && text.charCodeAt(firstNonWs) <= 32) firstNonWs++;
  if (firstNonWs >= tLen) {
    return {
      delimiter,
      headers: ["Column 1"],
      rows: [],
      columns: [{ key: "c0", index: 0, title: "Column 1", isNumeric: false, suggestedWidth: 140 }],
    };
  }

  // Split lines in compiled C
  const rawLines = text.split("\n");
  const lineCount = rawLines.length;
  const records: string[][] = [];
  let maxCols = 1;
  let idx = 0;

  while (idx < lineCount) {
    let line = rawLines[idx];
    const lLen = line.length;
    if (lLen > 0 && line.charCodeAt(lLen - 1) === 13) {
      line = line.slice(0, lLen - 1);
    }

    let rec: string[];
    if (line.indexOf('"') === -1) {
      // Unquoted line: 100% C-native split!
      rec = line.split(delimiter);
    } else {
      let parsed = parseQuotedCsvRecord(line, delimiter);
      while (parsed === null && idx + 1 < lineCount) {
        idx++;
        let nextLine = rawLines[idx];
        if (nextLine.length > 0 && nextLine.charCodeAt(nextLine.length - 1) === 13) {
          nextLine = nextLine.slice(0, nextLine.length - 1);
        }
        line = `${line}\n${nextLine}`;
        parsed = parseQuotedCsvRecord(line, delimiter);
      }
      rec = parsed ?? line.split(delimiter);
    }

    records.push(rec);
    if (rec.length > maxCols) maxCols = rec.length;
    idx++;
  }

  // Drop trailing blank line record produced by final newline
  while (
    records.length > 1 &&
    records[records.length - 1].length === 1 &&
    records[records.length - 1][0] === ""
  ) {
    records.pop();
  }

  const rawHeaders = records[0] ?? [];
  const headers = new Array<string>(maxCols);
  for (let c = 0; c < maxCols; c++) {
    const rawH = rawHeaders[c];
    const title = rawH ? rawH.trim() : "";
    headers[c] = title || `Column ${c + 1}`;
  }

  const rows: string[][] = [];
  const recLen = records.length;
  for (let r = 1; r < recLen; r++) {
    const rec = records[r];
    if (rec.length === 1 && maxCols > 1 && rec[0].trim() === "") continue;
    if (rec.length === maxCols) {
      rows.push(rec);
    } else {
      const normalized = new Array<string>(maxCols);
      const copyLen = rec.length < maxCols ? rec.length : maxCols;
      for (let c = 0; c < copyLen; c++) normalized[c] = rec[c];
      for (let c = copyLen; c < maxCols; c++) normalized[c] = "";
      rows.push(normalized);
    }
  }

  const columns = analyzeCsvColumns(headers, rows);
  return { delimiter, headers, rows, columns };
}

/**
 * Zero-regex fast numeric / currency / percentage parser for smart numeric sorting & right alignment.
 * Accepts optional leading currency ($ € £ ¥ +), thousands commas, spaces, trailing %, and signed decimals.
 */
export function parseNumericCell(value: string): number | null {
  const len = value.length;
  if (len === 0) return null;

  let start = 0;
  let end = len;
  while (start < end && value.charCodeAt(start) <= 32) start++;
  while (end > start && value.charCodeAt(end - 1) <= 32) end--;
  if (start >= end) return null;

  // Strip optional leading currency symbol or '+'
  const c0 = value.charCodeAt(start);
  if (c0 === 36 || c0 === 43 || c0 === 0x20ac || c0 === 0x00a3 || c0 === 0x00a5) {
    start++;
    while (start < end && value.charCodeAt(start) <= 32) start++;
    if (start >= end) return null;
  }

  // Strip optional trailing '%'
  if (value.charCodeAt(end - 1) === 37) {
    end--;
    while (end > start && value.charCodeAt(end - 1) <= 32) end--;
    if (start >= end) return null;
  }

  // Fast path: check if plain ASCII number without commas/spaces/percent inside
  let neg = false;
  let p = start;
  const first = value.charCodeAt(p);
  if (first === 45) {
    neg = true;
    p++;
  } else if (first === 43) {
    p++;
  }
  if (p >= end) return null;

  // Parse integer + fractional part directly when no scientific notation, else fallback to Number()
  let intPart = 0;
  let fracPart = 0;
  let fracDiv = 1;
  let sawDot = false;
  let digits = 0;
  let needsFallback = false;

  for (let k = p; k < end; k++) {
    const code = value.charCodeAt(k);
    if (code >= 48 && code <= 57) {
      const d = code - 48;
      digits++;
      if (!sawDot) {
        intPart = intPart * 10 + d;
      } else {
        fracPart = fracPart * 10 + d;
        fracDiv *= 10;
      }
    } else if (code === 46) {
      if (sawDot) return null;
      sawDot = true;
    } else if (code === 44 || code === 37 || code <= 32) {
      // Ignore thousands commas, percent, inner spaces (matches legacy replace(/[%,\s]/g, ""))
      continue;
    } else if (code === 101 || code === 69) {
      needsFallback = true;
      break;
    } else {
      return null;
    }
  }

  if (digits === 0) return null;
  if (!needsFallback) {
    const out = sawDot ? intPart + fracPart / fracDiv : intPart;
    const signed = neg ? -out : out;
    return Number.isFinite(signed) ? signed : null;
  }

  const cleaned = value.slice(start, end).replace(/[%,\s]/g, "");
  if (cleaned === "" || cleaned === "-" || cleaned === ".") return null;
  const num = Number(cleaned);
  return Number.isFinite(num) ? num : null;
}

export function analyzeCsvColumns(headers: string[], rows: string[][]): CsvColumnMeta[] {
  const sampleCount = Math.min(rows.length, 200);
  const colCount = headers.length;
  const metas = new Array<CsvColumnMeta>(colCount);

  for (let index = 0; index < colCount; index++) {
    const title = headers[index];
    let nonEmpty = 0;
    let numericHits = 0;
    let maxLen = title.length;
    for (let r = 0; r < sampleCount; r++) {
      const raw = rows[r]?.[index] ?? "";
      if (raw.length === 0) continue;
      const val = raw.charCodeAt(0) <= 32 || raw.charCodeAt(raw.length - 1) <= 32 ? raw.trim() : raw;
      if (val.length > maxLen) maxLen = val.length;
      if (val.length > 0) {
        nonEmpty++;
        if (parseNumericCell(val) !== null) numericHits++;
      }
    }
    const isNumeric = nonEmpty > 0 && numericHits / nonEmpty >= 0.8;
    const suggestedWidth = Math.max(108, Math.min(300, Math.round(maxLen * 8.4 + 54)));
    metas[index] = {
      key: `c${index}`,
      index,
      title,
      isNumeric,
      suggestedWidth,
    };
  }
  return metas;
}

const RE_QUOTE_COMMA = /[,"\n\r]/;
const RE_QUOTE_TAB = /[\t"\n\r]/;
const RE_QUOTE_SEMI = /[;"\n\r]/;

function getQuoteCheckRegex(delimiter: CsvDelimiter): RegExp {
  return delimiter === "\t" ? RE_QUOTE_TAB : delimiter === ";" ? RE_QUOTE_SEMI : RE_QUOTE_COMMA;
}

function escapeCsvCell(value: string, quoteRe: RegExp): string {
  if (!quoteRe.test(value)) return value;
  return `"${value.replace(/"/g, '""')}"`;
}

/** Serializes headers and rows back into valid RFC 4180 CSV/TSV text using a fast whole-row check. */
export function serializeCsv(
  headers: string[],
  rows: string[][],
  delimiter: CsvDelimiter = ",",
): string {
  const colCount = headers.length;
  const rowCount = rows.length;
  const quoteRe = getQuoteCheckRegex(delimiter);
  const lines = new Array<string>(rowCount + 1);
  const cellBuf = new Array<string>(colCount);

  for (let c = 0; c < colCount; c++) {
    cellBuf[c] = escapeCsvCell(headers[c], quoteRe);
  }
  lines[0] = cellBuf.join(delimiter);

  for (let r = 0; r < rowCount; r++) {
    const row = rows[r];
    if (row.length === colCount) {
      const probe = row.join("\u0000");
      if (!quoteRe.test(probe)) {
        lines[r + 1] = row.join(delimiter);
        continue;
      }
    }
    for (let c = 0; c < colCount; c++) {
      const val = row[c];
      cellBuf[c] = val ? escapeCsvCell(val, quoteRe) : "";
    }
    lines[r + 1] = cellBuf.join(delimiter);
  }
  return `${lines.join("\n")}\n`;
}

export interface IndexedCsvRow {
  sourceIndex: number;
  cells: string[];
}

/**
 * Filters and sorts CSV rows using cached row haystacks and a Schwartzian key-extraction
 * pass (Float64Array for numeric columns, pre-lowercased keys + cached Collator for text).
 */
export function filterAndSortCsvRows(
  rows: string[][],
  query: string,
  sort: CsvSortSpec | null,
  columns: CsvColumnMeta[],
): IndexedCsvRow[] {
  const q = query.trim().toLowerCase();
  const rowCount = rows.length;
  let matchIndices: number[];

  if (!q) {
    matchIndices = new Array<number>(rowCount);
    for (let i = 0; i < rowCount; i++) matchIndices[i] = i;
  } else {
    const haystack = getRowSearchHaystack(rows);
    matchIndices = [];
    for (let i = 0; i < rowCount; i++) {
      if (haystack[i].indexOf(q) !== -1) {
        matchIndices.push(i);
      }
    }
  }

  const m = matchIndices.length;
  if (sort && sort.columnIndex >= 0 && sort.columnIndex < columns.length && m > 1) {
    const colIdx = sort.columnIndex;
    const dir = sort.direction === "asc" ? 1 : -1;
    const numeric = columns[colIdx]?.isNumeric ?? false;

    // Order positions 0..m-1 so sort keys can be indexed directly in O(1)
    const order = new Array<number>(m);
    for (let i = 0; i < m; i++) order[i] = i;

    if (numeric) {
      const numKeys = new Float64Array(m);
      const isEmpty = new Uint8Array(m);
      const rawText = new Array<string>(m);
      let anyNonNumeric = false;

      for (let i = 0; i < m; i++) {
        const raw = rows[matchIndices[i]][colIdx] ?? "";
        const trimmed =
          raw.length > 0 && (raw.charCodeAt(0) <= 32 || raw.charCodeAt(raw.length - 1) <= 32)
            ? raw.trim()
            : raw;
        rawText[i] = trimmed;
        if (trimmed.length === 0) {
          isEmpty[i] = 1;
          numKeys[i] = Number.NaN;
        } else {
          const parsed = parseNumericCell(trimmed);
          if (parsed !== null) {
            numKeys[i] = parsed;
          } else {
            numKeys[i] = Number.NaN;
            anyNonNumeric = true;
          }
        }
      }

      if (!anyNonNumeric) {
        // Pure numeric fast path: zero string comparisons inside sort!
        order.sort((ia, ib) => {
          const ea = isEmpty[ia];
          const eb = isEmpty[ib];
          if (ea !== eb) return ea ? 1 : -1;
          if (ea) return matchIndices[ia] - matchIndices[ib];
          const diff = numKeys[ia] - numKeys[ib];
          if (diff !== 0) return diff * dir;
          return matchIndices[ia] - matchIndices[ib];
        });
      } else {
        order.sort((ia, ib) => {
          const ea = isEmpty[ia];
          const eb = isEmpty[ib];
          if (ea !== eb) return ea ? 1 : -1;
          if (ea) return matchIndices[ia] - matchIndices[ib];
          const na = numKeys[ia];
          const nb = numKeys[ib];
          if (!Number.isNaN(na) && !Number.isNaN(nb)) {
            if (na !== nb) return (na - nb) * dir;
            return matchIndices[ia] - matchIndices[ib];
          }
          const av = rawText[ia];
          const bv = rawText[ib];
          if (av === bv) return matchIndices[ia] - matchIndices[ib];
          const cmp = ASCII_COLLATOR ? ASCII_COLLATOR.compare(av, bv) : av < bv ? -1 : 1;
          return cmp * dir;
        });
      }
    } else {
      const keys = new Array<string>(m);
      const isEmpty = new Uint8Array(m);
      let hasDigitsOrNonAscii = false;

      for (let i = 0; i < m; i++) {
        const raw = rows[matchIndices[i]][colIdx] ?? "";
        const trimmed =
          raw.length > 0 && (raw.charCodeAt(0) <= 32 || raw.charCodeAt(raw.length - 1) <= 32)
            ? raw.trim()
            : raw;
        if (trimmed.length === 0) {
          isEmpty[i] = 1;
          keys[i] = "";
        } else {
          const low = trimmed.toLowerCase();
          keys[i] = low;
          if (!hasDigitsOrNonAscii) {
            for (let k = 0; k < low.length; k++) {
              const cc = low.charCodeAt(k);
              if (cc > 127 || (cc >= 48 && cc <= 57)) {
                hasDigitsOrNonAscii = true;
                break;
              }
            }
          }
        }
      }

      if (!hasDigitsOrNonAscii) {
        // Pure alphabetic ASCII fast path: direct UTF-16 comparison without Collator overhead
        order.sort((ia, ib) => {
          const ea = isEmpty[ia];
          const eb = isEmpty[ib];
          if (ea !== eb) return ea ? 1 : -1;
          if (ea) return matchIndices[ia] - matchIndices[ib];
          const a = keys[ia];
          const b = keys[ib];
          if (a === b) return matchIndices[ia] - matchIndices[ib];
          return (a < b ? -1 : 1) * dir;
        });
      } else {
        order.sort((ia, ib) => {
          const ea = isEmpty[ia];
          const eb = isEmpty[ib];
          if (ea !== eb) return ea ? 1 : -1;
          if (ea) return matchIndices[ia] - matchIndices[ib];
          const a = keys[ia];
          const b = keys[ib];
          if (a === b) return matchIndices[ia] - matchIndices[ib];
          const cmp = ASCII_COLLATOR ? ASCII_COLLATOR.compare(a, b) : a < b ? -1 : 1;
          return cmp !== 0 ? cmp * dir : matchIndices[ia] - matchIndices[ib];
        });
      }
    }

    const result = new Array<IndexedCsvRow>(m);
    for (let i = 0; i < m; i++) {
      const srcIdx = matchIndices[order[i]];
      result[i] = { sourceIndex: srcIdx, cells: rows[srcIdx] };
    }
    return result;
  }

  const result = new Array<IndexedCsvRow>(m);
  for (let i = 0; i < m; i++) {
    const srcIdx = matchIndices[i];
    result[i] = { sourceIndex: srcIdx, cells: rows[srcIdx] };
  }
  return result;
}
