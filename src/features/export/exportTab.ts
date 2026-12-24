import { SystemNative, type NativeExportOptions } from "commahash-native";
import {
  A4_MARGIN_MM,
  a4IncludeFrontmatter,
  a4MarginPreset,
  a4ShowFooter,
  a4ShowHeader,
  activeTabId,
  flushTabEditorOnly,
  tabCsvSheet,
  tabKind,
  tabMarkdownDoc,
  tabOffice,
  tabPath,
  tabTitle,
  vaultAssetIndex,
  vaultRoot,
} from "../../store";
import { getBaseNameWithoutExt } from "../../lib/files";
import { showToast } from "../../ui";

/** How a tab's document goes on A4 pages, in the preview and in its exports. */
export function a4Options(id: string): NativeExportOptions {
  const docPath = tabPath(id);
  return {
    title: tabTitle(id),
    marginMm: A4_MARGIN_MM[a4MarginPreset()],
    showHeader: a4ShowHeader(),
    showFooter: a4ShowFooter(),
    includeFrontmatter: a4IncludeFrontmatter(),
    docPath,
    vaultRoot: vaultRoot(docPath),
    vaultAssets: Array.from(vaultAssetIndex(docPath), ([key, path]) => ({ key, path })),
  };
}

/** Writes a tab's document in another format, as it is now. Gives the size of the file in bytes. */
export async function exportTab(id: string, format: "pdf" | "docx", outPath: string): Promise<number> {
  const office = tabOffice(id);
  if (office) return office.exportPdf(outPath);
  const isCsv = tabKind(id) === "csv";
  if (!isCsv) flushTabEditorOnly(id);
  const options = a4Options(id);
  const { title, marginMm, showHeader, showFooter } = options;

  if (format === "docx") {
    return isCsv
      ? tabCsvSheet(id).exportDocxToFileAsync(outPath, title, marginMm, showHeader, showFooter)
      : tabMarkdownDoc(id).exportDocxToFileAsync(outPath, options);
  }
  const { bytes, missingCharacters } = isCsv
    ? await tabCsvSheet(id).exportPdfToFileAsync(outPath, title, marginMm, showHeader, showFooter)
    : await tabMarkdownDoc(id).exportPdfToFileAsync(outPath, options);
  if (missingCharacters > 0) {
    showToast("Some characters are missing in the PDF", {
      description: "No font on this computer has them. They show as question marks.",
      tone: "warning",
    });
  }
  return bytes;
}

/** Opens the active document as a PDF in the system's viewer, which prints it. */
export async function printActiveTab(): Promise<void> {
  const id = activeTabId();
  if (!id) return;
  try {
    const filePath = await SystemNative.printFilePath(getBaseNameWithoutExt(tabTitle(id)));
    await exportTab(id, "pdf", filePath);
    await SystemNative.openFile(filePath);
    showToast("Opened for printing", { description: "Print it from the PDF viewer that opens.", tone: "info", timeout: 4000 });
  } catch (error) {
    showToast("Could not print", {
      description: error instanceof Error ? error.message : String(error),
      tone: "danger",
    });
  }
}
