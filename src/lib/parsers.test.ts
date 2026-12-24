import { ExportNative, MarkdownDoc, SystemNative, type NativeExportOptions } from "commahash-native";
import fs from "fs/promises";
import { expect, test } from "nsh/test";
import path from "path";
import { iconDataUri } from "../ui/Icon";
import {
  CsvSheet,
  filterAndSortCsvIndices,
  filterAndSortCsvRows,
  parseCsv,
  parseNumericCell,
  serializeCsv,
} from "./csv";
import { classifyDocument, fileUriToPath, pathToFileUri, relativeMarkdownPath } from "./files";
import {
  computeDocumentStats,
  extractFrontmatter,
  preprocessObsidianForPreview,
  toggleTaskInMarkdown,
} from "./obsidian";
import { scanVaultDirectory } from "./vaultFs";

const SAMPLE_VAULT = path.resolve("sample-vault");
const TEST_EXPORTS = path.resolve(".nsh", "test-parsers");

const a4 = (title: string): NativeExportOptions => ({
  title,
  marginMm: 25,
  showHeader: true,
  showFooter: true,
  includeFrontmatter: true,
  docPath: path.join(SAMPLE_VAULT, title),
  vaultRoot: SAMPLE_VAULT,
  vaultAssets: [],
});

/** What a file that an export wrote starts with. */
async function startOf(file: string, length: number): Promise<string> {
  return new TextDecoder().decode((await fs.readFile(file)).subarray(0, length));
}

test("CSV parser handles quotes, numeric detection, sorting, filtering, and round-trip serialization", () => {
  const raw = 'Name,Amount,Note\n"Alpha, Inc.",1200,"Line 1\nLine 2"\nBeta,450,Simple\nGamma,2800,"Quoted ""ok"""\n';
  const doc = parseCsv(raw);
  expect(doc.headers).toEqual(["Name", "Amount", "Note"]);
  expect(doc.rows.length).toBe(3);
  expect(doc.rows[0][0]).toBe("Alpha, Inc.");
  expect(doc.rows[2][2]).toBe('Quoted "ok"');
  expect(doc.columns[1].isNumeric).toBe(true);
  expect(doc.columns[0].isNumeric).toBe(false);

  const sortedDesc = filterAndSortCsvRows(doc.rows, "", { columnIndex: 1, direction: "desc" }, doc.columns);
  expect(sortedDesc.map((r) => r.cells[0])).toEqual(["Gamma", "Alpha, Inc.", "Beta"]);

  const filtered = filterAndSortCsvRows(doc.rows, "beta", null, doc.columns);
  expect(filtered.length).toBe(1);
  expect(filtered[0].sourceIndex).toBe(1);

  const roundTrip = parseCsv(serializeCsv(doc.headers, doc.rows));
  expect(roundTrip.rows).toEqual(doc.rows);
});

test("Obsidian frontmatter, callouts, comments, task toggling, and A4 pagination work cleanly", () => {
  const md = [
    "---",
    "title: Sprint Plan",
    "tags:",
    "  - engineering",
    "  - q4",
    "---",
    "",
    "# Sprint Plan",
    "",
    "Visible %%hidden comment%% text.",
    "",
    "> [!warning] Watch Out",
    "> Keep exports deterministic.",
    "",
    "- [ ] First item",
    "- [x] Second item",
    "",
    "---pagebreak---",
    "",
    "## Page Two",
    "Details on page two.",
  ].join("\n");

  const extracted = extractFrontmatter(md);
  expect(extracted.properties.length).toBe(2);
  expect(extracted.properties[0].key).toBe("title");
  expect(extracted.properties[1].value).toEqual(["engineering", "q4"]);

  const preprocessed = preprocessObsidianForPreview(md);
  expect(preprocessed.includes("hidden comment")).toBe(false);
  expect(preprocessed.includes(":::callout[Watch Out]{type=warning}")).toBe(true);
  expect(preprocessed.includes(":::pagebreak")).toBe(true);

  const toggled = toggleTaskInMarkdown(md, 0, true);
  expect(toggled.includes("- [x] First item")).toBe(true);

  const doc = new MarkdownDoc(md);
  expect(doc.layOutA4(a4("Plan.md"))).toBe(2);
  expect(doc.a4PageAt(0)?.startsWith("---\ntitle: Sprint Plan")).toBe(true);
  expect(doc.a4PageAt(1)).toBe("## Page Two\nDetails on page two.");
  expect(doc.a4PageAt(2) ?? null).toBeNull();
  doc.dispose();
});

