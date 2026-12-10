import { CsvNative, CsvSheet } from "commahash-native";

export { CsvSheet };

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

export interface IndexedCsvRow {
  sourceIndex: number;
  cells: string[];
}

function asDelimiter(raw: string): CsvDelimiter {
  return raw === "\t" ? "\t" : raw === ";" ? ";" : ",";
}

/** Detects whether a CSV/TSV file uses comma, tab, or semicolon delimiter natively in Rust. */
export function detectCsvDelimiter(text: string, filePath?: string | null): CsvDelimiter {
  return asDelimiter(CsvNative.detectDelimiter(text, filePath ?? null));
}

/** Parses numeric, currency, percentage, or scientific notation cells natively in Rust. */
export function parseNumericCell(value: string): number | null {
  return CsvNative.parseNumeric(value);
}

/**
 * RFC 4180 compliant CSV/TSV parser executed natively in Rust.
 * For large interactive sheets (50k+ rows), prefer `new CsvSheet(...)` so off-screen rows
 * stay inside Rust's flat UTF-8 arena without allocating QuickJS strings or arrays.
 */
export function parseCsv(
  rawText: string,
  explicitDelimiter?: CsvDelimiter,
  filePath?: string | null,
): CsvDocument {
  const nativeDoc = CsvNative.parseCsv(rawText, explicitDelimiter ?? null, filePath ?? null);
  return {
    delimiter: asDelimiter(nativeDoc.delimiter),
    headers: nativeDoc.headers,
    rows: nativeDoc.rows,
    columns: nativeDoc.columns,
  };
}

/** Infers column numeric type and suggested width metadata for plain in-memory row arrays. */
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
      const val = raw.trim();
      if (val.length > maxLen) maxLen = val.length;
      if (val.length > 0) {
        nonEmpty++;
        if (CsvNative.parseNumeric(val) !== null) numericHits++;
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

/** Serializes headers and rows back into valid RFC 4180 CSV/TSV text natively in Rust. */
export function serializeCsv(
  headers: string[],
  rows: string[][],
  delimiter: CsvDelimiter = ",",
): string {
  return CsvNative.serializeCsv(headers, rows, delimiter);
}

/**
 * Filters and sorts a plain CSV row matrix natively in Rust, returning matched source row indices.
 */
export function filterAndSortCsvIndices(
  rows: string[][],
  query: string,
  sort: CsvSortSpec | null,
  columns: CsvColumnMeta[],
): Int32Array {
  const sortCol =
    sort && sort.columnIndex >= 0 && sort.columnIndex < columns.length ? sort.columnIndex : -1;
  const sortAsc = sort ? sort.direction === "asc" : true;
  const isNumericCol = sortCol >= 0 ? Boolean(columns[sortCol]?.isNumeric) : false;
  const matched = CsvNative.filterAndSortIndices(rows, query, sortCol, sortAsc, isNumericCol);
  const out = new Int32Array(matched.length);
  for (let i = 0; i < matched.length; i++) out[i] = matched[i];
  return out;
}

/** Filters and sorts CSV rows while preserving source indices (convenience wrapper). */
export function filterAndSortCsvRows(
  rows: string[][],
  query: string,
  sort: CsvSortSpec | null,
  columns: CsvColumnMeta[],
): IndexedCsvRow[] {
  const indices = filterAndSortCsvIndices(rows, query, sort, columns);
  const out = new Array<IndexedCsvRow>(indices.length);
  for (let i = 0; i < indices.length; i++) {
    const srcIdx = indices[i];
    out[i] = { sourceIndex: srcIdx, cells: rows[srcIdx] };
  }
  return out;
}
