import fs from "fs/promises";
import { effect, signal, Text, View } from "nsh";
import path from "path";
import { getBaseNameWithoutExt } from "../../lib/files";
import {
  pickNativeSaveFile,
  revealActionLabel,
  revealInExplorer,
  safeHomeDir,
} from "../../lib/vaultFs";
import {
  A4_MARGIN_MM,
  a4IncludeFrontmatter,
  a4MarginPreset,
  a4ShowFooter,
  a4ShowHeader,
  activeTabId,
  closeExportDialog,
  exportDefaultFormat,
  exportDialogOpen,
  flushTabContent,
  setA4IncludeFrontmatter,
  setA4MarginPreset,
  setA4ShowFooter,
  setA4ShowHeader,
  tabCsvSheet,
  tabKind,
  tabPath,
  tabTitle,
  vaultAssetIndex,
  vaultRoot,
  type A4MarginPreset,
} from "../../store";
import {
  Button,
  Checkbox,
  Dialog,
  Field,
  SegmentedTab,
  SegmentedTabs,
  Select,
  showToast,
  Surface,
} from "../../ui";
import { generateDocxBytes } from "./docxExporter";
import { generatePdfBytes } from "./pdfExporter";

/** Modal Export Dialog for exporting the active Markdown, MDX, or CSV document to PDF or DOCX. */
export function ExportDialog() {
  const computeDefaultPath = (fmt: "pdf" | "docx") => {
    const id = activeTabId();
    const base = id ? getBaseNameWithoutExt(tabTitle(id)) : "document";
    const p = id ? tabPath(id) : null;
    const dir = p ? path.dirname(p) : vaultRoot() ?? safeHomeDir();
    return path.join(dir, `${base}.${fmt}`);
  };

  const initialFmt = exportDefaultFormat();
  const format = signal<"pdf" | "docx">(initialFmt);
  const destPath = signal(computeDefaultPath(initialFmt));
  const exporting = signal(false);
  const lastExportedPath = signal<string | null>(null);
  const error = signal<string | null>(null);

  effect(() => {
    if (exportDialogOpen()) {
      const fmt = exportDefaultFormat();
      format.set(fmt);
      destPath.set(computeDefaultPath(fmt));
      lastExportedPath.set(null);
      error.set(null);
    }
  });

  const switchFormat = (next: "pdf" | "docx") => {
    format.set(next);
    const cur = destPath().trim();
    if (cur) {
      destPath.set(cur.replace(/\.(pdf|docx)$/i, `.${next}`));
    } else {
      destPath.set(computeDefaultPath(next));
    }
    error.set(null);
  };

  const browseSavePath = async () => {
    const id = activeTabId();
    const base = id ? getBaseNameWithoutExt(tabTitle(id)) : "document";
    const dir = destPath() ? path.dirname(destPath()) : vaultRoot() ?? safeHomeDir();
    const picked = await pickNativeSaveFile(`${base}.${format()}`, format(), dir);
    if (picked) {
      destPath.set(picked);
      error.set(null);
    }
  };

  const runExport = async () => {
    const id = activeTabId();
    if (!id) return;
    const outPath = destPath().trim();
    if (!outPath) {
      error.set("Choose a destination path for the exported file.");
      return;
    }

    exporting.set(true);
    error.set(null);
    try {
      const kind = tabKind(id);
      const content = kind === "csv" ? "" : flushTabContent(id);
      const opts = {
        title: tabTitle(id),
        kind,
        content,
        csvSheet: kind === "csv" ? tabCsvSheet(id) : null,
        docPath: tabPath(id),
        vaultRoot: vaultRoot(),
        vaultAssets: vaultAssetIndex(),
        marginMm: A4_MARGIN_MM[a4MarginPreset()],
        showHeader: a4ShowHeader(),
        showFooter: a4ShowFooter(),
        includeFrontmatter: a4IncludeFrontmatter(),
      };

      const bytes =
        format() === "pdf" ? await generatePdfBytes(opts) : await generateDocxBytes(opts);
      await fs.mkdir(path.dirname(outPath), { recursive: true });
      await fs.writeFile(outPath, bytes);

      lastExportedPath.set(outPath);
      const kb = Math.max(1, Math.round(bytes.length / 1024));
      showToast(`Exported ${path.basename(outPath)} (${kb} KB)`, {
        description: outPath,
        tone: "success",
      });
    } catch (err) {
      error.set(err instanceof Error ? err.message : String(err));
    } finally {
      exporting.set(false);
    }
  };

  return (
    <Dialog
      open={exportDialogOpen()}
      onOpenChange={(open) => {
        if (!open) closeExportDialog();
      }}
      title="Export document"
      description={
        activeTabId()
          ? `Export “${tabTitle(activeTabId()!)}” with A4 layout matching your preview settings.`
          : "Choose an output format and destination."
      }
      width="md"
      testID="export-dialog"
      footer={
        <>
          <If when={lastExportedPath()}>
            {(saved) => (
              <Button
                variant="outline"
                label={revealActionLabel()}
                icon="externalLink"
                testID="reveal-export-btn"
                onPress={() => void revealInExplorer(saved())}
              />
            )}
          </If>
          <Button variant="secondary" label="Close" onPress={closeExportDialog} />
          <Button
            variant="primary"
            label={exporting() ? "Exporting…" : `Export ${format().toUpperCase()}`}
            icon="download"
            loading={exporting()}
            testID="confirm-export-btn"
            onPress={() => void runExport()}
          />
        </>
      }
    >
      <View class="gap-4">
        <View class="gap-1.5">
          <Text class="text-xs font-medium text-foreground">Format</Text>
          <SegmentedTabs accessibilityLabel="Export format">
            <SegmentedTab
              label="PDF (A4 Print)"
              icon="printer"
              selected={format() === "pdf"}
              onPress={() => switchFormat("pdf")}
            />
            <SegmentedTab
              label="Word (.docx)"
              icon="fileOutput"
              selected={format() === "docx"}
              onPress={() => switchFormat("docx")}
            />
          </SegmentedTabs>
        </View>

        <View class="flex-row items-end gap-2">
          <Field
            label="Save to"
            value={destPath()}
            onChange={(v) => {
              destPath.set(v);
              error.set(null);
            }}
            onSubmit={() => void runExport()}
            error={error()}
            mono
            class="flex-1"
            testID="export-path-input"
          />
          <Button
            variant="outline"
            size="md"
            label="Browse…"
            icon="folderOpen"
            onPress={() => void browseSavePath()}
          />
        </View>

        <Surface variant="soft" class="p-3.5 gap-3">
          <View class="flex-row items-center justify-between gap-3">
            <Text class="text-xs font-medium text-foreground">A4 page margins</Text>
            <Select
              accessibilityLabel="Export A4 margins"
              size="xs"
              value={a4MarginPreset()}
              onChange={(v) => {
                if (v === "narrow" || v === "standard" || v === "wide") {
                  setA4MarginPreset(v as A4MarginPreset);
                }
              }}
              items={[
                { value: "narrow", label: "Narrow (15 mm)" },
                { value: "standard", label: "Standard (25 mm)" },
                { value: "wide", label: "Wide (32 mm)" },
              ]}
              class="w-40"
            />
          </View>
          <View class="gap-2">
            <Checkbox
              checked={a4ShowHeader()}
              onChange={setA4ShowHeader}
              label="Include running header (document title)"
            />
            <Checkbox
              checked={a4ShowFooter()}
              onChange={setA4ShowFooter}
              label="Include footer with page numbers"
            />
            <If when={activeTabId() ? tabKind(activeTabId()!) !== "csv" : true}>
              <Checkbox
                checked={a4IncludeFrontmatter()}
                onChange={setA4IncludeFrontmatter}
                label="Include YAML frontmatter properties table"
              />
            </If>
          </View>
        </Surface>
      </View>
    </Dialog>
  );
}
