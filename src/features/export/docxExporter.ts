import { ExportNative, type MarkdownDoc, type NativeAssetPair } from "commahash-native";
import { CsvSheet } from "../../lib/csv";
import type { DocumentKind } from "../../lib/files";

export interface ExportOptions {
  title: string;
  kind: DocumentKind;
  content: string;
  docPath: string | null;
  vaultRoot: string | null;
  vaultAssets?: Map<string, string>;
  marginMm: number;
  showHeader: boolean;
  showFooter: boolean;
  includeFrontmatter: boolean;
  /** Optional live native Rust CsvSheet (zero copy, zero JS serialization). */
  csvSheet?: CsvSheet | null;
  /** Optional live native Rust MarkdownDoc (zero multi-MB JS->Rust string copy). */
  markdownDoc?: MarkdownDoc | null;
}

export function vaultAssetsToPairs(assets?: Map<string, string>): NativeAssetPair[] {
  if (!assets || assets.size === 0) return [];
  const out: NativeAssetPair[] = [];
  for (const [key, path] of assets.entries()) {
    out.push({ key, path });
  }
  return out;
}

/**
 * Generates a spec-compliant Office Open XML (`.docx`) archive in memory (`Uint8Array`)
 * completely in native Rust (XML generation + image resolution + DEFLATE/CRC-32 ZIP assembly).
 */
export async function generateDocxBytes(options: ExportOptions): Promise<Uint8Array> {
  if (options.kind === "csv") {
    const ownedSheet = options.csvSheet ? null : new CsvSheet(options.content, null, options.docPath);
    try {
      const sheet = options.csvSheet ?? ownedSheet!;
      return sheet.exportDocxBytes(
        options.title,
        options.marginMm,
        options.showHeader,
        options.showFooter,
      );
    } finally {
      ownedSheet?.dispose();
    }
  }

  return ExportNative.exportMarkdownDocxBytes(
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
 * Generates and writes a spec-compliant `.docx` archive directly to `outPath` on a background
 * Rust OS thread. Allocates 0 bytes of export output in QuickJS, blocks the UI for 0 ms, and
 * has no 8 MiB file-size limit. Returns total bytes written.
 */
export async function exportDocxToFile(options: ExportOptions, outPath: string): Promise<number> {
  if (options.kind === "csv") {
    const ownedSheet = options.csvSheet ? null : new CsvSheet(options.content, null, options.docPath);
    try {
      const sheet = options.csvSheet ?? ownedSheet!;
      return await sheet.exportDocxToFileAsync(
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
    return options.markdownDoc.exportDocxToFileAsync(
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

  return ExportNative.exportMarkdownDocxToFileAsync(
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
