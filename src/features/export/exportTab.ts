import { SystemNative } from "commahash-native";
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
import { exportDocxToFile } from "./docxExporter";
import { exportPdfToFile } from "./pdfExporter";

/** Writes a tab's document in another format, as it is now. Gives the size of the file in bytes. */
export async function exportTab(id: string, format: "pdf" | "docx", outPath: string): Promise<number> {
  const office = tabOffice(id);
  if (office) return office.exportPdf(outPath);
  const kind = tabKind(id);
  if (kind !== "csv") flushTabEditorOnly(id);
  const options = {
    title: tabTitle(id),
    kind,
    content: "",
    csvSheet: kind === "csv" ? tabCsvSheet(id) : null,
    markdownDoc: kind !== "csv" ? tabMarkdownDoc(id) : null,
    docPath: tabPath(id),
    vaultRoot: vaultRoot(tabPath(id)),
    vaultAssets: vaultAssetIndex(tabPath(id)),
    marginMm: A4_MARGIN_MM[a4MarginPreset()],
    showHeader: a4ShowHeader(),
    showFooter: a4ShowFooter(),
    includeFrontmatter: a4IncludeFrontmatter(),
  };
  return format === "pdf" ? exportPdfToFile(options, outPath) : exportDocxToFile(options, outPath);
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
