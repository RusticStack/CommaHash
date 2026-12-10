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

/** Detects whether a CSV/TSV file uses comma, tab, or semicolon delimiter. */
export function detectCsvDelimiter(text: string, filePath?: string | null): CsvDelimiter {
  if (filePath && filePath.toLowerCase().endsWith(".tsv")) return "\t";
  const sampleLines = text
    .replace(/^\uFEFF/, "")
    .split(/\r?\n/)
    .filter((l) => l.trim().length > 0)
    .slice(0, 5);
  if (sampleLines.length === 0) return ",";

  const score = (delim: CsvDelimiter) => {
    let total = 0;
    for (const line of sampleLines) {
      let inQuotes = false;
      for (let i = 0; i < line.length; i++) {
        const ch = line[i];
        if (ch === '"') inQuotes = !inQuotes;
        else if (!inQuotes && ch === delim) total++;
      }
    }
    return total;
  };

  const commas = score(",");
  const tabs = score("\t");
  const semis = score(";");
  if (tabs > commas && tabs >= semis) return "\t";
  if (semis > commas && semis > tabs) return ";";
  return ",";
}

/** RFC 4180 compliant CSV/TSV parser supporting quoted fields, embedded delimiters, and multiline cells. */
export function parseCsv(rawText: string, explicitDelimiter?: CsvDelimiter, filePath?: string | null): CsvDocument {
  const text = rawText.replace(/^\uFEFF/, "");
  const delimiter = explicitDelimiter ?? detectCsvDelimiter(text, filePath);

  if (text.trim().length === 0) {
    return {
      delimiter,
      headers: ["Column 1"],
      rows: [],
      columns: [{ key: "c0", index: 0, title: "Column 1", isNumeric: false, suggestedWidth: 140 }],
    };
  }

  const records: string[][] = [];
  let row: string[] = [];
  let field = "";
  let inQuotes = false;
  let i = 0;

  while (i < text.length) {
    const ch = text[i];
    if (inQuotes) {
      if (ch === '"') {
        if (i + 1 < text.length && text[i + 1] === '"') {
          field += '"';
          i += 2;
        } else {
          inQuotes = false;
          i++;
        }
      } else {
        field += ch;
        i++;
      }
    } else if (ch === '"' && field.length === 0) {
      inQuotes = true;
      i++;
    } else if (ch === delimiter) {
      row.push(field);
      field = "";
      i++;
    } else if (ch === "\r" || ch === "\n") {
      row.push(field);
      field = "";
      records.push(row);
      row = [];
      if (ch === "\r" && i + 1 < text.length && text[i + 1] === "\n") {
        i += 2;
      } else {
        i++;
      }
    } else {
      field += ch;
      i++;
    }
  }

  if (field.length > 0 || row.length > 0) {
    row.push(field);
    records.push(row);
  }

  // Drop trailing blank line record produced by final newline
  while (records.length > 1 && records[records.length - 1].length === 1 && records[records.length - 1][0] === "") {
    records.pop();
  }

  const maxCols = Math.max(1, ...records.map((r) => r.length));
  const rawHeaders = records[0] ?? [];
  const headers: string[] = [];
  for (let c = 0; c < maxCols; c++) {
    const title = (rawHeaders[c] ?? "").trim();
    headers.push(title || `Column ${c + 1}`);
  }

  const rows: string[][] = [];
  for (let r = 1; r < records.length; r++) {
    const rec = records[r];
    if (rec.length === 1 && rec[0].trim() === "" && maxCols > 1) continue;
    const normalized = new Array<string>(maxCols);
    for (let c = 0; c < maxCols; c++) {
      normalized[c] = rec[c] ?? "";
    }
    rows.push(normalized);
  }

  const columns = analyzeCsvColumns(headers, rows);
  return { delimiter, headers, rows, columns };
}

/** Parses numeric / currency / percentage cells for smart numeric sorting & right alignment. */
export function parseNumericCell(value: string): number | null {
  const cleaned = value.trim().replace(/^[$€£¥+]/, "").replace(/[%,\s]/g, "");
  if (cleaned === "" || cleaned === "-" || cleaned === ".") return null;
  const num = Number(cleaned);
  return Number.isFinite(num) ? num : null;
}

export function analyzeCsvColumns(headers: string[], rows: string[][]): CsvColumnMeta[] {
  const sampleCount = Math.min(rows.length, 200);
  return headers.map((title, index) => {
    let nonEmpty = 0;
    let numericHits = 0;
    let maxLen = title.length;
    for (let r = 0; r < sampleCount; r++) {
      const val = (rows[r]?.[index] ?? "").trim();
      if (val.length > maxLen) maxLen = val.length;
      if (val.length > 0) {
        nonEmpty++;
        if (parseNumericCell(val) !== null) numericHits++;
      }
    }
    const isNumeric = nonEmpty > 0 && numericHits / nonEmpty >= 0.8;
    const suggestedWidth = Math.max(108, Math.min(300, Math.round(maxLen * 8.4 + 54)));
    return {
      key: `c${index}`,
      index,
      title,
      isNumeric,
      suggestedWidth,
    };
  });
}

function escapeCsvCell(value: string, delimiter: CsvDelimiter): string {
  const needsQuotes =
    value.includes(delimiter) || value.includes('"') || value.includes("\n") || value.includes("\r");
  if (!needsQuotes) return value;
  return `"${value.replace(/"/g, '""')}"`;
}

/** Serializes headers and rows back into valid RFC 4180 CSV/TSV text. */
export function serializeCsv(headers: string[], rows: string[][], delimiter: CsvDelimiter = ","): string {
  const lines: string[] = [headers.map((h) => escapeCsvCell(h, delimiter)).join(delimiter)];
  for (const row of rows) {
    const padded = headers.map((_, idx) => escapeCsvCell(row[idx] ?? "", delimiter));
    lines.push(padded.join(delimiter));
  }
  return `${lines.join("\n")}\n`;
}

export interface IndexedCsvRow {
  sourceIndex: number;
  cells: string[];
}

/** Filters and sorts CSV rows while keeping each row's original source index for editing. */
export function filterAndSortCsvRows(
  rows: string[][],
  query: string,
  sort: CsvSortSpec | null,
  columns: CsvColumnMeta[],
): IndexedCsvRow[] {
  const q = query.trim().toLowerCase();
  const indexed: IndexedCsvRow[] = [];
  for (let i = 0; i < rows.length; i++) {
    const cells = rows[i];
    if (!q || cells.some((c) => c.toLowerCase().includes(q))) {
      indexed.push({ sourceIndex: i, cells });
    }
  }

  if (sort && sort.columnIndex >= 0 && sort.columnIndex < columns.length) {
    const colIdx = sort.columnIndex;
    const dir = sort.direction === "asc" ? 1 : -1;
    const numeric = columns[colIdx]?.isNumeric ?? false;
    indexed.sort((a, b) => {
      const av = (a.cells[colIdx] ?? "").trim();
      const bv = (b.cells[colIdx] ?? "").trim();
      if (av === bv) return a.sourceIndex - b.sourceIndex;
      if (av === "") return 1;
      if (bv === "") return -1;
      if (numeric) {
        const an = parseNumericCell(av);
        const bn = parseNumericCell(bv);
        if (an !== null && bn !== null && an !== bn) {
          return (an - bn) * dir;
        }
      }
      return av.localeCompare(bv, undefined, { numeric: true, sensitivity: "base" }) * dir;
    });
  }

  return indexed;
}