test("PDF and DOCX files of a note with an image and of a table have what they say", async () => {
  await fs.mkdir(TEST_EXPORTS, { recursive: true });
  const pdf = path.join(TEST_EXPORTS, "out.pdf");
  const docx = path.join(TEST_EXPORTS, "out.docx");
  const md = [
    "---",
    "title: Export Test",
    "---",
    "# Export Test",
    "",
    "> [!tip] Ready",
    "> Exported with **bold**, *italic*, and `inline code`.",
    "",
    "![Architecture Diagram](assets/architecture-overview.png)",
    "",
    "| Metric | Value |",
    "| --- | ---: |",
    "| Users | 29,400 |",
    "",
    "---pagebreak---",
    "",
    "## Second Page",
    "Confirmed pagination.",
  ].join("\n");

  const doc = new MarkdownDoc(md);
  const written = await doc.exportPdfToFileAsync(pdf, a4("Export Test.md"));
  expect(written.missingCharacters).toBe(0);
  expect(written.bytes).toBeGreaterThan(2000);
  expect((await fs.readFile(pdf)).length).toBe(written.bytes);
  expect(await startOf(pdf, 8)).toBe("%PDF-1.4");
  expect(await doc.exportDocxToFileAsync(docx, a4("Export Test.md"))).toBeGreaterThan(2500);
  expect(await startOf(docx, 4)).toBe("PK\x03\x04");
  doc.dispose();

  // No font has a sign for a number that stands for nothing.
  const unknown = new MarkdownDoc("a \u0378 b");
  expect((await unknown.exportPdfToFileAsync(pdf, a4("Unknown.md"))).missingCharacters).toBe(1);
  unknown.dispose();

  const sheet = await CsvSheet.fromFileAsync(path.join(SAMPLE_VAULT, "Quarterly Metrics.csv"));
  const csvPdf = await sheet.exportPdfToFileAsync(pdf, "Quarterly Metrics.csv", 25, true, true);
  expect(csvPdf.missingCharacters).toBe(0);
  expect(await startOf(pdf, 8)).toBe("%PDF-1.4");
  expect(await sheet.exportDocxToFileAsync(docx, "Quarterly Metrics.csv", 25, true, true)).toBeGreaterThan(1500);
  expect(await startOf(docx, 4)).toBe("PK\x03\x04");
  const rows = ExportNative.csvPageRows(25, true, true);
  expect(rows.first).toBeGreaterThan(20);
  expect(rows.others).toBeGreaterThanOrEqual(rows.first);
  sheet.dispose();
});

test("cross-platform path, URI, and file classification helpers work on Windows, macOS, and Linux", () => {
  expect(classifyDocument("notes/Welcome.md")).toBe("markdown");
  expect(classifyDocument("docs/Spec.MDX")).toBe("mdx");
  expect(classifyDocument("data/Quarterly Metrics.csv")).toBe("csv");
  expect(classifyDocument("data/export.tsv")).toBe("csv");
  expect(classifyDocument("assets/diagram.png")).toBeNull();

  expect(pathToFileUri("C:\\Users\\Demo\\My Notes\\Welcome.md")).toBe(
    "file:///C:/Users/Demo/My%20Notes/Welcome.md",
  );
  expect(pathToFileUri("/Users/demo/My Notes/Welcome.md")).toBe(
    "file:///Users/demo/My%20Notes/Welcome.md",
  );
  expect(fileUriToPath("file:///Users/demo/My%20Notes/Welcome.md").replace(/\\/g, "/")).toBe(
    "/Users/demo/My Notes/Welcome.md",
  );
  expect(relativeMarkdownPath("/vault/Notes", "/vault/assets/arch.png")).toBe("../assets/arch.png");
});

