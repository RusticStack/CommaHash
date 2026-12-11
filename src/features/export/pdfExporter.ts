import { ExportNative } from "commahash-native";
import { CsvSheet } from "../../lib/csv";
import { vaultAssetsToPairs, type ExportOptions } from "./docxExporter";

/**
 * Generates a print-ready A4 PDF 1.4 document (`Uint8Array`) completely in native Rust
 * with parallel multi-core page compression, matching CommaHash's A4 Page Preview margins,
 * running headers, page numbers, Obsidian callouts, code blocks, tables, CSV sheets, and images.
 */
export async function generatePdfBytes(options: ExportOptions): Promise<Uint8Array> {
  if (options.kind === "csv") {
    const ownedSheet = options.csvSheet ? null : new CsvSheet(options.content, null, options.docPath);
    try {
      const sheet = options.csvSheet ?? ownedSheet!;
      return sheet.exportPdfBytes(
        options.title,
        options.marginMm,
        options.showHeader,
        options.showFooter,
      );
    } finally {
      ownedSheet?.dispose();
    }
  }

  return ExportNative.exportMarkdownPdfBytes(
    options.markdownDoc ? options.markdownDoc.source() : options.content,
    options.title,
    options.docPath,
    options.vaultRoot,
    vaultAssetsToPairs(options.vaultAssets),
    options.marginMm,
    options.showHeader,
    options.showFooter,
    options.includeFrontmatter,
  );
}

/**
 * Generates and writes a print-ready A4 PDF 1.4 document directly to `outPath` on a background
 * Rust OS thread with multi-core parallel layout and zlib compression. Allocates 0 bytes of PDF
 * output in QuickJS, blocks the UI for 0 ms, and has no 8 MiB file-size limit. Returns bytes written.
 */
export async function exportPdfToFile(options: ExportOptions, outPath: string): Promise<number> {
  if (options.kind === "csv") {
    const ownedSheet = options.csvSheet ? null : new CsvSheet(options.content, null, options.docPath);
    try {
      const sheet = options.csvSheet ?? ownedSheet!;
      return await sheet.exportPdfToFileAsync(
        outPath,
        options.title,
        options.marginMm,
        options.showHeader,
        options.showFooter,
      );
    } finally {
      ownedSheet?.dispose();
    }
  }

  const assets = vaultAssetsToPairs(options.vaultAssets);
  if (options.markdownDoc) {
    return options.markdownDoc.exportPdfToFileAsync(
      outPath,
      options.title,
      options.docPath,
      options.vaultRoot,
      assets,
      options.marginMm,
      options.showHeader,
      options.showFooter,
      options.includeFrontmatter,
    );
  }

  return ExportNative.exportMarkdownPdfToFileAsync(
    outPath,
    options.content,
    options.title,
    options.docPath,
    options.vaultRoot,
    assets,
    options.marginMm,
    options.showHeader,
    options.showFooter,
    options.includeFrontmatter,
  );
}
