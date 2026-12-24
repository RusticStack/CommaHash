import { CsvNative, CsvSheet } from "commahash-native";

export { CsvSheet };

type CsvDelimiter = "," | "\t" | ";";

interface CsvColumnMeta {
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

function asDelimiter(raw: string): CsvDelimiter {
  return raw === "\t" ? "\t" : raw === ";" ? ";" : ",";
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
