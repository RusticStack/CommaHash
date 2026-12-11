import { SystemNative } from "commahash-native";
import { expect, test } from "nsh/test";
import path from "path";
import { generateDocxBytes } from "../features/export/docxExporter";
import { preparePngForPdfAsync } from "../features/export/imageBytes";
import { generatePdfBytes } from "../features/export/pdfExporter";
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
  paginateMarkdownForA4,
  parseMarkdownBlocks,
  preprocessObsidianForPreview,
  splitMarkdownIntoReadingChunks,
  toggleTaskInMarkdown,
} from "./obsidian";
import { scanVaultDirectory } from "./vaultFs";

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

  const blocks = parseMarkdownBlocks(md, { includeFrontmatter: true });
  expect(blocks.some((b) => b.kind === "frontmatter")).toBe(true);
  expect(blocks.some((b) => b.kind === "callout")).toBe(true);
  expect(blocks.some((b) => b.kind === "pagebreak")).toBe(true);

  const pages = paginateMarkdownForA4(md, { marginMm: 25, includeFrontmatter: true });
  expect(pages.length).toBe(2);
  expect(pages[1].includes("Page Two")).toBe(true);
});

test("DOCX and PDF exporters produce valid archives and documents for Markdown + embedded image and CSV", async () => {
  const sampleVault = path.resolve("sample-vault");
  const docPath = path.join(sampleVault, "Welcome.md");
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

  const pdfBytes = await generatePdfBytes({
    title: "Export Test.md",
    kind: "markdown",
    content: md,
    docPath,
    vaultRoot: sampleVault,
    marginMm: 25,
    showHeader: true,
    showFooter: true,
    includeFrontmatter: true,
  });
  const pdfTextHead = new TextDecoder().decode(pdfBytes.subarray(0, 16));
  const pdfTextTail = new TextDecoder().decode(pdfBytes.subarray(Math.max(0, pdfBytes.length - 64)));
  expect(pdfTextHead.startsWith("%PDF-1.4")).toBe(true);
  expect(pdfTextTail.includes("%%EOF")).toBe(true);
  expect(pdfBytes.length).toBeGreaterThan(2000);

  const docxBytes = await generateDocxBytes({
    title: "Export Test.md",
    kind: "markdown",
    content: md,
    docPath,
    vaultRoot: sampleVault,
    marginMm: 25,
    showHeader: true,
    showFooter: true,
    includeFrontmatter: true,
  });
  // ZIP local file header signature PK\x03\x04
  expect(docxBytes[0]).toBe(0x50);
  expect(docxBytes[1]).toBe(0x4b);
  expect(docxBytes[2]).toBe(0x03);
  expect(docxBytes[3]).toBe(0x04);
  expect(docxBytes.length).toBeGreaterThan(2500);

  // Also test CSV export to PDF & DOCX
  const csvPdf = await generatePdfBytes({
    title: "Metrics.csv",
    kind: "csv",
    content: "Region,ARR\nNorth America,2340000\nEurope,1610000\n",
    docPath: null,
    vaultRoot: sampleVault,
    marginMm: 25,
    showHeader: true,
    showFooter: true,
    includeFrontmatter: false,
  });
  expect(new TextDecoder().decode(csvPdf.subarray(0, 8))).toBe("%PDF-1.4");

  const csvDocx = await generateDocxBytes({
    title: "Metrics.csv",
    kind: "csv",
    content: "Region,ARR\nNorth America,2340000\nEurope,1610000\n",
    docPath: null,
    vaultRoot: sampleVault,
    marginMm: 25,
    showHeader: true,
    showFooter: true,
    includeFrontmatter: false,
  });
  expect(csvDocx[0]).toBe(0x50);
  expect(csvDocx[1]).toBe(0x4b);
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

  // Verify Reading View section chunking preserves global task offsets and code fences
  const bigMd = [
    "---\ntitle: Chunk Test\n---",
    "# Section 1",
    "- [ ] Task 0",
    "```md\n# Fake heading in fence\n- [ ] Not a task\n```",
    "x".repeat(400),
    "## Section 2",
    "- [x] Task 1",
    "- [ ] Task 2",
  ].join("\n");
  const chunks = splitMarkdownIntoReadingChunks(bigMd, 300);
  expect(chunks.length).toBe(2);
  expect(chunks[0].hasFrontmatter).toBe(true);
  expect(chunks[0].taskOffset).toBe(0);
  expect(chunks[1].hasFrontmatter).toBe(false);
  expect(chunks[1].taskOffset).toBe(1);
});

test("native Rust async CSV loader, vault scanner, and PNG PDF preparation work end-to-end", async () => {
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

  const fs = await import("fs/promises");
  const pngBytes = await fs.readFile(path.join(sampleVault, "assets", "architecture-overview.png"));
  const prepared = await preparePngForPdfAsync(pngBytes);
  expect(prepared).not.toBeNull();
  expect(prepared!.width).toBeGreaterThan(0);
  expect(prepared!.height).toBeGreaterThan(0);

  const defaultApps = await SystemNative.getDefaultAppsStatus();
  expect(defaultApps.formats.length).toBe(8);
  expect(defaultApps.formats.some((f) => f.ext === ".md")).toBe(true);
  expect(defaultApps.formats.some((f) => f.ext === ".csv")).toBe(true);
  expect(defaultApps.isDevRuntime).toBe(true);
  expect(Array.isArray(SystemNative.launchFileArgs())).toBe(true);
});