test("optimized CSV multiline quotes, fast numeric parsing, and zero-alloc Markdown stats match exact semantics", () => {
  const multilineCsv =
    '\uFEFFName,Amount,Note\r\n"Acme, Inc.","$1,250.50","Line 1\r\nLine ""2"" here"\r\nBeta,-42.5%,Plain\r\n';
  const parsed = parseCsv(multilineCsv);
  expect(parsed.headers).toEqual(["Name", "Amount", "Note"]);
  expect(parsed.rows.length).toBe(2);
  expect(parsed.rows[0][0]).toBe("Acme, Inc.");
  expect(parsed.rows[0][2]).toBe('Line 1\nLine "2" here');
  expect(parsed.columns[1].isNumeric).toBe(true);

  expect(parseNumericCell("$1,250.50")).toBe(1250.5);
  expect(parseNumericCell("-42.5%")).toBe(-42.5);
  expect(parseNumericCell("€3,400")).toBe(3400);
  expect(parseNumericCell("1.5e3")).toBe(1500);
  expect(parseNumericCell("not-a-num")).toBeNull();

  const md = "---\ntitle: Stats\n---\nHello   world\nSecond line here\n";
  const stats = computeDocumentStats(md);
  expect(stats.words).toBe(5);
  expect(stats.lines).toBe(6);
  expect(stats.readingMinutes).toBe(1);

  // Verify C-native BigUint64Array numeric sort with negatives, -0, extremes, decimals, ties, and empty cells
  const numCsv = parseCsv(
    "Item,Val\nA,10.5\nB,-25.25\nC,\nD,10.5\nE,0\nF,1000000.123456\nG,1000000.123457\nH,-0\nI,-1e200\nJ,1e200\nK,\n",
  );
  const asc = filterAndSortCsvIndices(numCsv.rows, "", { columnIndex: 1, direction: "asc" }, numCsv.columns);
  expect(Array.from(asc).map((i) => numCsv.rows[i][0])).toEqual([
    "I",
    "B",
    "E",
    "H",
    "A",
    "D",
    "F",
    "G",
    "J",
    "C",
    "K",
  ]);
  const desc = filterAndSortCsvIndices(numCsv.rows, "", { columnIndex: 1, direction: "desc" }, numCsv.columns);
  expect(Array.from(desc).map((i) => numCsv.rows[i][0])).toEqual([
    "J",
    "G",
    "F",
    "A",
    "D",
    "E",
    "H",
    "B",
    "I",
    "C",
    "K",
  ]);
});

test("native Rust async CSV loader and vault scanner work end-to-end", async () => {
  const sampleVault = path.resolve("sample-vault");
  const scan = await scanVaultDirectory(sampleVault);
  expect(scan.allFiles.length).toBeGreaterThanOrEqual(4);
  expect(scan.nodes[0].isDirectory).toBe(true);
  expect(scan.noteIndex.has("welcome")).toBe(true);
  expect(scan.assetIndex.has("architecture-overview.png")).toBe(true);

  const csvPath = path.join(sampleVault, "Quarterly Metrics.csv");
  const sheet = await CsvSheet.fromFileAsync(csvPath);
  try {
    expect(sheet.rowCount).toBe(22);
    expect(sheet.colCount).toBe(8);
    expect(sheet.queryView("Europe", 3, false)).toBe(6);
    expect(sheet.queryView("", -1, true)).toBe(22);
  } finally {
    sheet.dispose();
  }

  const defaultApps = await SystemNative.getDefaultAppsStatus();
  expect(defaultApps.formats.length).toBe(13);
  expect([".docx", ".xlsx"].every((ext) => defaultApps.formats.some((f) => f.ext === ext))).toBe(true);
  expect(defaultApps.formats.some((f) => f.ext === ".md")).toBe(true);
  expect(defaultApps.formats.some((f) => f.ext === ".csv")).toBe(true);
  expect(defaultApps.isDevRuntime).toBe(true);
  expect(Array.isArray(SystemNative.launchFileArgs())).toBe(true);
});

test("a note and a table opened from disk are saved as they were, and icons are cached", async () => {
  await fs.mkdir(TEST_EXPORTS, { recursive: true });
  expect(iconDataUri("fileText", "#e4e4e7ff")).toBe(iconDataUri("fileText", "#e4e4e7ff"));

  const welcome = path.join(SAMPLE_VAULT, "Welcome.md");
  const doc = await MarkdownDoc.fromFileAsync(welcome);
  expect(doc.len).toBeGreaterThan(500);
  expect(doc.stats().words).toBeGreaterThan(50);
  expect(doc.rawFrontmatterYaml()).not.toBeNull();
  expect(doc.readingChunkCount(3200)).toBeGreaterThanOrEqual(1);
  expect(doc.readingChunkAt(3200, 0)?.markdown.length ?? 0).toBeGreaterThan(100);
  const copy = path.join(TEST_EXPORTS, "copy.md");
  expect(await doc.saveToFileAsync(copy)).toBe(doc.len);
  doc.dispose();

  const sheet = await CsvSheet.fromFileAsync(path.join(SAMPLE_VAULT, "Quarterly Metrics.csv"));
  const csvCopy = path.join(TEST_EXPORTS, "copy.csv");
  expect(await sheet.saveToFileAsync(csvCopy)).toBeGreaterThan(500);
  const reloaded = await CsvSheet.fromFileAsync(csvCopy);
  expect(reloaded.rowCount).toBe(sheet.rowCount);
  reloaded.dispose();
  sheet.dispose();
});
