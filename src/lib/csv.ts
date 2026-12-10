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

/** Last filter match cache for O(subset) incremental prefix narrowing while typing. */
let lastFilterCache: { rows: string[][]; query: string; indices: number[] } | null = null;

function getRowSearchHaystack(rows: string[][]): string[] {
  let cached = rowSearchCache.get(rows);
  if (cached && cached.length === rows.length) return cached;
  const n = rows.length;
  if (n === 0) return [];
  // Build raw row strings, then lowercase in ONE C-native call instead of N separate JS->C calls!
  const joinedRows = new Array<string>(n);
  for (let i = 0; i < n; i++) {
    const cells = rows[i];
    joinedRows[i] = cells.length === 1 ? cells[0] : cells.join("\u0000");
  }
  if (n >= 256) {
    // Batch lowercase in chunks (~8000 rows) to avoid huge single intermediate strings while minimizing C calls
    cached = new Array<string>(n);
    const BATCH = 4096;
    for (let start = 0; start < n; start += BATCH) {
      const end = Math.min(n, start + BATCH);
      const blob = joinedRows.slice(start, end).join("\u0001").toLowerCase();
      const parts = blob.split("\u0001");
      if (parts.length === end - start) {
        for (let k = 0; k < parts.length; k++) cached[start + k] = parts[k];
      } else {
        for (let k = start; k < end; k++) cached[k] = joinedRows[k].toLowerCase();
      }
    }
  } else {
    cached = new Array<string>(n);
    for (let i = 0; i < n; i++) cached[i] = joinedRows[i].toLowerCase();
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
        if (q === -1) return null;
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

  const hasCR = text.indexOf("\r") !== -1;
  const hasQuotes = text.indexOf('"') !== -1;
  const rawLines = text.split("\n");
  const lineCount = rawLines.length;
  const records: string[][] = [];
  let maxCols = 1;
  let allSameWidth = true;
  let firstWidth = -1;
  let idx = 0;

  while (idx < lineCount) {
    let line = rawLines[idx];
    if (hasCR && line.length > 0 && line.charCodeAt(line.length - 1) === 13) {
      line = line.slice(0, -1);
    }

    let rec: string[];
    if (!hasQuotes || line.indexOf('"') === -1) {
      rec = line.split(delimiter);
    } else {
      let parsed = parseQuotedCsvRecord(line, delimiter);
      while (parsed === null && idx + 1 < lineCount) {
        idx++;
        let nextLine = rawLines[idx];
        if (hasCR && nextLine.length > 0 && nextLine.charCodeAt(nextLine.length - 1) === 13) {
          nextLine = nextLine.slice(0, -1);
        }
        line = `${line}\n${nextLine}`;
        parsed = parseQuotedCsvRecord(line, delimiter);
      }
      rec = parsed ?? line.split(delimiter);
    }

    records.push(rec);
    const rLen = rec.length;
    if (firstWidth === -1) firstWidth = rLen;
    else if (rLen !== firstWidth) allSameWidth = false;
    if (rLen > maxCols) maxCols = rLen;
    idx++;
  }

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

  let rows: string[][];
  const recLen = records.length;
  if (allSameWidth && firstWidth === maxCols && recLen > 1) {
    // Fast path: uniform CSV width -> single slice with zero per-row validation/padding!
    rows = records.slice(1);
  } else {
    rows = [];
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
  }

  const columns = analyzeCsvColumns(headers, rows);
  return { delimiter, headers, rows, columns };
}

/**
 * C-native `Number()` fast-path + zero-regex fallback parser for numeric / currency / percentage cells.
 */
export function parseNumericCell(value: string): number | null {
  const len = value.length;
  if (len === 0) return null;

  // Ultra-fast C-native Number() path for standard numbers (90%+ of numeric CSV cells!)
  const cFirst = value.charCodeAt(0);
  if ((cFirst >= 48 && cFirst <= 57) || cFirst === 45 || cFirst === 43 || cFirst === 46) {
    const direct = Number(value);
    if (direct === direct && Number.isFinite(direct)) {
      return direct;
    }
  }

  let start = 0;
  let end = len;
  while (start < end && value.charCodeAt(start) <= 32) start++;
  while (end > start && value.charCodeAt(end - 1) <= 32) end--;
  if (start >= end) return null;

  // Strip optional leading currency symbol ($ € £ ¥ +)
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

// Reusable 8-byte buffer for IEEE-754 f64 -> order-preserving 43-bit sortable key conversion
const SORT_F64_BUF = new Float64Array(1);
const SORT_U32_VIEW = new Uint32Array(SORT_F64_BUF.buffer);
const IS_LITTLE_ENDIAN = (() => {
  SORT_F64_BUF[0] = 1.0; // IEEE-754 0x3FF00000_00000000
  return SORT_U32_VIEW[1] === 0x3ff00000;
})();
const F64_HI_IDX = IS_LITTLE_ENDIAN ? 1 : 0;
const F64_LO_IDX = IS_LITTLE_ENDIAN ? 0 : 1;
// Bit 63 = 1 for empty cells so every finite float (bit 63 = 0, top 43 bits in bits 62..20) sorts before empty
const EMPTY_KEY_TOP = 0x80000000000n << 20n;
const INDEX_MASK = 0xfffffn; // 20-bit index supports up to 1,048,576 rows

/**
 * Zero-wrapper-object CSV filter & sort returning a compact `Int32Array` of source row indices.
 * - Batch-lowercased cached search haystacks + O(subset) incremental prefix narrowing while typing
 * - C-native `BigUint64Array.prototype.sort()` for numeric columns (zero JS comparator callbacks)
 * - Exact IEEE-754 f64 tie verification + stable original row index tie-breaking
 */
export function filterAndSortCsvIndices(
  rows: string[][],
  query: string,
  sort: CsvSortSpec | null,
  columns: CsvColumnMeta[],
): Int32Array {
  const q = query.trim().toLowerCase();
  const rowCount = rows.length;
  let matchIndices: Int32Array;
  let m: number;

  if (!q) {
    matchIndices = new Int32Array(rowCount);
    for (let i = 0; i < rowCount; i++) matchIndices[i] = i;
    m = rowCount;
    lastFilterCache = null;
  } else {
    const haystack = getRowSearchHaystack(rows);
    const matched: number[] = [];
    if (lastFilterCache && lastFilterCache.rows === rows && q.startsWith(lastFilterCache.query)) {
      const prev = lastFilterCache.indices;
      for (let i = 0; i < prev.length; i++) {
        const idx = prev[i];
        if (haystack[idx].indexOf(q) !== -1) matched.push(idx);
      }
    } else {
      for (let i = 0; i < rowCount; i++) {
        if (haystack[i].indexOf(q) !== -1) matched.push(i);
      }
    }
    lastFilterCache = { rows, query: q, indices: matched };
    m = matched.length;
    matchIndices = new Int32Array(m);
    for (let i = 0; i < m; i++) matchIndices[i] = matched[i];
  }

  if (sort && sort.columnIndex >= 0 && sort.columnIndex < columns.length && m > 1) {
    const colIdx = sort.columnIndex;
    const dir = sort.direction === "asc" ? 1 : -1;
    const numeric = columns[colIdx]?.isNumeric ?? false;

    if (numeric) {
      const numKeys = new Float64Array(m);
      const isEmpty = new Uint8Array(m);
      let anyNonNumeric = false;
      let rawText: string[] | null = null;

      for (let i = 0; i < m; i++) {
        const raw = rows[matchIndices[i]][colIdx] ?? "";
        if (raw.length === 0) {
          isEmpty[i] = 1;
          numKeys[i] = Number.NaN;
        } else {
          const parsed = parseNumericCell(raw);
          if (parsed !== null) {
            numKeys[i] = parsed;
          } else {
            const trimmed = raw.trim();
            if (trimmed.length === 0) {
              isEmpty[i] = 1;
              numKeys[i] = Number.NaN;
            } else {
              numKeys[i] = Number.NaN;
              anyNonNumeric = true;
              if (!rawText) rawText = new Array<string>(m);
              rawText[i] = trimmed;
            }
          }
        }
      }

      if (!anyNonNumeric && m <= 1_048_576 && typeof BigUint64Array === "function") {
        const packed = new BigUint64Array(m);
        for (let i = 0; i < m; i++) {
          if (isEmpty[i]) {
            packed[i] = EMPTY_KEY_TOP | BigInt(i);
          } else {
            const v = dir === 1 ? numKeys[i] : -numKeys[i];
            SORT_F64_BUF[0] = v === 0 ? 0 : v;
            let hi = SORT_U32_VIEW[F64_HI_IDX];
            let lo = SORT_U32_VIEW[F64_LO_IDX];
            if (hi & 0x80000000) {
              hi = ~hi >>> 0;
              lo = ~lo >>> 0;
            } else {
              hi = (hi ^ 0x80000000) >>> 0;
            }
            // Top 43 bits (preserving flipped sign bit at bit 42) sit in bits 62..20; bit 63 stays 0.
            const top43 = (BigInt(hi) << 11n) | BigInt(lo >>> 21);
            packed[i] = (top43 << 20n) | BigInt(i);
          }
        }
        packed.sort();

        const order = new Int32Array(m);
        for (let i = 0; i < m; i++) order[i] = Number(packed[i] & INDEX_MASK);

        for (let i = 1; i < m; i++) {
          if ((packed[i] >> 20n) === (packed[i - 1] >> 20n) && !isEmpty[order[i]]) {
            let j = i;
            while (j > 0 && (packed[j] >> 20n) === (packed[j - 1] >> 20n)) {
              const ia = order[j - 1];
              const ib = order[j];
              const na = numKeys[ia];
              const nb = numKeys[ib];
              const swap =
                na !== nb ? (dir === 1 ? na > nb : na < nb) : matchIndices[ia] > matchIndices[ib];
              if (!swap) break;
              order[j - 1] = ib;
              order[j] = ia;
              j--;
            }
          }
        }

        const out = new Int32Array(m);
        for (let i = 0; i < m; i++) out[i] = matchIndices[order[i]];
        return out;
      }

      const order = new Array<number>(m);
      for (let i = 0; i < m; i++) order[i] = i;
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
        const av = rawText?.[ia] ?? (rows[matchIndices[ia]][colIdx] ?? "").trim();
        const bv = rawText?.[ib] ?? (rows[matchIndices[ib]][colIdx] ?? "").trim();
        if (av === bv) return matchIndices[ia] - matchIndices[ib];
        const cmp = ASCII_COLLATOR ? ASCII_COLLATOR.compare(av, bv) : av < bv ? -1 : 1;
        return cmp * dir;
      });
      const out = new Int32Array(m);
      for (let i = 0; i < m; i++) out[i] = matchIndices[order[i]];
      return out;
    }

    const order = new Array<number>(m);
    const keys = new Array<string>(m);
    const isEmpty = new Uint8Array(m);
    let hasDigitsOrNonAscii = false;

    for (let i = 0; i < m; i++) {
      order[i] = i;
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

    const out = new Int32Array(m);
    for (let i = 0; i < m; i++) out[i] = matchIndices[order[i]];
    return out;
  }

  return matchIndices;
}

/** Filters and sorts CSV rows while keeping each row's original source index for editing. */
export function filterAndSortCsvRows(
  rows: string[][],
  query: string,
  sort: CsvSortSpec | null,
  columns: CsvColumnMeta[],
): IndexedCsvRow[] {
  const indices = filterAndSortCsvIndices(rows, query, sort, columns);
  const m = indices.length;
  const result = new Array<IndexedCsvRow>(m);
  for (let i = 0; i < m; i++) {
    const srcIdx = indices[i];
    result[i] = { sourceIndex: srcIdx, cells: rows[srcIdx] };
  }
  return result;
}
